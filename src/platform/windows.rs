// Copyright (C) 2026 PierrunoYT
// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission under GPLv3 section 7: see LICENSE-EXCEPTION.md.

//! WebView2, and the events of it that wry does not expose.

use std::{
    cell::Cell,
    env,
    error::Error,
    fs::{self, File, TryLockError},
    io::{self, Write},
    path::{Path, PathBuf},
    rc::Rc,
    sync::Mutex,
    thread,
    time::{Duration, Instant, SystemTime},
};

use tao::{
    dpi::LogicalSize,
    event_loop::{EventLoop, EventLoopProxy},
    platform::windows::{IconExtWindows, WindowBuilderExtWindows, WindowExtWindows},
    window::{Icon, Window, WindowBuilder},
};
use webview2_com::{
    AcceleratorKeyPressedEventHandler, ClearBrowsingDataCompletedHandler,
    ContainsFullScreenElementChangedEventHandler, DownloadStartingEventHandler, FocusChangedEventHandler,
    HistoryChangedEventHandler, IsDocumentPlayingAudioChangedEventHandler,
    Microsoft::Web::WebView2::Win32::*, NavigationCompletedEventHandler, NavigationStartingEventHandler,
    NewWindowRequestedEventHandler, ProcessFailedEventHandler, SaveFileSecurityCheckStartingEventHandler,
    SourceChangedEventHandler, StateChangedEventHandler, WindowCloseRequestedEventHandler,
    ZoomFactorChangedEventHandler, take_pwstr,
};
use windows::{
    Win32::Foundation::{
        E_INVALIDARG, ERROR_SHARING_VIOLATION, HANDLE, HWND, LPARAM, LRESULT, POINT, WAIT_OBJECT_0, WPARAM,
    },
    Win32::Storage::FileSystem::{
        FILE_NOTIFY_CHANGE_FILE_NAME, FindFirstChangeNotificationW, FindNextChangeNotification,
    },
    Win32::System::Threading::{INFINITE, WaitForSingleObject},
    Win32::UI::{
        Input::KeyboardAndMouse::*,
        Shell::{
            AssocIsDangerous, DefSubclassProc, FOLDERID_Downloads, ILCreateFromPathW, ILFree, KF_FLAG_DEFAULT,
            SHGetKnownFolderPath, SHOpenFolderAndSelectItems, SetWindowSubclass, ShellExecuteW,
        },
        WindowsAndMessaging::{
            ASFW_ANY, AllowSetForegroundWindow, AppendMenuW, CreatePopupMenu, DestroyMenu, DestroyWindow,
            GW_CHILD, GetCursorPos, GetTopWindow, GetWindow, MB_ICONERROR, MB_OK, MF_GRAYED, MF_SEPARATOR,
            MF_STRING, MessageBoxW, SW_SHOWNORMAL, SWP_NOACTIVATE, SWP_NOMOVE, SWP_NOSIZE, SetWindowPos,
            SC_KEYMENU, TPM_RETURNCMD, TPM_RIGHTBUTTON, TrackPopupMenu, WM_SYSCOMMAND,
        },
    },
    core::{BOOL, HSTRING, Interface, PWSTR, w},
};
use wry::{
    WebView, WebViewBuilder, WebViewBuilderExtWindows, WebViewExtWindows,
    raw_window_handle::{HasWindowHandle, RawWindowHandle},
};

use super::{
    bounds::{page_bounds, shell_bounds},
    requests,
    shortcuts::{Key, Modifiers, shortcut},
};
use crate::{MenuEntry, SHELL_HEIGHT, TabId, UserEvent, blocker::Blocker};

pub const START_HINT: &str =
    "It needs the Microsoft Edge WebView2 Runtime, which is included in Windows 11.";
/// Replaces wry's defaults, which turn off SmartScreen and let every page autoplay sound.
const BROWSER_ARGS: &str = "--disable-features=msWebOOUI,msPdfOOUI";
/// Resource number that `winresource` gives the icon embedded by `build.rs`.
const ICON_RESOURCE: u16 = 1;

/// Popups arrive as `UserEvent::NewWindow`, so tabs are never built for an opener here.
#[derive(Clone, Copy)]
pub enum Opener {}

pub type Hooks = requests::TabBlocker;

/// A request for a popup. The opening page is blocked until this is dropped, without a popup unless `open`
/// has given it a tab.
pub struct PopupRequest {
    args: ICoreWebView2NewWindowRequestedEventArgs,
    deferral: ICoreWebView2Deferral,
}

impl Drop for PopupRequest {
    fn drop(&mut self) {
        if let Err(error) = unsafe { self.deferral.Complete() } {
            eprintln!("ferrium: cannot complete a popup: {error}");
        }
    }
}

