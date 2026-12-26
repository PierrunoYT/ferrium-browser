// Copyright (C) 2026 PierrunoYT
// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission under GPLv3 section 7: see LICENSE-EXCEPTION.md.

//! WebKitGTK, and the parts of it that wry does not expose.

use std::{
    cell::{Cell, RefCell},
    env,
    error::Error,
    ffi::CString,
    fs::{self, DirBuilder, File},
    io,
    os::unix::fs::{DirBuilderExt, PermissionsExt},
    path::{Path, PathBuf},
    process::{self, Command},
    ptr::{self, NonNull},
    rc::Rc,
    thread,
    time::{Duration, Instant},
};

use gtk::{
    gdk, gio,
    glib::{self, Propagation, UserDirectory, translate::ToGlibPtr},
    prelude::*,
};
use tao::{
    event_loop::{EventLoop, EventLoopProxy},
    platform::unix::WindowExtUnix,
    window::{Icon, Window, WindowBuilder},
};
use webkit2gtk::{
    BackForwardListExt, FindControllerExt, FindOptions, GeolocationPermissionRequest, LoadEvent, NavigationPolicyDecision,
    NetworkError, PluginError, PolicyError,
    NavigationPolicyDecisionExt, NavigationType, NotificationPermissionRequest, PermissionRequest,
    PermissionRequestExt, PolicyDecision, PolicyDecisionExt, PolicyDecisionType, ResponsePolicyDecision, ResponsePolicyDecisionExt,
    URIRequestExt, URIResponseExt, UserContentInjectedFrames, UserContentManager, UserContentManagerExt,
    UserMediaPermissionRequest, UserMediaPermissionRequestExt, UserScript, UserScriptInjectionTime,
    WebContextExt, WebViewExt, ffi,
};
use wry::{
    NewWindowOpener, NewWindowResponse, WebView, WebViewBuilder, WebViewBuilderExtUnix,
    WebViewExtUnix,
};

use super::{
    error_page,
    rules::{
        Installation, NamedRules, PreparedList, TabScripts, Verdict, direction, judge_page, new_scripts,
        open_from_page,
    },
    shortcuts::{Key, Modifiers, shortcut},
};
use crate::{
    FindQuery, MenuEntry, SHELL_HEIGHT, TabId, UserEvent, blocker::Blocker, engine, profile::free_name,
};

pub const START_HINT: &str = "It needs WebKitGTK 4.1 and user namespaces. See the README.";
const ICON: &[u8] = include_bytes!(concat!(env!("OUT_DIR"), "/icon.rgba"));
const ICON_SIZE: u32 = 128;
/// Pages with more matches only say so.
const MAX_MATCHES: u32 = 1000;

pub type Opener = NewWindowOpener;

/// The key of the `Content` that a webview uses.
const CONTENT: &str = "ferrium-content";

/// How the names of the folders with private data start. The number of the process follows.
const PRIVATE_DATA: &str = "ferrium-private-";

/// Where scripts run that the page must not change.
const WORLD: &str = "ferrium";

/// What the ad blocker adds to the pages of a tab.
pub struct Hooks {
    id: TabId,
    content: Content,
}

impl Drop for Hooks {
    fn drop(&mut self) {
        self.content.scripts.borrow_mut().close(self.id);
    }
}

/// WebKitGTK gives a tab that a page opens the content manager of that page, and ignores its own.
#[derive(Clone)]
struct Content {
    manager: UserContentManager,
    scripts: TabScripts,
    /// Whether a page has opened the tab.
    is_popup: bool,
}

impl Content {
    fn of(webview: &webkit2gtk::WebView) -> Option<Self> {
        // Nothing else uses this key.
        unsafe { webview.data::<Self>(CONTENT).map(|content| content.as_ref().clone()) }
    }
}

pub fn show_error(message: &str) {
    eprintln!("{message}");
    if gtk::is_initialized() {
        let dialog = gtk::MessageDialog::new(
            None::<&gtk::Window>,
            gtk::DialogFlags::MODAL,
            gtk::MessageType::Error,
            gtk::ButtonsType::Close,
            message,
        );
        dialog.run();
        dialog.close();
    }
}

pub fn data_dir() -> Option<PathBuf> {
    let base = env::var_os("XDG_DATA_HOME").map(PathBuf::from).filter(|path| path.is_absolute());
    let base = base.or_else(|| Some(env::home_dir()?.join(".local/share")))?;
    Some(base.join("ferrium"))
}

/// Makes the folder if it is missing, and lets no other user of the computer look into it.
pub fn keep_from_others(folder: &Path) -> io::Result<()> {
    fs::create_dir_all(folder)?;
    fs::set_permissions(folder, fs::Permissions::from_mode(0o700))
}

