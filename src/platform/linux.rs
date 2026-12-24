// Copyright (C) 2026 PierrunoYT
// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission under GPLv3 section 7: see LICENSE-EXCEPTION.md.

//! WebKitGTK, and the parts of it that wry does not expose.

use std::{
    cell::{Cell, RefCell},
    env,
    error::Error,
    ffi::CString,
    fs,
    path::PathBuf,
    process::Command,
    ptr::{self, NonNull},
    rc::Rc,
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
    FindControllerExt, FindOptions, GeolocationPermissionRequest, LoadEvent, NavigationPolicyDecision,
    NavigationPolicyDecisionExt, NotificationPermissionRequest, PermissionRequest, PermissionRequestExt,
    PolicyDecisionExt, PolicyDecisionType, ResponsePolicyDecision, ResponsePolicyDecisionExt,
    URIRequestExt, URIResponseExt, UserContentInjectedFrames, UserContentManager, UserContentManagerExt,
    UserMediaPermissionRequest, UserMediaPermissionRequestExt, UserScript, UserScriptInjectionTime,
    WebContextExt, WebViewExt, ffi,
};
use wry::{
    NewWindowOpener, NewWindowResponse, WebView, WebViewBuilder, WebViewBuilderExtUnix,
    WebViewExtUnix,
};

use super::{
    rules::{Installation, NamedRules, PreparedList, TabScripts, new_scripts},
    shortcuts::{Key, Modifiers, shortcut},
};
use crate::{FindQuery, SHELL_HEIGHT, TabId, UserEvent, blocker::Blocker};

pub const START_HINT: &str = "It needs WebKitGTK 4.1 and user namespaces. See the README.";
const ICON: &[u8] = include_bytes!(concat!(env!("OUT_DIR"), "/icon.rgba"));
const ICON_SIZE: u32 = 128;
/// Pages with more matches only say so.
const MAX_MATCHES: u32 = 1000;

pub type Opener = NewWindowOpener;

/// The key of the `Content` that a webview uses.
const CONTENT: &str = "ferrium-content";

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
}

impl Host {
    pub fn new(
        window: &Window,
        proxy: &EventLoopProxy<UserEvent>,
        _shell_focused: &Rc<Cell<bool>>,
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
        Ok(Self { shell, pages })
    }

    pub fn build_shell(&self, _window: &Window, builder: WebViewBuilder) -> wry::Result<WebView> {
        builder.build_gtk(&self.shell)
    }

    pub fn build_tab(
        &self,
        _window: &Window,
        _shell: &WebView,
        mut builder: WebViewBuilder,
        opener: Option<Opener>,
    ) -> wry::Result<WebView> {
        let shared = opener.as_ref().and_then(|opener| Content::of(&opener.webview));
        if let Some(opener) = opener {
            builder = builder.with_related_view(opener.webview);
        }
        let tab = builder.build_gtk(&self.pages)?;
        let webview = tab.webview();
        let own = || {
            let manager = webview.user_content_manager().expect("wry gives each webview its manager");
            Content { manager, scripts: TabScripts::default() }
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
    let Some(folder) = env::home_dir().map(|home| home.join("Downloads")) else { return };
    let Some(name) = path.file_name().map(PathBuf::from) else { return };
    if fs::create_dir_all(&folder).is_err() {
        return;
    }
    *path = folder.join(&name);
    let stem = name.file_stem().unwrap_or_default().to_string_lossy();
    let extension = name.extension().map(|e| format!(".{}", e.to_string_lossy()));
    let extension = extension.unwrap_or_default();
    let mut counter = 1;
    while path.exists() {
        path.set_file_name(format!("{stem} ({counter}){extension}"));
        counter += 1;
    }
}

/// The address of the page that opens a popup.
pub fn opening_page(opener: &Opener) -> Option<String> {
    opener.webview.uri().map(Into::into)
}

pub fn popup_response(tab: &WebView) -> NewWindowResponse {
    NewWindowResponse::Create { webview: tab.webview() }
}

/// GTK sizes the webviews itself, given the height of the toolbar.
pub fn layout(
    window: &Window,
    shell: &WebView,
    page: &WebView,
    shell_visible: bool,
    shell_height: Option<f64>,
) -> wry::Result<()> {
    // GTK would enlarge a window that is too small for this.
    let window_height = window.inner_size().to_logical::<f64>(window.scale_factor()).height;
    let shell_height = shell_height.map(|height| height.min(window_height));
    if let Some(container) = shell.webview().parent() {
        container.set_visible(shell_visible);
        container.set_valign(if shell_height.is_some() { gtk::Align::Start } else { gtk::Align::Fill });
        container.set_size_request(-1, shell_height.unwrap_or(SHELL_HEIGHT).round() as i32);
    }
    if let Some(container) = page.webview().parent() {
        container.set_margin_top(if shell_visible { SHELL_HEIGHT as i32 } else { 0 });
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
    webview.connect_load_changed(move |webview, event| {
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
    webview.connect_load_failed(move |_, _, url, _| {
        let _ = events.send_event(UserEvent::Failed(id, url.to_owned()));
        // WebKitGTK shows the error.
        false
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
            let _ = events.send_event(UserEvent::Found(id, Some(matches)));
        });
        let failed = sender(|id| UserEvent::Found(id, Some(0)));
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

    // WebKitGTK ignores files it cannot show unless told to download them.
    webview.connect_decide_policy(move |webview, decision, kind| {
        if kind == PolicyDecisionType::NavigationAction {
            let decision = decision.downcast_ref::<NavigationPolicyDecision>();
            let request = decision.and_then(|decision| decision.navigation_action()?.request());
            // Also called for the page itself, which starts over with its own script.
            if let (Some(page), Some(url)) = (webview.uri(), request.and_then(|request| request.uri())) {
                add_scripts(&frame_content, &frame_blocker, &page, &url);
            }
        }
        if kind != PolicyDecisionType::Response {
            return false;
        }
        let Some(response) = decision.downcast_ref::<ResponsePolicyDecision>() else {
            return false;
        };
        let download = !response.is_mime_type_supported()
            || response.response().is_some_and(|response| is_attachment(&response));
        if download {
            decision.download();
        }
        download
    });
    // WebKitGTK denies every request unless told otherwise.
    webview.connect_permission_request(move |webview, request| {
        ask_permission(webview, request, host.borrow().as_deref())
    });
    Ok(Hooks { id, content })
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
    let Content { manager, scripts } = content;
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

pub fn stop(tab: &WebView) -> wry::Result<()> {
    tab.webview().stop_loading();
    Ok(())
}