impl PopupRequest {
    /// Hands the popup its tab, which must not have loaded anything yet.
    pub fn open(self, tab: &WebView, hooks: &Hooks) -> wry::Result<()> {
        let mut url = PWSTR::null();
        unsafe { self.args.Uri(&mut url) }?;
        let webview = tab.webview();
        let target = webview.clone();
        Ok(hooks.prepare_popup(&webview, &take_pwstr(url), move || {
            let request = self;
            unsafe { request.args.SetNewWindow(&target) }
        })?)
    }
}

/// The files of the downloads that wait for the user.
static WAITING: Mutex<Vec<PathBuf>> = Mutex::new(Vec::new());

/// The question whether to keep a download that could harm the computer, such as a program. The file has another
/// name until the user has answered. Without an answer, WebView2 deletes it.
pub struct KeepRequest {
    args: ICoreWebView2SaveFileSecurityCheckStartingEventArgs,
    deferral: ICoreWebView2Deferral,
    pub path: PathBuf,
}

impl KeepRequest {
    fn new(
        args: ICoreWebView2SaveFileSecurityCheckStartingEventArgs,
        path: PathBuf,
    ) -> windows::core::Result<Self> {
        unsafe {
            args.SetCancelSave(true)?;
            let deferral = args.GetDeferral()?;
            waiting().push(path.clone());
            Ok(Self { args, deferral, path })
        }
    }

    /// Windows still checks the program when the user starts it, as the file is marked as one from the internet.
    pub fn keep(self) -> windows::core::Result<()> {
        unsafe {
            self.args.SetSuppressDefaultPolicy(true)?;
            self.args.SetCancelSave(false)
        }
    }
}

impl Drop for KeepRequest {
    fn drop(&mut self) {
        waiting().retain(|path| *path != self.path);
        if let Err(error) = unsafe { self.deferral.Complete() } {
            eprintln!("ferrium: cannot answer whether to keep a download: {error}");
        }
    }
}

/// Whether opening this type of file can run a program.
fn is_dangerous(file: &Path) -> bool {
    let Some(extension) = file.extension().map(|extension| extension.to_string_lossy().to_lowercase()) else {
        return false;
    };
    match &*extension {
        // Windows shows what is in them.
        "7z" | "gz" | "rar" | "tar" => false,
        // Missing in the list of Windows.
        "application" | "appinstaller" | "appx" | "appxbundle" | "diagcab" | "dll" | "jar" | "msix"
        | "msixbundle" | "py" | "pyw" | "rdp" | "search-ms" | "sys" | "xll" => true,
        _ => unsafe { AssocIsDangerous(&HSTRING::from(format!(".{extension}"))) }.as_bool(),
    }
}

fn waiting() -> std::sync::MutexGuard<'static, Vec<PathBuf>> {
    WAITING.lock().unwrap_or_else(|error| error.into_inner())
}

/// Loads the first page of a tab.
pub fn load_first(tab: &WebView, hooks: &Hooks, url: &str) -> wry::Result<()> {
    let webview = tab.webview();
    let (target, address) = (webview.clone(), HSTRING::from(url));
    Ok(hooks.prepare(&webview, url, move || unsafe { target.Navigate(&address) })?)
}