/// Where the websites in a private window keep their data. It is deleted when this is dropped.
///
/// WebKitGTK can also keep it to itself, but wry only offers that for each tab alone. Tabs would then not share
/// logins.
pub struct PrivateData {
    folder: PathBuf,
    /// Locked while the window is open.
    _lock: File,
}

impl PrivateData {
    /// Fails if there is no folder in memory, as deleted files can often be restored from a disk.
    pub fn new() -> io::Result<Self> {
        let missing = || io::Error::other("There is no folder in memory for private data.");
        folders_in_memory().find_map(|parent| Self::create(&parent).ok()).ok_or_else(missing)
    }

    fn create(parent: &Path) -> io::Result<Self> {
        let folder = parent.join(format!("{PRIVATE_DATA}{}", process::id()));
        loop {
            DirBuilder::new().mode(0o700).create(&folder)?;
            // Another Ferrium that starts right now may take the folder for a left one and delete it.
            let lock = match File::open(&folder) {
                Err(error) if error.kind() == io::ErrorKind::NotFound => continue,
                lock => lock?,
            };
            lock.lock()?;
            if folder.exists() {
                return Ok(Self { folder, _lock: lock });
            }
        }
    }

    pub fn folder(&self) -> &Path {
        &self.folder
    }
}

impl Drop for PrivateData {
    fn drop(&mut self) {
        // The processes of WebKitGTK may still save something while they end.
        for _ in 0..20 {
            let _ = fs::remove_dir_all(&self.folder);
            thread::sleep(Duration::from_millis(20));
            if !self.folder.exists() {
                return;
            }
        }
        eprintln!("ferrium: cannot delete {}", self.folder.display());
    }
}

/// Wakes the event loop at this time. tao forgets to do so on Linux while nothing else happens.
pub fn wake_at(time: Instant) {
    thread_local!(static NEXT: Cell<Option<Instant>> = const { Cell::new(None) });
    let now = Instant::now();
    if NEXT.get().is_some_and(|next| next <= time) {
        return;
    }
    NEXT.set(Some(time));
    // GTK counts in whole milliseconds, and too early would be of no use.
    let wait = time.saturating_duration_since(now) + Duration::from_millis(1);
    glib::timeout_add_local_once(wait, move || {
        if NEXT.get() == Some(time) {
            NEXT.set(None);
        }
    });
}

fn folders_in_memory() -> impl Iterator<Item = PathBuf> {
    let folders = [Some("/dev/shm".into()), env::var_os("XDG_RUNTIME_DIR")];
    folders.into_iter().flatten().map(PathBuf::from).filter(|folder| is_in_memory(folder))
}

/// Some systems, such as containers, have these folders on a disk.
fn is_in_memory(folder: &Path) -> bool {
    let kind = gio::FILE_ATTRIBUTE_FILESYSTEM_TYPE;
    gio::File::for_path(folder)
        .query_filesystem_info(kind, gio::Cancellable::NONE)
        .is_ok_and(|info| info.attribute_string(kind).is_some_and(|kind| kind == "tmpfs" || kind == "ramfs"))
}

/// Whether `PrivateData` gives folders such names.
fn is_private_data(name: &str) -> bool {
    name.strip_prefix(PRIVATE_DATA)
        .is_some_and(|id| !id.is_empty() && id.bytes().all(|byte| byte.is_ascii_digit()))
}

/// Deletes what private windows left behind that did not close properly.
pub fn delete_left_private_data() {
    let entries = folders_in_memory().filter_map(|folder| fs::read_dir(folder).ok()).flatten();
    for entry in entries.flatten() {
        // Links are not folders here. The folders of other users cannot be deleted.
        if !is_private_data(&entry.file_name().to_string_lossy())
            || !entry.file_type().is_ok_and(|kind| kind.is_dir())
        {
            continue;
        }
        // Stays locked until the folder is gone.
        if let Ok(folder) = File::open(entry.path())
            && folder.try_lock().is_ok()
        {
            let _ = fs::remove_dir_all(entry.path());
        }
    }
}

pub fn with_icon(
    builder: WindowBuilder,
    _event_loop: &EventLoop<UserEvent>,
) -> Result<WindowBuilder, Box<dyn Error>> {
    Ok(builder.with_window_icon(Some(Icon::from_rgba(ICON.to_vec(), ICON_SIZE, ICON_SIZE)?)))
}

/// Runs pages in a sandbox, which WebKitGTK leaves off by default. That is only possible before the
/// first page loads. wry only gives access to its context through a webview, so this makes an empty one.
/// The first webview of a context also decides where all its downloads go, so that must be set in `builder`.
pub fn enable_sandbox(builder: WebViewBuilder) -> Result<(), Box<dyn Error>> {
    // WebKitGTK ends the process when it cannot set up the sandbox, so try that first.
    if env::var_os("WEBKIT_DISABLE_SANDBOX_THIS_IS_DANGEROUS").is_none_or(|value| value != "1") {
        let test = Command::new("bwrap")
            .args(["--ro-bind", "/", "/", "--proc", "/proc", "--dev", "/dev"])
            .args(["--unshare-user", "--unshare-pid", "--unshare-net", "true"])
            .output();
        // WebKitGTK may know another place for a missing `bwrap`.
        if let Ok(output) = test
            && !output.status.success()
        {
            let reason = String::from_utf8_lossy(&output.stderr);
            return Err(format!("The sandbox for websites does not work.\n{}", reason.trim()).into());
        }
    }
    let webview = builder.build_gtk(&gtk::Box::new(gtk::Orientation::Vertical, 0))?;
    webview.webview().context().ok_or("the webview has no context")?.set_sandbox_enabled(true);
    Ok(())
}

/// The containers for the toolbar and the pages. The toolbar is in front, as its suggestions cover the page.
pub struct Host {
    shell: gtk::Box,
    pages: gtk::Box,
    proxy: EventLoopProxy<UserEvent>,
    /// The last menu, which must live as long as it is open.
    menu: RefCell<Option<gtk::Menu>>,
}

impl Host {
    pub fn new(
        window: &Window,
        proxy: &EventLoopProxy<UserEvent>,
        _shell_focused: &Rc<Cell<bool>>,
        // `PrivateData` is all that a private window needs.
        _private: bool,
    ) -> Result<Self, Box<dyn Error>> {
        let content = window.default_vbox().ok_or("the window has no container")?;
        let shell = gtk::Box::new(gtk::Orientation::Vertical, 0);
        shell.set_size_request(-1, SHELL_HEIGHT as i32);
        let pages = gtk::Box::new(gtk::Orientation::Vertical, 0);
        pages.set_margin_top(SHELL_HEIGHT as i32);
        shell.set_valign(gtk::Align::Start);
        let overlay = gtk::Overlay::new();
        overlay.add(&pages);
        overlay.add_overlay(&shell);
        content.pack_start(&overlay, true, true, 0);
        overlay.show_all();

        let host = Self { shell, pages, proxy: proxy.clone(), menu: RefCell::default() };
        // The window sees keys before the webview that has the keyboard.
        let proxy = proxy.clone();
        window.gtk_window().connect_key_press_event(move |_, event| {
            let state = event.state();
            let modifiers = Modifiers {
                ctrl: state.contains(gdk::ModifierType::CONTROL_MASK),
                shift: state.contains(gdk::ModifierType::SHIFT_MASK),
                alt: state.contains(gdk::ModifierType::MOD1_MASK),
            };
            match key(event.keyval()).and_then(|key| shortcut(key, modifiers)) {
                Some(command) => {
                    let _ = proxy.send_event(UserEvent::Command(command));
                    Propagation::Stop
                }
                None => Propagation::Proceed,
            }
        });
        Ok(host)
    }

    pub fn build_shell(&self, _window: &Window, builder: WebViewBuilder) -> wry::Result<WebView> {
        let shell = builder.build_gtk(&self.shell)?;
        let proxy = self.proxy.clone();
        shell.webview().connect_web_process_terminated(move |_, _| {
            let _ = proxy.send_event(UserEvent::ShellCrashed);
        });
        Ok(shell)
    }

    /// Shows a menu at the mouse. `None` stands for a line between entries.
    pub fn show_menu(&self, window: &Window, entries: Vec<Option<MenuEntry>>) {
        let Some(window) = window.gtk_window().window() else { return };
        let Some(mouse) = window.display().default_seat().and_then(|seat| seat.pointer()) else { return };
        if let Some(old) = self.menu.take() {
            old.popdown();
        }
        let menu = gtk::Menu::new();
        for entry in entries {
            let Some(MenuEntry { text, enabled, command }) = entry else {
                menu.append(&gtk::SeparatorMenuItem::new());
                continue;
            };
            let item = gtk::MenuItem::with_label(text);
            item.set_sensitive(enabled);
            let proxy = self.proxy.clone();
            item.connect_activate(move |_| {
                let _ = proxy.send_event(UserEvent::Command(command.clone()));
            });
            menu.append(&item);
        }
        menu.show_all();
        // The click went to the process of the toolbar, so GTK does not know what the menu is for.
        let mut click = gdk::Event::new(gdk::EventType::ButtonPress);
        click.set_device(Some(&mouse));
        let (_, x, y, _) = window.device_position(&mouse);
        let place = gdk::Rectangle::new(x, y, 1, 1);
        menu.popup_at_rect(&window, &place, gdk::Gravity::SouthEast, gdk::Gravity::NorthWest, Some(&click));
        self.menu.replace(Some(menu));
    }