/// Tries again while WebView2 refuses to make a webview. It does that for a moment when several windows start
/// or close at once, as after a crash. `cause` finds the error itself.
pub fn retry<T, E>(
    mut attempt: impl FnMut() -> Result<T, E>,
    cause: fn(&E) -> &(dyn Error + 'static),
) -> Result<T, E> {
    let end = Instant::now() + Duration::from_secs(5);
    loop {
        match attempt() {
            Err(error) if is_refused(cause(&error)) && Instant::now() < end => {
                eprintln!("ferrium: trying again: {}", cause(&error));
                thread::sleep(Duration::from_millis(100));
            }
            result => return result,
        }
    }
}

fn is_refused(error: &(dyn Error + 'static)) -> bool {
    use webview2_com::Error::WindowsError;
    matches!(
        error.downcast_ref(),
        Some(wry::Error::WebView2Error(WindowsError(error))) if error.code() == E_INVALIDARG
    )
}

/// Removes the empty window that wry leaves in front of the page when WebView2 refuses to make a webview.
fn remove_empty_container(window: &Window) {
    let Ok(RawWindowHandle::Win32(handle)) = window.window_handle().map(|handle| handle.as_raw()) else {
        return;
    };
    unsafe {
        // Those of the toolbar and the other tabs contain a window of WebView2.
        if let Ok(front) = GetTopWindow(Some(HWND(handle.hwnd.get() as _)))
            && GetWindow(front, GW_CHILD).is_err()
        {
            let _ = DestroyWindow(front);
        }
    }
}

pub fn show_error(message: &str) {
    unsafe { MessageBoxW(None, &HSTRING::from(message), w!("Ferrium"), MB_OK | MB_ICONERROR) };
}

pub fn data_dir() -> Option<PathBuf> {
    Some(PathBuf::from(env::var_os("LOCALAPPDATA")?).join("Ferrium"))
}

/// Hides the page of a closed tab if it has running downloads. Returns whether to keep it until they end, as only
/// their page tells.
pub fn keep_for_downloads(tab: &WebView, hooks: &Hooks, proxy: &EventLoopProxy<UserEvent>) -> bool {
    if hooks.downloads.borrow().is_empty() {
        return false;
    }
    let exists = tab.set_visible(false).is_ok();
    if !exists || hooks.opening.get() {
        // A link opened the tab for a file. Some versions of WebView2 close such a page themselves, now or in a
        // moment, and then it does not tell anymore.
        for (url, path) in &*hooks.downloads.borrow() {
            watch_download(url.clone(), path.clone(), proxy);
        }
    }
    if exists {
        // The page itself is closed for the user, so it must not go on. If it objects, it is at least quiet.
        let _ = set_muted(tab, true);
        let _ = tab.load_url("about:blank");
    }
    exists
}

/// Reports the end of a download that WebView2 does not report. Until then, nobody else can write to its file, and
/// WebView2 deletes that if the download fails.
fn watch_download(url: String, path: PathBuf, proxy: &EventLoopProxy<UserEvent>) {
    let sender = Sender(proxy.clone());
    thread::spawn(move || {
        let sender = sender;
        // WebView2 makes the file a little later than it reports the download.
        let mut end = Instant::now() + Duration::from_secs(5);
        let success = loop {
            if waiting().contains(&path) {
                end = Instant::now() + Duration::from_secs(5);
            }
            match File::options().write(true).open(&path) {
                Ok(_) => break true,
                Err(error) if error.raw_os_error() == Some(ERROR_SHARING_VIOLATION.0 as i32) => {
                    end = Instant::now() + Duration::from_secs(1);
                }
                // While Windows deletes a file, it denies access to it.
                Err(error) if Instant::now() > end => break error.kind() != io::ErrorKind::NotFound,
                Err(_) => {}
            }
            thread::sleep(Duration::from_millis(200));
        };
        let _ = sender.0.send_event(UserEvent::Downloaded { url, path: Some(path), success });
    });
}

pub fn show_in_folder(file: &Path) -> Result<(), Box<dyn Error>> {
    unsafe {
        let item = ILCreateFromPathW(&HSTRING::from(file));
        if item.is_null() {
            return Err("Windows does not find the file".into());
        }
        let shown = SHOpenFolderAndSelectItems(item, None, 0);
        ILFree(Some(item));
        Ok(shown?)
    }
}

/// Deletes the cookies, other data and cache of all websites. Unlike what wry does, this keeps the list of
/// downloads and the permissions of websites.
pub fn clear_site_data(tab: &WebView) -> wry::Result<()> {
    let kinds = COREWEBVIEW2_BROWSING_DATA_KINDS_ALL_SITE | COREWEBVIEW2_BROWSING_DATA_KINDS_DISK_CACHE;
    let handler = ClearBrowsingDataCompletedHandler::create(Box::new(|result| {
        if let Err(error) = result {
            eprintln!("ferrium: cannot delete the data of websites: {error}");
        }
        Ok(())
    }));
    let profile = unsafe { tab.webview().cast::<ICoreWebView2_13>()?.Profile() }?;
    Ok(unsafe { profile.cast::<ICoreWebView2Profile2>()?.ClearBrowsingData(kinds, &handler) }?)
}

/// Only the user can choose the default browser, in the settings of Windows. The installer lists Ferrium there.
pub fn become_default_browser() -> Result<&'static str, Box<dyn Error>> {
    let page = w!("ms-settings:defaultapps?registeredAppUser=Ferrium");
    let result = unsafe { ShellExecuteW(None, w!("open"), page, None, None, SW_SHOWNORMAL) };
    // Smaller values are errors.
    if result.0 as usize > 32 {
        Ok("Choose Ferrium in the settings of Windows")
    } else {
        Err(windows::core::Error::from_thread().into())
    }
}

/// Lets the Ferrium that opens the addresses of this one come to the front.
pub fn allow_others_to_focus() {
    let _ = unsafe { AllowSetForegroundWindow(ASFW_ANY) };
}

/// Sends events from other threads.
struct Sender(EventLoopProxy<UserEvent>);
// The channel itself can be used by several threads. Only some of the events cannot go to another one, and the
// threads here neither make nor receive those.
unsafe impl Send for Sender {}

/// The thread that watches ends with Ferrium.
pub struct FolderWatch;

/// Sends the event whenever a file appears in the folder.
pub fn watch_folder(
    folder: &Path,
    proxy: &EventLoopProxy<UserEvent>,
    event: fn() -> UserEvent,
) -> Result<FolderWatch, Box<dyn Error>> {
    let changes = unsafe {
        FindFirstChangeNotificationW(&HSTRING::from(folder), false, FILE_NOTIFY_CHANGE_FILE_NAME)
    }?;
    let (changes, sender) = (changes.0 as usize, Sender(proxy.clone()));
    thread::spawn(move || {
        let (changes, sender) = (HANDLE(changes as _), sender);
        while unsafe { WaitForSingleObject(changes, INFINITE) } == WAIT_OBJECT_0 {
            let _ = sender.0.send_event(event());
            if unsafe { FindNextChangeNotification(changes) }.is_err() {
                break;
            }
        }
    });
    Ok(FolderWatch)
}

pub fn downloads_dir() -> Option<PathBuf> {
    let folder = unsafe { SHGetKnownFolderPath(&FOLDERID_Downloads, KF_FLAG_DEFAULT, None) }.ok()?;
    Some(take_pwstr(folder).into())
}

pub fn with_icon(
    builder: WindowBuilder,
    event_loop: &EventLoop<UserEvent>,
) -> Result<WindowBuilder, Box<dyn Error>> {
    let scale = event_loop.primary_monitor().map_or(1.0, |monitor| monitor.scale_factor());
    let icon = |size: f64| {
        Icon::from_resource(ICON_RESOURCE, Some(LogicalSize::new(size, size).to_physical(scale)))
    };
    Ok(builder.with_window_icon(Some(icon(16.0)?)).with_taskbar_icon(Some(icon(32.0)?)))
}

/// How long a private window leaves the profile of a closed one alone. WebView2 needs a moment to forget its
/// data, and refuses to make tabs until then.
const PROFILE_REST: Duration = Duration::from_secs(30);

/// The WebView2 profile of a private window. WebView2 forgets its data after the last tab that uses it, so two
/// windows must not share one.
struct PrivateProfile {
    name: String,
    /// Locked while the window is open, and not empty. Its time tells when that was.
    lock: File,
}

impl PrivateProfile {
    /// Takes the first profile that no other window uses. WebView2 keeps an empty folder for each, so a new name
    /// every time would fill the disk.
    fn new(folder: &Path) -> io::Result<Self> {
        fs::create_dir_all(folder)?;
        let mut number = 0;
        loop {
            number += 1;
            let name = format!("private-{number}");
            let path = folder.join(format!("{name}.lock"));
            let used = fs::metadata(&path).and_then(|file| file.modified());
            if used.is_ok_and(|used| used.elapsed().is_ok_and(|time| time < PROFILE_REST)) {
                continue;
            }
            let mut lock = File::options().write(true).create(true).truncate(false).open(path)?;
            match lock.try_lock() {
                Ok(()) => {}
                Err(TryLockError::WouldBlock) => continue,
                Err(TryLockError::Error(error)) => return Err(error),
            }
            if lock.metadata()?.len() > 0 {
                // The window crashed, maybe just now.
                Self::release(&lock)?;
                continue;
            }
            lock.write_all(b"open")?;
            return Ok(Self { name, lock });
        }
    }

    fn release(lock: &File) -> io::Result<()> {
        lock.set_len(0)?;
        lock.set_modified(SystemTime::now())
    }
}

impl Drop for PrivateProfile {
    fn drop(&mut self) {
        if let Err(error) = Self::release(&self.lock) {
            eprintln!("ferrium: cannot save when the private window was closed: {error}");
        }
    }
}

pub struct Host {
    proxy: EventLoopProxy<UserEvent>,
    shell_focused: Rc<Cell<bool>>,
    private: Option<PrivateProfile>,
}

impl Host {
    pub fn new(
        window: &Window,
        proxy: &EventLoopProxy<UserEvent>,
        shell_focused: &Rc<Cell<bool>>,
        private: bool,
    ) -> Result<Self, Box<dyn Error>> {
        unsafe { SetWindowSubclass(HWND(window.hwnd() as _), Some(ignore_alt), 1, 0) }.ok()?;
        let private = if private {
            let folder = data_dir().ok_or("the folder for the browser profile is unknown")?;
            Some(PrivateProfile::new(&folder)?)
        } else {
            None
        };
        Ok(Self { proxy: proxy.clone(), shell_focused: shell_focused.clone(), private })
    }

    pub fn build_shell(&self, window: &Window, builder: WebViewBuilder) -> wry::Result<WebView> {
        let shell = builder
            .with_additional_browser_args(BROWSER_ARGS)
            .with_browser_accelerator_keys(false)
            .with_bounds(shell_bounds(window))
            .build_as_child(window)?;
        self.attach_input(&shell.controller(), true)?;
        let proxy = self.proxy.clone();
        on_process_failed(&shell.webview(), move |kind| {
            let event = match kind {
                COREWEBVIEW2_PROCESS_FAILED_KIND_BROWSER_PROCESS_EXITED => UserEvent::EngineCrashed,
                COREWEBVIEW2_PROCESS_FAILED_KIND_RENDER_PROCESS_EXITED => UserEvent::ShellCrashed,
                _ => return,
            };
            let _ = proxy.send_event(event);
        })?;
        Ok(shell)
    }

    pub fn build_tab(
        &self,
        window: &Window,
        shell: &WebView,
        builder: WebViewBuilder,
        _opener: Option<Opener>,
    ) -> wry::Result<WebView> {
        let mut builder = builder
            // Sharing the environment shares the cookies and lets popups reach their opener.
            .with_environment(shell.environment())
            .with_bounds(page_bounds(window, Some(SHELL_HEIGHT)));
        if let Some(profile) = &self.private {
            builder = builder.with_incognito(true).with_profile_name(&profile.name);
        }
        let tab = builder.build_as_child(window).inspect_err(|_| remove_empty_container(window))?;
        // With an older runtime, wry makes a normal tab without saying so.
        if self.private.is_some() && !is_private(&tab.webview()).unwrap_or(false) {
            let message = "Private windows need a newer version of the WebView2 Runtime.";
            return Err(std::io::Error::other(message).into());
        }
        self.attach_input(&tab.controller(), false)?;
        // Suggestions of the address bar cover the page, so the shell has to be in front.
        unsafe {
            let (mut front, mut back) = (HWND::default(), HWND::default());
            shell.controller().ParentWindow(&mut front)?;
            tab.controller().ParentWindow(&mut back)?;
            SetWindowPos(back, Some(front), 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE)?;
        }
        Ok(tab)
    }

    /// Shows a menu at the mouse. `None` stands for a line between entries.
    pub fn show_menu(&self, window: &Window, entries: Vec<Option<MenuEntry>>) {
        match unsafe { choose(HWND(window.hwnd() as _), &entries) } {
            Ok(Some(index)) => {
                if let Some(entry) = entries.into_iter().nth(index).flatten() {
                    let _ = self.proxy.send_event(UserEvent::Command(entry.command));
                }
            }
            Ok(None) => {}
            Err(error) => eprintln!("ferrium: cannot show the menu: {error}"),
        }
    }

    /// Handles shortcuts whichever webview has the keyboard, and records whether it is the shell.
    fn attach_input(
        &self,
        controller: &ICoreWebView2Controller,
        is_shell: bool,
    ) -> windows::core::Result<()> {
        let proxy = self.proxy.clone();
        let shell_focused = self.shell_focused.clone();
        let mut token = 0;
        unsafe {
            controller.add_AcceleratorKeyPressed(
                &AcceleratorKeyPressedEventHandler::create(Box::new(move |_, args| {
                    let Some(args) = args else { return Ok(()) };
                    let mut kind = COREWEBVIEW2_KEY_EVENT_KIND::default();
                    args.KeyEventKind(&mut kind)?;
                    if kind != COREWEBVIEW2_KEY_EVENT_KIND_KEY_DOWN
                        && kind != COREWEBVIEW2_KEY_EVENT_KIND_SYSTEM_KEY_DOWN
                    {
                        return Ok(());
                    }
                    let mut code = 0;
                    args.VirtualKey(&mut code)?;
                    let held = |key: VIRTUAL_KEY| GetKeyState(key.0.into()) < 0;
                    let modifiers = Modifiers {
                        ctrl: held(VK_CONTROL),
                        shift: held(VK_SHIFT),
                        alt: held(VK_MENU),
                    };
                    if let Some(command) =
                        key(VIRTUAL_KEY(code as u16)).and_then(|key| shortcut(key, modifiers))
                    {
                        args.SetHandled(true)?;
                        let _ = proxy.send_event(UserEvent::Command(command));
                    }
                    Ok(())
                })),
                &mut token,
            )?;
            controller.add_GotFocus(
                &FocusChangedEventHandler::create(Box::new(move |_, _| {
                    shell_focused.set(is_shell);
                    Ok(())
                })),
                &mut token,
            )
        }
    }
}

/// Keeps Alt alone from opening the menu bar, which the window does not have. Windows would wait for the next key,
/// and WebView2 with it, so that all pages stop. Alt and Space still opens the menu of the window.
unsafe extern "system" fn ignore_alt(
    window: HWND,
    message: u32,
    wide: WPARAM,
    long: LPARAM,
    _id: usize,
    _data: usize,
) -> LRESULT {
    // Windows uses the last four bits itself.
    if message == WM_SYSCOMMAND && wide.0 as u32 & 0xFFF0 == SC_KEYMENU && long.0 == 0 {
        return LRESULT(0);
    }
    unsafe { DefSubclassProc(window, message, wide, long) }
}

/// Shows a menu and waits. Returns the index of what the user has chosen.
unsafe fn choose(window: HWND, entries: &[Option<MenuEntry>]) -> windows::core::Result<Option<usize>> {
    unsafe {
        let menu = CreatePopupMenu()?;
        let choose = || {
            // Zero means that the user has chosen nothing.
            for (id, entry) in (1..).zip(entries) {
                match entry {
                    Some(MenuEntry { text, enabled, .. }) => {
                        let state = if *enabled { MF_STRING } else { MF_STRING | MF_GRAYED };
                        AppendMenuW(menu, state, id, &HSTRING::from(*text))?;
                    }
                    None => AppendMenuW(menu, MF_SEPARATOR, 0, None)?,
                }
            }
            let mut mouse = POINT::default();
            GetCursorPos(&mut mouse)?;
            let flags = TPM_RETURNCMD | TPM_RIGHTBUTTON;
            let chosen = TrackPopupMenu(menu, flags, mouse.x, mouse.y, None, window, None);
            Ok(usize::try_from(chosen.0).ok().and_then(|id| id.checked_sub(1)))
        };
        let chosen = choose();
        DestroyMenu(menu)?;
        chosen
    }
}

/// Whether WebView2 forgets what this tab does.
fn is_private(webview: &ICoreWebView2) -> windows::core::Result<bool> {
    let mut private = BOOL::default();
    unsafe { webview.cast::<ICoreWebView2_13>()?.Profile()?.IsInPrivateModeEnabled(&mut private) }?;
    Ok(private.as_bool())
}

fn on_process_failed(
    webview: &ICoreWebView2,
    failed: impl Fn(COREWEBVIEW2_PROCESS_FAILED_KIND) + 'static,
) -> windows::core::Result<()> {
    let handler = ProcessFailedEventHandler::create(Box::new(move |_, args| {
        let Some(args) = args else { return Ok(()) };
        let mut kind = COREWEBVIEW2_PROCESS_FAILED_KIND::default();
        unsafe { args.ProcessFailedKind(&mut kind) }?;
        failed(kind);
        Ok(())
    }));
    unsafe { webview.add_ProcessFailed(&handler, &mut 0) }
}

fn key(key: VIRTUAL_KEY) -> Option<Key> {
    Some(match key {
        VK_TAB => Key::Tab,
        VK_LEFT => Key::Left,
        VK_RIGHT => Key::Right,
        VK_PRIOR => Key::PageUp,
        VK_NEXT => Key::PageDown,
        VK_OEM_COMMA => Key::Char(','),
        VK_OEM_PLUS | VK_ADD => Key::Char('+'),
        VK_OEM_MINUS | VK_SUBTRACT => Key::Char('-'),
        VK_NUMPAD0 => Key::Char('0'),
        // Letters and digits have the code of their upper-case ASCII character.
        VIRTUAL_KEY(code @ (0x30..=0x39 | 0x41..=0x5A)) => {
            Key::Char(char::from(code as u8).to_ascii_lowercase())
        }
        VIRTUAL_KEY(code @ 0x70..=0x7B) => Key::Function((code - 0x6F) as u8),
        _ => return None,
    })
}

pub fn attach_tab(
    tab: &WebView,
    id: TabId,
    proxy: &EventLoopProxy<UserEvent>,
    blocker: &Rc<Blocker>,
) -> wry::Result<Hooks> {
    let webview = tab.webview();
    let events = proxy.clone();
    let hooks = requests::attach(&webview, blocker, move || {
        let _ = events.send_event(UserEvent::Blocked(id));
    })?;
    let sender = |event: fn(TabId) -> UserEvent| {
        let proxy = proxy.clone();
        move || {
            let _ = proxy.send_event(event(id));
            Ok(())
        }
    };
    let mut token = 0;
    unsafe {
        let settings = webview.Settings()?;
        settings.SetIsStatusBarEnabled(true)?;
        let private = is_private(&webview).unwrap_or(false);
        settings.cast::<ICoreWebView2Settings4>()?.SetIsPasswordAutosaveEnabled(!private)?;

        // A navigation that replaces another one starts before the other one completes.
        let latest = Rc::new(Cell::new(None));
        let started = latest.clone();
        let events = proxy.clone();
        webview.add_NavigationStarting(
            &NavigationStartingEventHandler::create(Box::new(move |_, args| {
                let Some(args) = args else { return Ok(()) };
                let mut navigation = 0;
                args.NavigationId(&mut navigation)?;
                // Redirects start again with the same ID.
                if started.replace(Some(navigation)) != Some(navigation) {
                    let mut url = PWSTR::null();
                    args.Uri(&mut url)?;
                    let _ = events.send_event(UserEvent::Navigating(id, take_pwstr(url)));
                }
                Ok(())
            })),
            &mut token,
        )?;
        let events = proxy.clone();
        webview.add_NavigationCompleted(
            &NavigationCompletedEventHandler::create(Box::new(move |webview, args| {
                let (Some(webview), Some(args)) = (webview, args) else { return Ok(()) };
                let mut navigation = 0;
                args.NavigationId(&mut navigation)?;
                if latest.get() != Some(navigation) {
                    return Ok(());
                }
                let mut success = BOOL::default();
                args.IsSuccess(&mut success)?;
                if !success.as_bool() {
                    let mut url = PWSTR::null();
                    webview.Source(&mut url)?;
                    let _ = events.send_event(UserEvent::Failed(id, take_pwstr(url)));
                }
                let _ = events.send_event(UserEvent::Loading(id, false));
                Ok(())
            })),
            &mut token,
        )?;
        // WebView2 shows an error in place of a crashed page, but may never complete its navigation.
        let crashed = proxy.clone();
        on_process_failed(&webview, move |kind| {
            if kind == COREWEBVIEW2_PROCESS_FAILED_KIND_RENDER_PROCESS_EXITED {
                let _ = crashed.send_event(UserEvent::Loading(id, false));
            }
        })?;
        // Also covers in-page navigation, which never fires a page load.
        let changed = sender(UserEvent::Changed);
        webview.add_SourceChanged(
            &SourceChangedEventHandler::create(Box::new(move |_, _| changed())),
            &mut token,
        )?;
        let changed = sender(UserEvent::Changed);
        webview.add_HistoryChanged(
            &HistoryChangedEventHandler::create(Box::new(move |_, _| changed())),
            &mut token,
        )?;
        let closed = sender(UserEvent::Closed);
        webview.add_WindowCloseRequested(
            &WindowCloseRequestedEventHandler::create(Box::new(move |_, _| closed())),
            &mut token,
        )?;

        let events = proxy.clone();
        tab.controller().add_ZoomFactorChanged(
            &ZoomFactorChangedEventHandler::create(Box::new(move |_, _| {
                let _ = events.send_event(UserEvent::Zoomed(id));
                Ok(())
            })),
            &mut token,
        )?;

        // Older versions of the runtime can only ask in their own window.
        let asks = webview.cast::<ICoreWebView2_26>().is_ok_and(|webview| {
            let events = proxy.clone();
            let handler = SaveFileSecurityCheckStartingEventHandler::create(Box::new(move |_, args| {
                let Some(args) = args else { return Ok(()) };
                let mut path = PWSTR::null();
                args.FilePath(&mut path)?;
                let path = PathBuf::from(take_pwstr(path));
                // WebView2 has a rule for each of these types, which may be to keep the file.
                if is_dangerous(&path) {
                    let _ = events.send_event(UserEvent::AskToKeep(KeepRequest::new(args, path)?));
                    Ok(())
                } else {
                    args.SetSuppressDefaultPolicy(true)
                }
            }));
            webview.add_SaveFileSecurityCheckStarting(&handler, &mut 0).is_ok()
        });
        let (events, running, opening) = (proxy.clone(), hooks.downloads.clone(), hooks.opening.clone());
        webview.cast::<ICoreWebView2_4>()?.add_DownloadStarting(
            &DownloadStartingEventHandler::create(Box::new(move |_, args| {
                let Some(args) = args else { return Ok(()) };
                let download = args.DownloadOperation()?;
                let (mut url, mut path) = (PWSTR::null(), PWSTR::null());
                download.Uri(&mut url)?;
                args.ResultFilePath(&mut path)?;
                let (url, path) = (take_pwstr(url), PathBuf::from(take_pwstr(path)));
                // The window of WebView2 would cover the page, and stays empty in some versions.
                args.SetHandled(asks)?;
                let _ = events.send_event(UserEvent::DownloadStarted(url.clone(), path.clone()));
                running.borrow_mut().push((url.clone(), path.clone()));
                if opening.get() {
                    // The tab has no page and will not get one.
                    let _ = events.send_event(UserEvent::Closed(id));
                }
                let (ended, running) = (events.clone(), running.clone());
                download.add_StateChanged(
                    &StateChangedEventHandler::create(Box::new(move |download, _| {
                        let Some(download) = download else { return Ok(()) };
                        let mut state = COREWEBVIEW2_DOWNLOAD_STATE::default();
                        download.State(&mut state)?;
                        if state != COREWEBVIEW2_DOWNLOAD_STATE_IN_PROGRESS {
                            running.borrow_mut().retain(|(_, file)| *file != path);
                            let success = state == COREWEBVIEW2_DOWNLOAD_STATE_COMPLETED;
                            let (url, path) = (url.clone(), Some(path.clone()));
                            let _ = ended.send_event(UserEvent::Downloaded { url, path, success });
                        }
                        Ok(())
                    })),
                    &mut 0,
                )
            })),
            &mut token,
        )?;

        // Older versions of the runtime cannot mute tabs, so they do not show which ones play sound either.
        if let Ok(webview) = webview.cast::<ICoreWebView2_8>() {
            let events = proxy.clone();
            webview.add_IsDocumentPlayingAudioChanged(
                &IsDocumentPlayingAudioChangedEventHandler::create(Box::new(move |webview, _| {
                    let Some(webview) = webview else { return Ok(()) };
                    let mut playing = BOOL::default();
                    webview.cast::<ICoreWebView2_8>()?.IsDocumentPlayingAudio(&mut playing)?;
                    let _ = events.send_event(UserEvent::Playing(id, playing.as_bool()));
                    Ok(())
                })),
                &mut token,
            )?;
        }

        let events = proxy.clone();
        webview.add_ContainsFullScreenElementChanged(
            &ContainsFullScreenElementChangedEventHandler::create(Box::new(move |webview, _| {
                let Some(webview) = webview else { return Ok(()) };
                let mut fullscreen = BOOL::default();
                webview.ContainsFullScreenElement(&mut fullscreen)?;
                let _ = events.send_event(UserEvent::Fullscreen(id, fullscreen.as_bool()));
                Ok(())
            })),
            &mut token,
        )?;

        // wry's own handler runs first and blocks every popup. Popups the user asked for become
        // tabs; the deferral keeps `window.opener` working, which sign-in popups rely on.
        let events = proxy.clone();
        let blocker = blocker.clone();
        webview.add_NewWindowRequested(
            &NewWindowRequestedEventHandler::create(Box::new(move |webview, args| {
                let (Some(webview), Some(args)) = (webview, args) else { return Ok(()) };
                let mut user_initiated = BOOL::default();
                args.IsUserInitiated(&mut user_initiated)?;
                let (mut page, mut url) = (PWSTR::null(), PWSTR::null());
                webview.Source(&mut page)?;
                let page = take_pwstr(page);
                args.Uri(&mut url)?;
                let url = take_pwstr(url);
                if user_initiated.as_bool() && !blocker.blocks_popup(&page, &url) {
                    let deferral = args.GetDeferral()?;
                    let request = PopupRequest { args, deferral };
                    let _ = events.send_event(UserEvent::NewWindow(request));
                }
                Ok(())
            })),
            &mut token,
        )?;
    }
    Ok(hooks)
}

pub fn set_muted(tab: &WebView, muted: bool) -> wry::Result<()> {
    Ok(unsafe { tab.webview().cast::<ICoreWebView2_8>()?.SetIsMuted(muted) }?)
}

/// How large the page is now, which the user may have changed with the mouse wheel.
pub fn zoom(tab: &WebView) -> wry::Result<f64> {
    let mut zoom = 1.0;
    unsafe { tab.controller().ZoomFactor(&mut zoom) }?;
    Ok(zoom)
}

pub fn stop(tab: &WebView) -> wry::Result<()> {
    Ok(unsafe { tab.webview().Stop() }?)
}

/// Keeps menus and autofill popups next to the page.
pub fn window_moved(webviews: [&WebView; 2]) -> wry::Result<()> {
    for webview in webviews {
        unsafe { webview.controller().NotifyParentWindowPositionChanged() }?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn asks_only_about_files_that_can_run() {
        for name in ["a.exe", "a.EXE", "a.pdf.msi", "a.bat", "a.ps1", "a.js", "a.lnk", "a.iso", "a.jar", "a.msix"] {
            assert!(is_dangerous(Path::new(name)), "{name}");
        }
        for name in ["a", "a.bin", "a.zip", "a.7z", "a.pdf", "a.png", "exe", "a.exe.txt"] {
            assert!(!is_dangerous(Path::new(name)), "{name}");
        }
    }

    #[test]
    fn private_windows_share_no_profile_and_let_it_rest() {
        let folder = env::temp_dir().join(format!("ferrium-private-{}", std::process::id()));
        let open = || PrivateProfile::new(&folder).unwrap();
        let rested = |name: &str| {
            let file = File::options().write(true).open(folder.join(format!("{name}.lock"))).unwrap();
            file.set_modified(SystemTime::now() - 2 * PROFILE_REST).unwrap();
        };
        let (first, second) = (open(), open());
        assert_eq!((&*first.name, &*second.name), ("private-1", "private-2"));
        // Still open, however long ago that was.
        rested("private-1");
        assert_eq!(open().name, "private-3");
        drop(first);
        assert_eq!(open().name, "private-4");
        rested("private-1");
        assert_eq!(open().name, "private-1");
        // What a crash leaves behind.
        fs::write(folder.join("private-1.lock"), "open").unwrap();
        rested("private-1");
        assert_eq!(open().name, "private-5");
        rested("private-1");
        assert_eq!(open().name, "private-1");
        drop(second);
        fs::remove_dir_all(folder).unwrap();
    }
}