    pub fn build_tab(
        &self,
        _window: &Window,
        _shell: &WebView,
        mut builder: WebViewBuilder,
        opener: Option<Opener>,
    ) -> wry::Result<WebView> {
        let shared = opener.as_ref().and_then(|opener| Content::of(&opener.webview));
        let shared = shared.map(|content| Content { is_popup: true, ..content });
        if let Some(opener) = opener {
            builder = builder.with_related_view(opener.webview);
        }
        let tab = builder.build_gtk(&self.pages)?;
        let webview = tab.webview();
        let own = || {
            let manager = webview.user_content_manager().expect("wry gives each webview its manager");
            Content { manager, scripts: TabScripts::default(), is_popup: false }
        };
        unsafe { webview.set_data(CONTENT, shared.unwrap_or_else(own)) };
        Ok(tab)
    }
}

/// Without a Downloads folder in the user's settings, wry picks the folder Ferrium was started from.
pub fn choose_download_path(path: &mut PathBuf) {
    if glib::user_special_dir(UserDirectory::Downloads).is_some() {
        return;
    }
    let Some(folder) = downloads_dir() else { return };
    let Some(name) = path.file_name() else { return };
    if fs::create_dir_all(&folder).is_ok() {
        *path = free_name(&folder.join(name));
    }
}

pub fn show_in_folder(file: &Path) -> Result<(), Box<dyn Error>> {
    let folder = gio::File::for_path(file.parent().ok_or("the file has no folder")?);
    Ok(gio::AppInfo::launch_default_for_uri(&folder.uri(), None::<&gio::AppLaunchContext>)?)
}

pub fn become_default_browser() -> Result<&'static str, Box<dyn Error>> {
    let arguments = ["set", "default-web-browser", "ferrium.desktop"];
    if Command::new("xdg-settings").args(arguments).status()?.success() {
        Ok("Ferrium is your default browser now")
    } else {
        Err("xdg-settings failed".into())
    }
}

/// Ends when it is dropped.
pub struct FolderWatch(#[expect(dead_code)] gio::FileMonitor);

/// Sends the event whenever something changes in the folder.
pub fn watch_folder(
    folder: &Path,
    proxy: &EventLoopProxy<UserEvent>,
    event: fn() -> UserEvent,
) -> Result<FolderWatch, Box<dyn Error>> {
    let folder = gio::File::for_path(folder);
    let monitor = folder.monitor_directory(gio::FileMonitorFlags::NONE, gio::Cancellable::NONE)?;
    let proxy = proxy.clone();
    monitor.connect_changed(move |_, _, _, _| {
        let _ = proxy.send_event(event());
    });
    Ok(FolderWatch(monitor))
}

pub fn downloads_dir() -> Option<PathBuf> {
    glib::user_special_dir(UserDirectory::Downloads)
        .or_else(|| env::home_dir().map(|home| home.join("Downloads")))
}

/// The address of the page that opens a popup.
pub fn opening_page(opener: &Opener) -> Option<String> {
    opener.webview.uri().map(Into::into)
}

pub fn popup_response(tab: &WebView) -> NewWindowResponse {
    NewWindowResponse::Create { webview: tab.webview() }
}

/// GTK sizes the webviews itself, given the height of the toolbar. `toolbar` is what the page leaves free at the
/// top, or `None` if the toolbar is hidden. `shell_height` also has what covers the page.
pub fn layout(
    window: &Window,
    shell: &WebView,
    page: &WebView,
    toolbar: Option<f64>,
    shell_height: Option<f64>,
) -> wry::Result<()> {
    // GTK would enlarge a window that is too small for this.
    let window_height = window.inner_size().to_logical::<f64>(window.scale_factor()).height;
    let shell_height = shell_height.map(|height| height.min(window_height));
    if let Some(container) = shell.webview().parent() {
        container.set_visible(toolbar.is_some() || shell_height.is_some_and(|height| height < SHELL_HEIGHT));
        container.set_valign(if shell_height.is_some() { gtk::Align::Start } else { gtk::Align::Fill });
        container.set_size_request(-1, shell_height.unwrap_or(SHELL_HEIGHT).round() as i32);
    }
    if let Some(container) = page.webview().parent() {
        container.set_margin_top(toolbar.unwrap_or_default() as i32);
    }
    Ok(())
}

fn key(key: gdk::keys::Key) -> Option<Key> {
    use gdk::keys::constants as keys;

    Some(match key {
        // Shift+Tab arrives as its own key.
        keys::Tab | keys::KP_Tab | keys::ISO_Left_Tab => Key::Tab,
        keys::Left => Key::Left,
        keys::Right => Key::Right,
        keys::Page_Up | keys::KP_Page_Up => Key::PageUp,
        keys::Page_Down | keys::KP_Page_Down => Key::PageDown,
        keys::F3 => Key::Function(3),
        keys::F4 => Key::Function(4),
        keys::F5 => Key::Function(5),
        keys::F6 => Key::Function(6),
        keys::F11 => Key::Function(11),
        key => Key::Char(key.to_unicode()?.to_ascii_lowercase()),
    })
}

pub fn attach_tab(
    tab: &WebView,
    id: TabId,
    proxy: &EventLoopProxy<UserEvent>,
    blocker: &Rc<Blocker>,
) -> wry::Result<Hooks> {
    let webview = tab.webview();
    let sender = |event: fn(TabId) -> UserEvent| {
        let proxy = proxy.clone();
        move || {
            let _ = proxy.send_event(event(id));
        }
    };

    let events = proxy.clone();
    webview.connect_is_loading_notify(move |webview| {
        let _ = events.send_event(UserEvent::Loading(id, webview.is_loading()));
    });
    let events = proxy.clone();
    webview.connect_is_playing_audio_notify(move |webview| {
        let _ = events.send_event(UserEvent::Playing(id, webview.is_playing_audio()));
    });
    // Also covers in-page navigation, which never fires a page load.
    let reported = sender(UserEvent::AddressReported);
    webview.connect_uri_notify(move |_| reported());
    // The host of the page on screen. While loading, `uri` already gives the address of the next page.
    let host = Rc::new(RefCell::new(None));
    let committed = host.clone();
    let events = proxy.clone();
    let content = Content::of(&webview).expect("`build_tab` sets it");
    let (frame_content, frame_blocker) = (content.clone(), blocker.clone());
    let (page_content, blocker) = (content.clone(), blocker.clone());
    // The address of a blocked page whose notice is about to load, so that this is not blocked, too.
    let notice = Rc::new(RefCell::new(None::<String>));
    let shown = notice.clone();
    // Whether the first address of the tab comes from the page that has opened it.
    let is_opening = Rc::new(Cell::new(content.is_popup));
    let opened = is_opening.clone();
    // The entry of the page on screen in the history.
    let on_screen = Rc::new(RefCell::new(None));
    let shown_item = on_screen.clone();
    webview.connect_load_changed(move |webview, event| {
        if event == LoadEvent::Committed {
            *shown.borrow_mut() = None;
            opened.set(false);
            *shown_item.borrow_mut() = webview.back_forward_list().and_then(|history| history.current_item());
        }
        if matches!(event, LoadEvent::Started | LoadEvent::Redirected)
            && let Some(url) = webview.uri()
        {
            set_filter(id, &page_content, &blocker, &url);
        }
        if event == LoadEvent::Committed
            && let Some(url) = webview.uri()
        {
            *committed.borrow_mut() =
                url::Url::parse(&url).ok().and_then(|url| url.host_str().map(str::to_owned));
            let _ = events.send_event(UserEvent::Committed(id, url.into()));
        }
    });
    let events = proxy.clone();
    webview.connect_load_failed(move |webview, _, url, error| {
        let _ = events.send_event(UserEvent::Failed(id, url.to_owned()));
        // Pages also "fail" when the user stops them or when they turn into a download.
        if error.matches(NetworkError::Cancelled) || !is_failure(error) {
            return false;
        }
        show_page_error(webview, url, error.message());
        true
    });
    let events = proxy.clone();
    webview.connect_web_process_terminated(move |webview, _| {
        // Keeps the address, so that reloading tries it again.
        let Some(url) = webview.uri() else { return };
        let _ = events.send_event(UserEvent::Failed(id, url.to_string()));
        show_page_error(webview, &url, "The page crashed.");
    });
    if let Some(history) = webview.back_forward_list() {
        let changed = sender(UserEvent::Changed);
        // The bindings have no method for this signal.
        history.connect_local("changed", false, move |_| {
            changed();
            None
        });
    }
    if let Some(finder) = webview.find_controller() {
        let events = proxy.clone();
        finder.connect_found_text(move |_, matches| {
            let _ = events.send_event(UserEvent::Found(id, Some(matches), None));
        });
        let failed = sender(|id| UserEvent::Found(id, Some(0), None));
        finder.connect_failed_to_find_text(move |_| failed());
    }
    // On `window.close()`, wry destroys the page before any other handler of `close` runs.
    let closed = sender(UserEvent::Closed);
    webview.connect_destroy(move |_| closed());

    // Returning `false` lets WebKitGTK go on and make the window fullscreen.
    let entered = sender(|id| UserEvent::Fullscreen(id, true));
    webview.connect_enter_fullscreen(move |_| {
        entered();
        false
    });
    let left = sender(|id| UserEvent::Fullscreen(id, false));
    webview.connect_leave_fullscreen(move |_| {
        left();
        false
    });

    let events = proxy.clone();
    webview.connect_decide_policy(move |webview, decision, kind| {
        let block = |url: &str| {
            decision.ignore();
            *notice.borrow_mut() = Some(url.to_owned());
            let _ = events.send_event(UserEvent::Failed(id, url.to_owned()));
            webview.load_alternate_html(engine::BLOCKED_PAGE, url, Some(url));
            true
        };
        if kind == PolicyDecisionType::NavigationAction {
            let navigation = decision.downcast_ref::<NavigationPolicyDecision>();
            let Some(action) = navigation.and_then(|navigation| navigation.navigation_action()) else {
                return false;
            };
            let Some(request) = action.request() else { return false };
            let (Some(page), Some(url)) = (webview.uri(), request.uri()) else { return false };
            // Also called for the page itself, which starts over with its own script.
            add_scripts(&frame_content, &frame_blocker, &page, &url);

            // WebKitGTK does not tell whether this is for the page or for a frame. It gives the tab the
            // address beforehand if Ferrium asked for it.
            let method = request.http_method();
            let verdict = judge_page(&frame_blocker, &url, method.as_deref().unwrap_or("GET"));
            // WebKit hides elements by the rules it has when it asks for the page, before `Started`.
            if page == url && verdict == Verdict::Show && !frame_content.scripts.borrow().is_for(id, &url) {
                set_filter(id, &frame_content, &frame_blocker, &url);
            }
            let is_get = method.is_none_or(|method| method == "GET");
            return match verdict {
                Verdict::Block if page == url => {
                    let history = webview.back_forward_list();
                    let history = history.filter(|_| action.navigation_type() == NavigationType::BackForward);
                    let next = history.and_then(|history| {
                        let is_shown = |index| Some(history.nth_item(index)? == *on_screen.borrow().as_ref()?);
                        history.nth_item(direction(is_shown)?)
                    });
                    let Some(next) = next else { return block(&url) };
                    decision.ignore();
                    webview.go_to_back_forward_list_item(&next);
                    true
                }
                Verdict::Clean(clean) if page == url && is_get => {
                    decision.ignore();
                    if is_opening.get() {
                        let script = open_from_page(&clean);
                        let cancellable = gio::Cancellable::NONE;
                        webview.evaluate_javascript(&script, Some(WORLD), None, cancellable, |_| {});
                    } else {
                        webview.load_uri(&clean);
                    }
                    true
                }
                Verdict::Clean(clean)
                    if is_get && action.navigation_type() == NavigationType::LinkClicked =>
                {
                    follow_clean_link(webview, decision, &url, &clean);
                    true
                }
                _ => false,
            };
        }
        if kind != PolicyDecisionType::Response {
            return false;
        }
        let Some(response) = decision.downcast_ref::<ResponsePolicyDecision>() else {
            return false;
        };
        // WebKitGTK ignores files it cannot show unless told to download them.
        let download = !response.is_mime_type_supported()
            || response.response().is_some_and(|response| is_attachment(&response));
        if download {
            decision.download();
            return true;
        }
        // Only now is it certain which page follows a link.
        if response.is_main_frame_main_resource()
            && let Some(request) = response.request()
            && let Some(url) = request.uri()
        {
            let method = request.http_method();
            let method = method.as_deref().unwrap_or("GET");
            let is_notice = notice.borrow().as_deref() == Some(&*url);
            if !is_notice && judge_page(&frame_blocker, &url, method) == Verdict::Block {
                return block(&url);
            }
            if !frame_content.scripts.borrow().is_for(id, &url) {
                set_filter(id, &frame_content, &frame_blocker, &url);
            }
        }
        false
    });
    // WebKitGTK denies every request unless told otherwise.
    webview.connect_permission_request(move |webview, request| {
        ask_permission(webview, request, host.borrow().as_deref())
    });
    Ok(Hooks { id, content })
}

/// Whether the page is broken, rather than something that WebKitGTK does not show as a page.
fn is_failure(error: &glib::Error) -> bool {
    error.kind::<PolicyError>().is_none() && error.kind::<PluginError>().is_none()
}

/// Keeps the address, so that reloading tries it again.
fn show_page_error(webview: &webkit2gtk::WebView, url: &str, reason: &str) {
    let page = url::Url::parse(url).ok();
    let host = page.as_ref().and_then(|page| page.host_str()).unwrap_or(url);
    webview.load_alternate_html(&error_page(host, reason), url, Some(url));
}

/// Follows a link without the parameters that only serve tracking. If the link may be in a frame, it stays as
/// it is, as this would open it in place of the whole page.
fn follow_clean_link(webview: &webkit2gtk::WebView, decision: &PolicyDecision, url: &str, clean: &str) {
    // A click gives the link the focus.
    let script = format!(
        "(() => {{
          const link = document.activeElement;
          if (!(link instanceof HTMLAnchorElement) || link.href !== {} || link.referrerPolicy
            || !['', '_self'].includes(link.target) || link.relList.contains('noreferrer')) throw 0;
          {};
        }})()",
        engine::quote(url),
        open_from_page(clean),
    );
    let decision = decision.clone();
    webview.evaluate_javascript(&script, Some(WORLD), None, gio::Cancellable::NONE, move |followed| {
        if followed.is_ok() { decision.ignore() } else { decision.use_() }
    });
}

/// WebKitGTK does not tell how much it blocks.
pub fn blocked_requests(_hooks: &Hooks) -> Option<u32> {
    None
}

/// Compiled rules. The bindings leave them out.
pub struct RuleSet(NonNull<ffi::WebKitUserContentFilter>);

impl Drop for RuleSet {
    fn drop(&mut self) {
        unsafe { ffi::webkit_user_content_filter_unref(self.0.as_ptr()) };
    }
}

/// Where the rules go when WebKitGTK has loaded or compiled them.
struct Target {
    installation: Rc<RefCell<Installation>>,
    name: String,
    compiled: bool,
}

/// Sends `UserEvent::FilterChanged` when it is done.
pub fn install_list(blocker: &Rc<Blocker>, list: PreparedList, proxy: &EventLoopProxy<UserEvent>) {
    let Some(folder) = data_dir().map(|folder| folder.join("filters")) else { return };
    let (installation, rules) = Installation::new(blocker, list, proxy);
    let cancel = ptr::null_mut();
    unsafe {
        let store = ffi::webkit_user_content_filter_store_new(folder.to_glib_none().0);
        for NamedRules { name, json } in rules {
            let c_name = CString::new(&*name).expect("the name has no zero byte");
            let target = Target { installation: installation.clone(), name, compiled: json.is_none() };
            let data = Box::into_raw(Box::new(target)).cast();
            let (name, done) = (c_name.as_ptr(), Some(installed as _));
            if let Some(json) = json.map(glib::Bytes::from_owned) {
                let json = json.to_glib_none().0;
                ffi::webkit_user_content_filter_store_save(store, name, json, cancel, done, data);
            } else {
                ffi::webkit_user_content_filter_store_load(store, name, cancel, done, data);
            }
        }
        // Loading and compiling hold the store themselves.
        glib::gobject_ffi::g_object_unref(store.cast());
    }
}

/// Deletes compiled rules. Tabs that still use them keep them.
pub fn remove_rules(names: &[String]) {
    let Some(folder) = data_dir().map(|folder| folder.join("filters")) else { return };
    unsafe {
        let store = ffi::webkit_user_content_filter_store_new(folder.to_glib_none().0);
        for name in names {
            let name = name.to_glib_none();
            let (cancel, data) = (ptr::null_mut(), ptr::null_mut());
            ffi::webkit_user_content_filter_store_remove(store, name.0, cancel, None, data);
        }
        // Removing holds the store itself.
        glib::gobject_ffi::g_object_unref(store.cast());
    }
}

unsafe extern "C" fn installed(
    store: *mut glib::gobject_ffi::GObject,
    result: *mut gio::ffi::GAsyncResult,
    data: glib::ffi::gpointer,
) {
    let mut error = ptr::null_mut();
    let (Target { installation, name, .. }, rules) = unsafe {
        let target = *Box::from_raw(data.cast::<Target>());
        let finish = if target.compiled {
            ffi::webkit_user_content_filter_store_load_finish
        } else {
            ffi::webkit_user_content_filter_store_save_finish
        };
        (target, finish(store.cast(), result, &mut error))
    };
    let rules = NonNull::new(rules).map(RuleSet).ok_or_else(|| {
        let error: glib::Error = unsafe { glib::translate::from_glib_full(error) };
        error.to_string()
    });
    installation.borrow_mut().add(&name, rules);
}

/// Blocks ads from now on, if that is wanted on this page.
pub fn apply_filter(_tab: &WebView, hooks: &Hooks, blocker: &Blocker, page: &str) {
    set_filter(hooks.id, &hooks.content, blocker, page);
}

/// The next page may have failed or become a download, so that this one stays.
pub fn restore_filter(tab: &WebView, hooks: &Hooks, blocker: &Blocker, page: &str) {
    if !hooks.content.scripts.borrow().is_for(hooks.id, page) {
        apply_filter(tab, hooks, blocker, page);
    }
}

fn set_filter(id: TabId, content: &Content, blocker: &Blocker, page: &str) {
    let Content { manager, scripts, .. } = content;
    manager.remove_all_filters();
    if let Some(filter) = &*blocker.filter.borrow()
        && blocker.is_active_on(page)
    {
        for RuleSet(rules) in filter.rules_for(page) {
            unsafe {
                ffi::webkit_user_content_manager_add_filter(manager.to_glib_none().0, rules.as_ptr());
            }
        }
    }
    // The scripts that wry adds only serve its IPC, which pages must not have.
    manager.remove_all_scripts();
    let pages = scripts.borrow_mut().start(id, page);
    for page in pages {
        add_scripts(content, blocker, &page, &page);
    }
}

fn add_scripts(content: &Content, blocker: &Blocker, page: &str, url: &str) {
    for script in new_scripts(blocker, &content.scripts, page, url) {
        let (frames, time) = (UserContentInjectedFrames::AllFrames, UserScriptInjectionTime::Start);
        content.manager.add_script(&UserScript::new(&script.source, frames, time, &[], &[]));
    }
}

/// The answer arrives as `UserEvent::Found`.
pub fn find(tab: &WebView, _id: TabId, _proxy: &EventLoopProxy<UserEvent>, query: &FindQuery) {
    let Some(finder) = tab.webview().find_controller() else { return };
    if query.text.is_empty() {
        finder.search_finish();
    } else if query.again && finder.search_text().is_some_and(|text| text == query.text) {
        if query.backwards { finder.search_previous() } else { finder.search_next() }
    } else {
        let mut options = FindOptions::CASE_INSENSITIVE | FindOptions::WRAP_AROUND;
        options.set(FindOptions::BACKWARDS, query.backwards);
        finder.search(&query.text, options.bits(), MAX_MATCHES);
    }
}

pub fn stop_find(tab: &WebView) {
    if let Some(finder) = tab.webview().find_controller() {
        finder.search_finish();
    }
}

fn is_attachment(response: &webkit2gtk::URIResponse) -> bool {
    response
        .http_headers()
        .and_then(|headers| headers.one("Content-Disposition"))
        .is_some_and(|value| value.trim_start().to_ascii_lowercase().starts_with("attachment"))
}

/// Names the site in the tab, also when a frame asks: frames of other sites only get to ask if that site
/// lets them.
fn ask_permission(
    webview: &webkit2gtk::WebView,
    request: &PermissionRequest,
    host: Option<&str>,
) -> bool {
    let wanted = if let Some(media) = request.downcast_ref::<UserMediaPermissionRequest>() {
        match (media.is_for_audio_device(), media.is_for_video_device()) {
            (true, true) => "use your camera and microphone",
            (true, false) => "use your microphone",
            (false, true) => "use your camera",
            (false, false) => "see your screen",
        }
    } else if request.is::<GeolocationPermissionRequest>() {
        "know your location"
    } else if request.is::<NotificationPermissionRequest>() {
        "show notifications"
    } else {
        return false;
    };

    let site = host.unwrap_or("This page");
    let parent = webview.toplevel().and_then(|window| window.downcast::<gtk::Window>().ok());
    let dialog = gtk::MessageDialog::new(
        parent.as_ref(),
        gtk::DialogFlags::MODAL | gtk::DialogFlags::DESTROY_WITH_PARENT,
        gtk::MessageType::Question,
        gtk::ButtonsType::None,
        &format!("{site} wants to {wanted}."),
    );
    dialog.add_button("Block", gtk::ResponseType::Reject);
    dialog.add_button("Allow", gtk::ResponseType::Accept);
    dialog.set_default_response(gtk::ResponseType::Reject);
    let request = request.clone();
    dialog.connect_response(move |dialog, response| {
        if response == gtk::ResponseType::Accept {
            request.allow();
        } else {
            request.deny();
        }
        dialog.close();
    });
    dialog.show();
    true
}

pub fn is_loading(tab: &WebView) -> bool {
    tab.webview().is_loading()
}

pub fn reload_without_cache(tab: &WebView, _hooks: &Hooks, _page: &str) -> wry::Result<()> {
    tab.webview().reload_bypass_cache();
    Ok(())
}

pub fn set_muted(tab: &WebView, muted: bool) -> wry::Result<()> {
    tab.webview().set_is_muted(muted);
    Ok(())
}

pub fn stop(tab: &WebView) -> wry::Result<()> {
    tab.webview().stop_loading();
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn deletes_only_its_own_folders() {
        assert!(is_private_data(&format!("{PRIVATE_DATA}{}", process::id())));
        for name in ["ferrium-private-", "ferrium-private-backup", "ferrium-private-1-old", "other-1"] {
            assert!(!is_private_data(name), "{name}");
        }
    }
}
