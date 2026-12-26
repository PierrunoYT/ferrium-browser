// Copyright (C) 2026 PierrunoYT
// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission under GPLv3 section 7: see LICENSE-EXCEPTION.md.

//! WKWebView, and the parts of it that wry does not expose.

use std::{
    cell::{Cell, OnceCell, RefCell},
    env,
    error::Error,
    ffi::c_void,
    path::{Path, PathBuf},
    ptr::{self, NonNull},
    rc::Rc,
};

use block2::{Block, RcBlock};
use muda::{
    ContextMenu, Menu, MenuEvent, MenuId, MenuItem, PredefinedMenuItem, Submenu,
    accelerator::{Accelerator, Code, Key, KeyAccelerator, Modifiers},
};
use objc2::{
    DefinedClass, MainThreadMarker, MainThreadOnly, define_class, msg_send, sel,
    rc::Retained,
    runtime::{AnyObject, Bool, NSObject, NSObjectProtocol, ProtocolObject, Sel},
};
use objc2_app_kit::{
    NSAlert, NSAlertFirstButtonReturn, NSAlertStyle, NSApplication, NSEventType, NSTextField,
    NSWindow, NSWindowOrderingMode, NSWorkspace,
};
use objc2_foundation::{
    NSBundle, NSDictionary, NSError, NSKeyValueObservingOptions, NSObjectNSKeyValueObserverRegistration,
    NSPoint, NSRect, NSSize, NSString, NSURL, NSURLErrorCancelled, NSURLErrorDomain,
    NSURLErrorFailingURLErrorKey, NSURLRequest, ns_string,
};
use objc2_web_kit::{
    WKBackForwardListItem, WKContentRuleList, WKContentRuleListStore, WKContentWorld, WKFindConfiguration,
    WKFindResult, WKFrameInfo, WKNavigation, WKNavigationAction, WKNavigationActionPolicy,
    WKNavigationDelegate, WKNavigationType, WKUIDelegate,
    WKUserContentController, WKUserScript, WKUserScriptInjectionTime, WKWebView, WKWebViewConfiguration,
    WKWebsiteDataStore,
};
use tao::{
    event_loop::{EventLoop, EventLoopProxy},
    platform::macos::WindowExtMacOS,
    window::{Window, WindowBuilder},
};
use wry::{
    NewWindowOpener, NewWindowResponse, PermissionResponse, WebView, WebViewBuilder,
    WebViewBuilderExtDarwin, WebViewBuilderExtMacos, WebViewExtMacOS,
};

use super::{
    bounds::{page_bounds, shell_bounds},
    error_page,
    rules::{
        Installation, NamedRules, PreparedList, TabScripts, Verdict, direction, judge_page, new_scripts,
        open_from_page,
    },
};
use crate::{
    Command, FindQuery, MenuEntry, Panel, SHELL_HEIGHT, TabId, UserEvent, blocker::Blocker, engine,
};

pub const START_HINT: &str = "It needs macOS 12 or later.";
/// Without the Safari part, many sites call the browser unsupported.
const USER_AGENT: &str = "Mozilla/5.0 (Macintosh; Intel Mac OS X 10_15_7) AppleWebKit/605.1.15 \
                          (KHTML, like Gecko) Version/26.0 Safari/605.1.15";
const OBSERVED: [&str; 4] = ["URL", "loading", "canGoBack", "canGoForward"];
/// WebKit has no public way to tell this. If a new version drops it, tabs do not show that they play sound.
const PLAYING: &str = "_isPlayingAudio";

pub type Opener = NewWindowOpener;

pub fn show_error(message: &str) {
    if let Some(mtm) = MainThreadMarker::new() {
        let alert = NSAlert::new(mtm);
        alert.setAlertStyle(NSAlertStyle::Critical);
        alert.setMessageText(ns_string!("Ferrium"));
        alert.setInformativeText(&NSString::from_str(message));
        alert.runModal();
    }
}

/// WebKit chooses the folder itself.
pub fn data_dir() -> Option<PathBuf> {
    None
}

/// Like WebKit, keeps the installed app apart from `cargo run`, which has no bundle.
pub fn profile_dir() -> Option<PathBuf> {
    let bundle = NSBundle::mainBundle().bundleIdentifier();
    let name = bundle.map_or_else(|| "ferrium".to_owned(), |identifier| identifier.to_string());
    Some(env::home_dir()?.join("Library/Application Support").join(name))
}

/// wry picks the Downloads folder.
pub fn choose_download_path(_path: &mut PathBuf) {}

pub fn show_in_folder(file: &Path) -> Result<(), Box<dyn Error>> {
    let shown = std::process::Command::new("/usr/bin/open").arg("-R").arg(file).status()?.success();
    if shown { Ok(()) } else { Err("the Finder did not show it".into()) }
}

/// macOS asks the user whether to change it, for `https` along with `http`.
pub fn become_default_browser() -> Result<&'static str, Box<dyn Error>> {
    let app = NSBundle::mainBundle().bundleURL();
    let scheme = ns_string!("http");
    NSWorkspace::sharedWorkspace()
        .setDefaultApplicationAtURL_toOpenURLsWithScheme_completionHandler(&app, scheme, None);
    Ok("Choose Ferrium when macOS asks")
}

pub fn downloads_dir() -> Option<PathBuf> {
    Some(env::home_dir()?.join("Downloads"))
}

/// Windows have no icon on macOS.
pub fn with_icon(
    builder: WindowBuilder,
    _event_loop: &EventLoop<UserEvent>,
) -> Result<WindowBuilder, Box<dyn Error>> {
    Ok(builder)
}

pub struct Host {
    /// Removed from the menu bar when dropped.
    _menu: Menu,
    commands: Vec<(MenuId, Command)>,
    /// Those of the last menu that was shown at the mouse.
    popup_commands: RefCell<Vec<(MenuId, Command)>>,
    proxy: EventLoopProxy<UserEvent>,
    shell_focused: Rc<Cell<bool>>,
    focus: OnceCell<Retained<FocusObserver>>,
    /// Where the websites in a private window keep their data, in memory. wry would give each tab its own, so
    /// that they would not share logins.
    private_data: Option<Retained<WKWebsiteDataStore>>,
}

impl Host {
    pub fn new(
        _window: &Window,
        proxy: &EventLoopProxy<UserEvent>,
        shell_focused: &Rc<Cell<bool>>,
        private: bool,
    ) -> Result<Self, Box<dyn Error>> {
        // Without this, macOS adds its own tab bar for windows to the View menu.
        let mtm = MainThreadMarker::new().ok_or(wry::Error::NotMainThread)?;
        NSWindow::setAllowsAutomaticWindowTabbing(false, mtm);

        let mut commands = Vec::new();
        let menu = menu(&mut commands)?;
        menu.init_for_nsapp();
        hide_second_zoom_in(mtm);
        Ok(Self {
            _menu: menu,
            commands,
            popup_commands: RefCell::default(),
            proxy: proxy.clone(),
            shell_focused: shell_focused.clone(),
            focus: OnceCell::new(),
            private_data: private.then(|| unsafe { WKWebsiteDataStore::nonPersistentDataStore(mtm) }),
        })
    }

    pub fn build_shell(&self, window: &Window, builder: WebViewBuilder) -> wry::Result<WebView> {
        let proxy = self.proxy.clone();
        let shell = builder
            .with_on_web_content_process_terminate_handler(move || {
                let _ = proxy.send_event(UserEvent::ShellCrashed);
            })
            .with_bounds(shell_bounds(window))
            .build_as_child(window)?;
        let mtm = MainThreadMarker::new().ok_or(wry::Error::NotMainThread)?;
        let webview: Retained<WKWebView> = Retained::into_super(shell.webview());
        self.focus.get_or_init(|| FocusObserver::new(mtm, webview, self.shell_focused.clone()));
        Ok(shell)
    }

    pub fn build_tab(
        &self,
        window: &Window,
        shell: &WebView,
        mut builder: WebViewBuilder,
        opener: Option<Opener>,
    ) -> wry::Result<WebView> {
        if let Some(opener) = opener {
            // Otherwise the popup shares the one of the page that opens it, whose rules and scripts would go
            // when the popup gets its own.
            let mtm = MainThreadMarker::new().ok_or(wry::Error::NotMainThread)?;
            unsafe {
                let own = WKUserContentController::new(mtm);
                opener.target_configuration.setUserContentController(&own);
            }
            // It also has the data store of that page, so popups of private pages are private.
            builder = builder.with_webview_configuration(opener.target_configuration);
        } else if let Some(private_data) = &self.private_data {
            let configuration = unsafe { WKWebViewConfiguration::new(private_data.mtm()) };
            unsafe { configuration.setWebsiteDataStore(private_data) };
            builder = builder.with_webview_configuration(configuration);
        }
        let tab = builder
            .with_user_agent(USER_AGENT)
            // By default, wry gives every site the camera and microphone without asking.
            .with_permission_handler(|_| PermissionResponse::Default)
            .with_bounds(page_bounds(window, Some(SHELL_HEIGHT)))
            .build_as_child(window)?;
        // Suggestions of the address bar cover the page, so the shell has to be in front.
        let (front, back) = (shell.webview(), tab.webview());
        if let Some(parent) = unsafe { back.superview() } {
            parent.addSubview_positioned_relativeTo(&back, NSWindowOrderingMode::Below, Some(&front));
        }
        Ok(tab)
    }

    /// Shows a menu at the mouse. `None` stands for a line between entries.
    pub fn show_menu(&self, window: &Window, entries: Vec<Option<MenuEntry>>) {
        let menu = Menu::new();
        let mut commands = Vec::new();
        for entry in entries {
            let added = match entry {
                Some(MenuEntry { text, enabled, command }) => {
                    let item = MenuItem::new(text, enabled, None);
                    commands.push((item.id().clone(), command));
                    menu.append(&item)
                }
                None => menu.append(&PredefinedMenuItem::separator()),
            };
            if let Err(error) = added {
                eprintln!("ferrium: cannot show the menu: {error}");
                return;
            }
        }
        self.popup_commands.replace(commands);
        // Waits until the user has chosen something, which `menu_commands` then returns.
        unsafe { menu.show_context_menu_for_nsview(window.ns_view(), None) };
    }

    /// The commands chosen in a menu, or with the shortcuts of the menu bar, since the last call.
    pub fn menu_commands(&self) -> Vec<Command> {
        let popup_commands = self.popup_commands.borrow();
        MenuEvent::receiver()
            .try_iter()
            .filter_map(|event| {
                let mut commands = self.commands.iter().chain(&*popup_commands);
                commands.find(|(id, _)| *id == event.id).map(|(_, command)| command.clone())
            })
            .collect()
    }
}

/// Leaves only the shortcut of the second "Zoom In".
fn hide_second_zoom_in(mtm: MainThreadMarker) {
    let Some(menu) = NSApplication::sharedApplication(mtm).mainMenu() else { return };
    for item in menu.itemArray().iter().filter_map(|item| item.submenu()).flat_map(|menu| menu.itemArray()) {
        if item.keyEquivalent().isEqualToString(ns_string!("=")) {
            item.setHidden(true);
            item.setAllowsKeyEquivalentWhenHidden(true);
        }
    }
}

/// Also needed for copy and paste, which macOS only offers through an Edit menu.
fn menu(commands: &mut Vec<(MenuId, Command)>) -> muda::Result<Menu> {
    let mut item = |text: &str, modifiers: Modifiers, code: Code, command: Command| {
        let item = MenuItem::new(text, true, Some(Accelerator::new(modifiers, code)));
        commands.push((item.id().clone(), command));
        item
    };
    let separator = PredefinedMenuItem::separator;
    let cmd = Modifiers::META;

    let app = Submenu::with_items(
        "Ferrium",
        true,
        &[
            &PredefinedMenuItem::about(None, None),
            &separator(),
            &item("Settings…", cmd, Code::Comma, Command::TogglePanel(Panel::Settings)),
            &separator(),
            &PredefinedMenuItem::hide(None),
            &PredefinedMenuItem::hide_others(None),
            &PredefinedMenuItem::show_all(None),
            &separator(),
            &PredefinedMenuItem::quit(None),
        ],
    )?;
    let file = Submenu::with_items(
        "File",
        true,
        &[
            &item("New Tab", cmd, Code::KeyT, Command::NewTab),
            &item("New Private Window", cmd | Modifiers::SHIFT, Code::KeyN, Command::NewPrivateWindow),
            &item("Open Location…", cmd, Code::KeyL, Command::FocusAddress),
            &item(
                "Reopen Closed Tab",
                cmd | Modifiers::SHIFT,
                Code::KeyT,
                Command::ReopenTab,
            ),
            &item("Duplicate Tab", cmd | Modifiers::SHIFT, Code::KeyK, Command::DuplicateTab(None)),
            &separator(),
            &item("Close Tab", cmd, Code::KeyW, Command::CloseActiveTab),
            &separator(),
            &item("Print…", cmd, Code::KeyP, Command::Print),
        ],
    )?;
    let edit = Submenu::with_items(
        "Edit",
        true,
        &[
            &PredefinedMenuItem::undo(None),
            &PredefinedMenuItem::redo(None),
            &separator(),
            &PredefinedMenuItem::cut(None),
            &PredefinedMenuItem::copy(None),
            &PredefinedMenuItem::paste(None),
            &PredefinedMenuItem::select_all(None),
            &separator(),
            &item("Find…", cmd, Code::KeyF, Command::ShowFind),
            &item("Find Next", cmd, Code::KeyG, Command::FindAgain { backwards: false }),
            &item(
                "Find Previous",
                cmd | Modifiers::SHIFT,
                Code::KeyG,
                Command::FindAgain { backwards: true },
            ),
        ],
    )?;
    // The plus key is somewhere else on every keyboard.
    let zoom_in = item("Zoom In", cmd, Code::Equal, Command::ZoomIn);
    zoom_in.set_key_accelerator(Some(KeyAccelerator::new(cmd, Key::Character("+".into()))))?;
    // On keyboards with both on one key, users do not press Shift. `hide_second_zoom_in` hides this.
    let second_zoom_in = item("Zoom In", cmd, Code::Equal, Command::ZoomIn);
    second_zoom_in.set_key_accelerator(Some(KeyAccelerator::new(cmd, Key::Character("=".into()))))?;
    let view = Submenu::with_items(
        "View",
        true,
        &[
            &item("Reload Page", cmd, Code::KeyR, Command::Reload),
            &item(
                "Reload Without Cache",
                cmd | Modifiers::SHIFT,
                Code::KeyR,
                Command::ReloadWithoutCache,
            ),
            &separator(),
            &item("Actual Size", cmd, Code::Digit0, Command::ZoomReset),
            &zoom_in,
            &second_zoom_in,
            &item("Zoom Out", cmd, Code::Minus, Command::ZoomOut),
            &separator(),
            &PredefinedMenuItem::fullscreen(None),
        ],
    )?;
    let history = Submenu::with_items(
        "History",
        true,
        &[
            &item("Back", cmd, Code::BracketLeft, Command::Back),
            &item("Forward", cmd, Code::BracketRight, Command::Forward),
            &separator(),
            &item("Show History", cmd, Code::KeyY, Command::TogglePanel(Panel::History)),
            &item(
                "Show Downloads",
                cmd | Modifiers::ALT,
                Code::KeyL,
                Command::TogglePanel(Panel::Downloads),
            ),
        ],
    )?;
    let bookmarks = Submenu::with_items(
        "Bookmarks",
        true,
        &[
            &item("Bookmark This Page", cmd, Code::KeyD, Command::ToggleBookmark),
            &item(
                "Show Bookmarks",
                cmd | Modifiers::ALT,
                Code::KeyB,
                Command::TogglePanel(Panel::Bookmarks),
            ),
            &item(
                "Show or Hide Bookmarks Bar",
                cmd | Modifiers::SHIFT,
                Code::KeyB,
                Command::ToggleBookmarksBar,
            ),
        ],
    )?;
    let window = Submenu::with_items(
        "Window",
        true,
        &[
            &PredefinedMenuItem::minimize(None),
            &separator(),
            &item("Next Tab", Modifiers::CONTROL, Code::Tab, Command::NextTab),
            &item(
                "Previous Tab",
                Modifiers::CONTROL | Modifiers::SHIFT,
                Code::Tab,
                Command::PreviousTab,
            ),
            &item("Mute or Unmute Tab", Modifiers::CONTROL, Code::KeyM, Command::ToggleMute(None)),
            &item(
                "Move Tab Right",
                Modifiers::CONTROL | Modifiers::SHIFT,
                Code::PageDown,
                Command::MoveActiveTab { backwards: false },
            ),
            &item(
                "Move Tab Left",
                Modifiers::CONTROL | Modifiers::SHIFT,
                Code::PageUp,
                Command::MoveActiveTab { backwards: true },
            ),
            &separator(),
        ],
    )?;
    let digits = [
        Code::Digit1,
        Code::Digit2,
        Code::Digit3,
        Code::Digit4,
        Code::Digit5,
        Code::Digit6,
        Code::Digit7,
        Code::Digit8,
    ];
    for (index, code) in digits.into_iter().enumerate() {
        let text = format!("Go to Tab {}", index + 1);
        window.append(&item(&text, cmd, code, Command::SelectTabAt(index)))?;
    }
    window.append(&item("Go to Last Tab", cmd, Code::Digit9, Command::SelectLastTab))?;

    Menu::with_items(&[&app, &file, &edit, &view, &history, &bookmarks, &window])
}

/// The address of the page that opens a popup.
pub fn opening_page(opener: &Opener) -> Option<String> {
    address(&opener.webview)
}

pub fn popup_response(tab: &WebView) -> NewWindowResponse {
    NewWindowResponse::Create { webview: Retained::into_super(tab.webview()) }
}

/// Objects that WebKit only refers to weakly. They must live as long as the tab.
pub struct Hooks {
    id: TabId,
    scripts: TabScripts,
    counter: Rc<Counter>,
    _observer: Retained<Observer>,
    _navigation: Retained<NavigationDelegate>,
    _ui: Retained<UiDelegate>,
}

pub fn attach_tab(
    tab: &WebView,
    id: TabId,
    proxy: &EventLoopProxy<UserEvent>,
    blocker: &Rc<Blocker>,
) -> wry::Result<Hooks> {
    let mtm = MainThreadMarker::new().ok_or(wry::Error::NotMainThread)?;
    let webview: Retained<WKWebView> = Retained::into_super(tab.webview());
    unsafe {
        // Blocks popups the user did not click for.
        webview.configuration().preferences().setJavaScriptCanOpenWindowsAutomatically(false);

        let navigation = webview.navigationDelegate().expect("wry sets a navigation delegate");
        let scripts = TabScripts::default();
        let counter = Rc::<Counter>::default();
        let navigation = NavigationDelegate::new(
            mtm,
            NavigationDelegateIvars {
                inner: navigation,
                id,
                proxy: proxy.clone(),
                blocker: blocker.clone(),
                scripts: scripts.clone(),
                counter: counter.clone(),
                notice: RefCell::default(),
                on_screen: RefCell::default(),
            },
        );
        webview.setNavigationDelegate(Some(ProtocolObject::from_ref(&*navigation)));
        let ui = webview.UIDelegate().expect("wry sets a UI delegate");
        let ui = UiDelegate::new(mtm, ui, id, proxy.clone());
        webview.setUIDelegate(Some(ProtocolObject::from_ref(&*ui)));
        let observer = Observer::new(mtm, webview, id, proxy.clone());
        Ok(Hooks { id, scripts, counter, _observer: observer, _navigation: navigation, _ui: ui })
    }
}

/// How many requests of the page were blocked.
#[derive(Default)]
struct Counter {
    count: Cell<u32>,
    /// Whether the toolbar shows an older number and knows about it.
    reported: Cell<bool>,
    /// The last blocked address, and the name of the rules that blocked it.
    last: RefCell<(String, String)>,
}

/// The number of blocked requests, for the toolbar to show.
pub fn blocked_requests(hooks: &Hooks) -> Option<u32> {
    hooks.counter.reported.set(false);
    Some(hooks.counter.count.get())
}

pub fn is_loading(tab: &WebView) -> bool {
    unsafe { tab.webview().isLoading() }
}

pub fn reload_without_cache(tab: &WebView, _hooks: &Hooks, _page: &str) -> wry::Result<()> {
    unsafe { tab.webview().reloadFromOrigin() };
    Ok(())
}

pub fn set_muted(tab: &WebView, muted: bool) -> wry::Result<()> {
    let webview = tab.webview();
    // WebKit has no public methods for this either.
    if !webview.respondsToSelector(sel!(_setPageMuted:))
        || !webview.respondsToSelector(sel!(_mediaMutedState))
    {
        return Err(std::io::Error::from(std::io::ErrorKind::Unsupported).into());
    }
    // The first bit stands for sound. The others are for the camera, microphone and screen, which must stay as
    // they are: WebKit replaces all of them.
    const SOUND: usize = 1;
    let state: usize = unsafe { msg_send![&*webview, _mediaMutedState] };
    let state = if muted { state | SOUND } else { state & !SOUND };
    let _: () = unsafe { msg_send![&*webview, _setPageMuted: state] };
    Ok(())
}

pub fn stop(tab: &WebView) -> wry::Result<()> {
    unsafe { tab.webview().stopLoading() };
    Ok(())
}

/// Compiled rules.
pub type RuleSet = Retained<WKContentRuleList>;

/// Sends `UserEvent::FilterChanged` when it is done.
pub fn install_list(blocker: &Rc<Blocker>, list: PreparedList, proxy: &EventLoopProxy<UserEvent>) {
    let Some(mtm) = MainThreadMarker::new() else { return };
    let Some(store) = (unsafe { WKContentRuleListStore::defaultStore(mtm) }) else { return };
    let (installation, rules) = Installation::new(blocker, list, proxy);
    for NamedRules { name, json } in rules {
        let ns_name = NSString::from_str(&name);
        let installation = installation.clone();
        let installed = RcBlock::new(move |rules: *mut WKContentRuleList, error: *mut NSError| {
            let rules = unsafe { Retained::retain(rules) }.ok_or_else(|| {
                let error = unsafe { error.as_ref() };
                error.map(|error| error.localizedDescription().to_string()).unwrap_or_default()
            });
            installation.borrow_mut().add(&name, rules);
        });
        let name = ns_name;
        unsafe {
            if let Some(json) = json {
                store.compileContentRuleListForIdentifier_encodedContentRuleList_completionHandler(
                    Some(&name),
                    Some(&NSString::from_str(&json)),
                    Some(&installed),
                );
            } else {
                store.lookUpContentRuleListForIdentifier_completionHandler(Some(&name), Some(&installed));
            }
        }
    }
}

/// Deletes compiled rules. Tabs that still use them keep them.
pub fn remove_rules(names: &[String]) {
    let Some(mtm) = MainThreadMarker::new() else { return };
    let Some(store) = (unsafe { WKContentRuleListStore::defaultStore(mtm) }) else { return };
    let removed = RcBlock::new(|_: *mut NSError| {});
    for name in names {
        let name = NSString::from_str(name);
        unsafe { store.removeContentRuleListForIdentifier_completionHandler(Some(&name), Some(&removed)) };
    }
}

/// Blocks ads from now on, if that is wanted on this page.
pub fn apply_filter(tab: &WebView, hooks: &Hooks, blocker: &Blocker, page: &str) {
    set_filter(&tab.webview(), hooks.id, &hooks.scripts, blocker, page);
}

/// The next page may have failed or become a download, so that this one stays.
pub fn restore_filter(tab: &WebView, hooks: &Hooks, blocker: &Blocker, page: &str) {
    if !hooks.scripts.borrow().is_for(hooks.id, page) {
        apply_filter(tab, hooks, blocker, page);
    }
}

fn address(webview: &WKWebView) -> Option<String> {
    Some(unsafe { webview.URL() }?.absoluteString()?.to_string())
}

fn set_filter_for_next_page(webview: &WKWebView, ivars: &NavigationDelegateIvars) {
    let NavigationDelegateIvars { id, scripts, blocker, .. } = ivars;
    if let Some(url) = address(webview) {
        set_filter(webview, *id, scripts, blocker, &url);
    }
}

fn set_filter(webview: &WKWebView, id: TabId, scripts: &TabScripts, blocker: &Blocker, page: &str) {
    unsafe {
        let content = webview.configuration().userContentController();
        content.removeAllContentRuleLists();
        if let Some(filter) = &*blocker.filter.borrow()
            && blocker.is_active_on(page)
        {
            filter.rules_for(page).for_each(|rules| content.addContentRuleList(rules));
        }
        // The scripts that wry adds only serve its IPC, which pages must not have.
        content.removeAllUserScripts();
    }
    scripts.borrow_mut().start(id, page);
    add_scripts(webview, scripts, blocker, page, page);
}

fn add_scripts(webview: &WKWebView, scripts: &TabScripts, blocker: &Blocker, page: &str, url: &str) {
    for script in new_scripts(blocker, scripts, page, url) {
        unsafe {
            let script = WKUserScript::initWithSource_injectionTime_forMainFrameOnly(
                WKUserScript::alloc(webview.mtm()),
                &NSString::from_str(&script.source),
                WKUserScriptInjectionTime::AtDocumentStart,
                false,
            );
            webview.configuration().userContentController().addUserScript(&script);
        }
    }
}

/// The answer arrives as `UserEvent::Found`. WebKit selects the match.
pub fn find(tab: &WebView, id: TabId, proxy: &EventLoopProxy<UserEvent>, query: &FindQuery) {
    let Some(mtm) = MainThreadMarker::new().filter(|_| !query.text.is_empty()) else { return };
    let webview = tab.webview();
    let (proxy, text) = (proxy.clone(), query.text.clone());
    let found = RcBlock::new(move |result: NonNull<WKFindResult>| {
        let found = unsafe { result.as_ref().matchFound() };
        let _ = proxy.send_event(UserEvent::Found(id, (!found).then_some(0), Some(text.clone())));
    });
    unsafe {
        if !query.again {
            // WebKit searches after the selection, which would skip the match while the user types on.
            let script = ns_string!("getSelection().rangeCount && getSelection().collapseToStart()");
            webview.evaluateJavaScript_completionHandler(script, None);
        }
        let configuration = WKFindConfiguration::new(mtm);
        configuration.setBackwards(query.backwards);
        webview.findString_withConfiguration_completionHandler(
            &NSString::from_str(&query.text),
            Some(&configuration),
            &found,
        );
    }
}

/// The match stays selected, as in Safari.
pub fn stop_find(_tab: &WebView) {}

/// What the observer of a tab watches.
fn observed(webview: &WKWebView) -> impl Iterator<Item = &'static str> + use<> {
    let playing = webview.respondsToSelector(sel!(_isPlayingAudio)).then_some(PLAYING);
    OBSERVED.into_iter().chain(playing)
}

struct ObserverIvars {
    webview: Retained<WKWebView>,
    id: TabId,
    proxy: EventLoopProxy<UserEvent>,
}

define_class!(
    /// Reports changes of the address, history and loading state.
    #[unsafe(super(NSObject))]
    #[thread_kind = MainThreadOnly]
    #[ivars = ObserverIvars]
    struct Observer;

    unsafe impl NSObjectProtocol for Observer {}

    impl Observer {
        #[unsafe(method(observeValueForKeyPath:ofObject:change:context:))]
        fn observe(
            &self,
            key: Option<&NSString>,
            _object: Option<&AnyObject>,
            _change: Option<&NSDictionary<NSString, AnyObject>>,
            _context: *mut c_void,
        ) {
            let ObserverIvars { webview, id, proxy } = self.ivars();
            let is = |name| key.is_some_and(|key| key.isEqualToString(name));
            let event = if is(ns_string!("loading")) {
                UserEvent::Loading(*id, unsafe { webview.isLoading() })
            } else if is(ns_string!("URL")) {
                UserEvent::AddressReported(*id)
            } else if is(&NSString::from_str(PLAYING)) {
                UserEvent::Playing(*id, unsafe { msg_send![&**webview, _isPlayingAudio] })
            } else {
                UserEvent::Changed(*id)
            };
            let _ = proxy.send_event(event);
        }
    }
);

impl Observer {
    fn new(
        mtm: MainThreadMarker,
        webview: Retained<WKWebView>,
        id: TabId,
        proxy: EventLoopProxy<UserEvent>,
    ) -> Retained<Self> {
        let observer = Self::alloc(mtm).set_ivars(ObserverIvars { webview, id, proxy });
        let observer: Retained<Self> = unsafe { msg_send![super(observer), init] };
        for key in observed(&observer.ivars().webview) {
            unsafe {
                observer.ivars().webview.addObserver_forKeyPath_options_context(
                    &observer,
                    &NSString::from_str(key),
                    NSKeyValueObservingOptions::New,
                    ptr::null_mut(),
                );
            }
        }
        observer
    }
}

impl Drop for Observer {
    fn drop(&mut self) {
        for key in observed(&self.ivars().webview) {
            unsafe {
                self.ivars().webview.removeObserver_forKeyPath(self, &NSString::from_str(key));
            }
        }
    }
}

struct FocusObserverIvars {
    window: Retained<NSWindow>,
    shell: Retained<WKWebView>,
    shell_focused: Rc<Cell<bool>>,
}

define_class!(
    /// Records whether the toolbar has the keyboard, and keeps pages from taking it: WebKit gives
    /// it to a new tab whose page focuses a field, even if the user is typing an address.
    #[unsafe(super(NSObject))]
    #[thread_kind = MainThreadOnly]
    #[ivars = FocusObserverIvars]
    struct FocusObserver;

    unsafe impl NSObjectProtocol for FocusObserver {}

    impl FocusObserver {
        #[unsafe(method(observeValueForKeyPath:ofObject:change:context:))]
        fn observe(
            &self,
            _key: Option<&NSString>,
            _object: Option<&AnyObject>,
            _change: Option<&NSDictionary<NSString, AnyObject>>,
            _context: *mut c_void,
        ) {
            let FocusObserverIvars { window, shell, shell_focused } = self.ivars();
            let focused = window.firstResponder().and_then(|view| view.downcast::<WKWebView>().ok());
            let Some(focused) = focused else { return };
            // Otherwise keys that the page ignores go to tao's view, which has macOS interpret them
            // again. That types a control character for Home and End.
            unsafe { focused.setNextResponder(Some(window)) };
            if focused == *shell {
                shell_focused.set(true);
            } else if shell_focused.get() && !user_moves_focus(self.mtm()) {
                window.makeFirstResponder(Some(shell));
            } else {
                shell_focused.set(false);
            }
        }
    }
);

impl FocusObserver {
    fn new(
        mtm: MainThreadMarker,
        shell: Retained<WKWebView>,
        shell_focused: Rc<Cell<bool>>,
    ) -> Retained<Self> {
        let window = shell.window().expect("the toolbar is in the window");
        let observer = Self::alloc(mtm).set_ivars(FocusObserverIvars { window, shell, shell_focused });
        let observer: Retained<Self> = unsafe { msg_send![super(observer), init] };
        unsafe {
            observer.ivars().window.addObserver_forKeyPath_options_context(
                &observer,
                ns_string!("firstResponder"),
                NSKeyValueObservingOptions::New,
                ptr::null_mut(),
            );
        }
        observer
    }
}

impl Drop for FocusObserver {
    fn drop(&mut self) {
        unsafe {
            self.ivars().window.removeObserver_forKeyPath(self, ns_string!("firstResponder"));
        }
    }
}

/// Whether the event being handled is a click. VoiceOver moves the focus without one.
fn user_moves_focus(mtm: MainThreadMarker) -> bool {
    let event = NSApplication::sharedApplication(mtm).currentEvent();
    let clicked = event.is_some_and(|event| {
        matches!(
            event.r#type(),
            NSEventType::LeftMouseDown | NSEventType::RightMouseDown | NSEventType::OtherMouseDown
        )
    });
    clicked || NSWorkspace::sharedWorkspace().isVoiceOverEnabled()
}

struct NavigationDelegateIvars {
    inner: Retained<ProtocolObject<dyn WKNavigationDelegate>>,
    id: TabId,
    proxy: EventLoopProxy<UserEvent>,
    blocker: Rc<Blocker>,
    scripts: TabScripts,
    counter: Rc<Counter>,
    /// The address of a blocked page whose notice is about to load, so that this is not blocked, too.
    notice: RefCell<Option<String>>,
    /// The entry of the page on screen in the history.
    on_screen: RefCell<Option<Retained<WKBackForwardListItem>>>,
}

define_class!(
    /// Reports which page is on screen, blocks its ads, and shows an error when one fails, which WebKit
    /// leaves blank. The rest goes to wry's delegate.
    #[unsafe(super(NSObject))]
    #[thread_kind = MainThreadOnly]
    #[ivars = NavigationDelegateIvars]
    struct NavigationDelegate;

    unsafe impl NSObjectProtocol for NavigationDelegate {}

    impl NavigationDelegate {
        #[unsafe(method(respondsToSelector:))]
        fn responds_to_selector(&self, selector: Sel) -> bool {
            let own: bool = unsafe { msg_send![super(self), respondsToSelector: selector] };
            own || self.ivars().inner.respondsToSelector(selector)
        }

        #[unsafe(method(forwardingTargetForSelector:))]
        fn forwarding_target(&self, _selector: Sel) -> *const AnyObject {
            Retained::as_ptr(&self.ivars().inner).cast()
        }
    }

    impl NavigationDelegate {
        // WebKit has no public method for this. If a new version drops it, the toolbar shows no number.
        #[unsafe(method(_webView:contentRuleListWithIdentifier:performedAction:forURL:))]
        fn rules_applied(&self, _webview: &WKWebView, rules: &NSString, action: &NSObject, url: &NSURL) {
            if !action.respondsToSelector(sel!(blockedLoad)) || !unsafe { msg_send![action, blockedLoad] } {
                return;
            }
            let NavigationDelegateIvars { id, proxy, counter, .. } = self.ivars();
            let url = url.absoluteString().map(|url| url.to_string()).unwrap_or_default();
            let blocked = (url, rules.to_string());
            // Several sets of rules can block the same request.
            let last = counter.last.replace(blocked.clone());
            if last.0 == blocked.0 && last.1 != blocked.1 {
                return;
            }
            counter.count.set(counter.count.get() + 1);
            if !counter.reported.replace(true) {
                let _ = proxy.send_event(UserEvent::Blocked(*id));
            }
        }
    }

    unsafe impl WKNavigationDelegate for NavigationDelegate {
        #[unsafe(method(webView:decidePolicyForNavigationAction:decisionHandler:))]
        fn decide(
            &self,
            webview: &WKWebView,
            action: &WKNavigationAction,
            decide: &Block<dyn Fn(WKNavigationActionPolicy)>,
        ) {
            let NavigationDelegateIvars { inner, id, blocker, scripts, .. } = self.ivars();
            // The page itself starts over with its own scripts, and a new window has none of these.
            let is_page = unsafe { action.targetFrame() }.map(|frame| unsafe { frame.isMainFrame() });
            let url = unsafe { action.request() }.URL().and_then(|url| url.absoluteString());
            match (is_page, url.map(|url| url.to_string())) {
                (Some(false), Some(url)) => {
                    if let Some(page) = address(webview) {
                        add_scripts(webview, scripts, blocker, &page, &url);
                    }
                }
                (Some(true), Some(url)) if self.replace_page(webview, action, &url) => {
                    decide.call((WKNavigationActionPolicy::Cancel,));
                    return;
                }
                // WebKit hides elements by the rules it has when it asks for the page, before it starts.
                (Some(true), Some(url))
                    if !unsafe { action.shouldPerformDownload() } && !scripts.borrow().is_for(*id, &url) =>
                {
                    set_filter(webview, *id, scripts, blocker, &url);
                }
                _ => {}
            }
            unsafe {
                inner.webView_decidePolicyForNavigationAction_decisionHandler(webview, action, decide);
            }
        }

        #[unsafe(method(webView:didStartProvisionalNavigation:))]
        fn started(&self, webview: &WKWebView, navigation: Option<&WKNavigation>) {
            let NavigationDelegateIvars { inner, .. } = self.ivars();
            if inner.respondsToSelector(sel!(webView:didStartProvisionalNavigation:)) {
                unsafe { inner.webView_didStartProvisionalNavigation(webview, navigation) };
            }
            set_filter_for_next_page(webview, self.ivars());
        }

        #[unsafe(method(webView:didReceiveServerRedirectForProvisionalNavigation:))]
        fn redirected(&self, webview: &WKWebView, _navigation: Option<&WKNavigation>) {
            set_filter_for_next_page(webview, self.ivars());
        }

        #[unsafe(method(webView:didCommitNavigation:))]
        fn committed(&self, webview: &WKWebView, navigation: Option<&WKNavigation>) {
            let NavigationDelegateIvars { inner, id, proxy, counter, notice, on_screen, .. } = self.ivars();
            *on_screen.borrow_mut() = unsafe { webview.backForwardList().currentItem() };
            // The notice stands for one blocked request.
            counter.count.set(notice.take().is_some().into());
            unsafe { inner.webView_didCommitNavigation(webview, navigation) };
            if let Some(url) = unsafe { webview.URL() }.and_then(|url| url.absoluteString()) {
                let _ = proxy.send_event(UserEvent::Committed(*id, url.to_string()));
            }
        }

        #[unsafe(method(webView:didFailProvisionalNavigation:withError:))]
        fn failed(&self, webview: &WKWebView, _navigation: Option<&WKNavigation>, error: &NSError) {
            // Pages also "fail" when the user stops them or when they turn into a download.
            let network = error.domain().isEqualToString(unsafe { NSURLErrorDomain });
            if !network || error.code() == NSURLErrorCancelled {
                return;
            }
            let address = error
                .userInfo()
                .objectForKey(unsafe { NSURLErrorFailingURLErrorKey })
                .and_then(|url| url.downcast::<NSURL>().ok());
            if let Some(address) = address {
                if let Some(url) = address.absoluteString() {
                    let NavigationDelegateIvars { id, proxy, .. } = self.ivars();
                    let _ = proxy.send_event(UserEvent::Failed(*id, url.to_string()));
                }
                show_page_error(webview, &address, &error.localizedDescription().to_string());
            }
        }

        #[unsafe(method(webViewWebContentProcessDidTerminate:))]
        fn crashed(&self, webview: &WKWebView) {
            if let Some(address) = unsafe { webview.URL() } {
                if let Some(url) = address.absoluteString() {
                    let NavigationDelegateIvars { id, proxy, .. } = self.ivars();
                    let _ = proxy.send_event(UserEvent::Failed(*id, url.to_string()));
                }
                show_page_error(webview, &address, "The page crashed.");
            }
        }
    }
);

impl NavigationDelegate {
    fn new(mtm: MainThreadMarker, ivars: NavigationDelegateIvars) -> Retained<Self> {
        let delegate = Self::alloc(mtm).set_ivars(ivars);
        unsafe { msg_send![super(delegate), init] }
    }

    /// Loads a notice or a cleaner address in place of a page, if the ad blocker wants that. Returns whether
    /// it does.
    fn replace_page(&self, webview: &WKWebView, action: &WKNavigationAction, url: &str) -> bool {
        let NavigationDelegateIvars { id, proxy, blocker, notice, on_screen, .. } = self.ivars();
        if notice.borrow().as_deref() == Some(url) {
            return false;
        }
        let request = unsafe { action.request() };
        let method = request.HTTPMethod().map_or("GET".to_owned(), |method| method.to_string());
        match judge_page(blocker, url, &method) {
            Verdict::Show => false,
            Verdict::Block => {
                if unsafe { action.navigationType() } == WKNavigationType::BackForward {
                    let history = unsafe { webview.backForwardList() };
                    let item_at = |index: i32| unsafe { history.itemAtIndex(index as isize) };
                    let is_shown = |index| Some(item_at(index)? == *on_screen.borrow().as_ref()?);
                    if let Some(next) = direction(is_shown).and_then(item_at) {
                        unsafe { webview.goToBackForwardListItem(&next) };
                        return true;
                    }
                }
                *notice.borrow_mut() = Some(url.to_owned());
                let _ = proxy.send_event(UserEvent::Failed(*id, url.to_owned()));
                let html = NSString::from_str(engine::BLOCKED_PAGE);
                unsafe { webview.loadSimulatedRequest_responseHTMLString(&request, &html) };
                true
            }
            Verdict::Clean(clean) => {
                if method != "GET" {
                    return false;
                }
                let source = unsafe { action.sourceFrame() };
                let opener = source.as_ref().and_then(|frame| unsafe { frame.webView() });
                let is_popup = opener.is_some_and(|opener| *opener != *webview);
                // The tab has the address beforehand if Ferrium asked for it.
                if !is_popup && address(webview).as_deref() == Some(url) {
                    let Some(clean) = NSURL::URLWithString(&NSString::from_str(&clean)) else { return false };
                    unsafe { webview.loadRequest(&NSURLRequest::requestWithURL(&clean)) };
                    return true;
                }
                // Links that hide where the visit comes from stay as they are.
                let is_link = unsafe { action.navigationType() } == WKNavigationType::LinkActivated
                    && source.is_some_and(|frame| unsafe { frame.isMainFrame() })
                    && request.valueForHTTPHeaderField(ns_string!("Referer")).is_some();
                let replaces = is_popup || is_link;
                if replaces {
                    unsafe {
                        webview.evaluateJavaScript_inFrame_inContentWorld_completionHandler(
                            &NSString::from_str(&open_from_page(&clean)),
                            None,
                            &WKContentWorld::defaultClientWorld(self.mtm()),
                            None,
                        );
                    }
                }
                replaces
            }
        }
    }
}

/// Keeps the address, so that reloading tries it again.
fn show_page_error(webview: &WKWebView, address: &NSURL, reason: &str) {
    let host = address.host().map(|host| host.to_string()).unwrap_or_default();
    let html = error_page(&host, reason);
    let request = NSURLRequest::requestWithURL(address);
    unsafe {
        webview.loadSimulatedRequest_responseHTMLString(&request, &NSString::from_str(&html))
    };
}

struct UiDelegateIvars {
    inner: Retained<ProtocolObject<dyn WKUIDelegate>>,
    id: TabId,
    proxy: EventLoopProxy<UserEvent>,
}

define_class!(
    /// Shows JavaScript dialogs, which wry leaves out. The rest goes to wry's delegate.
    #[unsafe(super(NSObject))]
    #[thread_kind = MainThreadOnly]
    #[ivars = UiDelegateIvars]
    struct UiDelegate;

    unsafe impl NSObjectProtocol for UiDelegate {}

    impl UiDelegate {
        #[unsafe(method(respondsToSelector:))]
        fn responds_to_selector(&self, selector: Sel) -> bool {
            let own: bool = unsafe { msg_send![super(self), respondsToSelector: selector] };
            own || self.ivars().inner.respondsToSelector(selector)
        }

        #[unsafe(method(forwardingTargetForSelector:))]
        fn forwarding_target(&self, _selector: Sel) -> *const AnyObject {
            Retained::as_ptr(&self.ivars().inner).cast()
        }
    }

    unsafe impl WKUIDelegate for UiDelegate {
        #[unsafe(method(webViewDidClose:))]
        fn closed(&self, _webview: &WKWebView) {
            let _ = self.ivars().proxy.send_event(UserEvent::Closed(self.ivars().id));
        }

        #[unsafe(method(webView:runJavaScriptAlertPanelWithMessage:initiatedByFrame:completionHandler:))]
        fn alert(
            &self,
            _webview: &WKWebView,
            message: &NSString,
            frame: &WKFrameInfo,
            done: &Block<dyn Fn()>,
        ) {
            dialog(self.mtm(), frame, message, false).runModal();
            done.call(());
        }

        #[unsafe(method(webView:runJavaScriptConfirmPanelWithMessage:initiatedByFrame:completionHandler:))]
        fn confirm(
            &self,
            _webview: &WKWebView,
            message: &NSString,
            frame: &WKFrameInfo,
            done: &Block<dyn Fn(Bool)>,
        ) {
            let answer = dialog(self.mtm(), frame, message, true).runModal();
            done.call((Bool::new(answer == NSAlertFirstButtonReturn),));
        }

        #[unsafe(method(webView:runJavaScriptTextInputPanelWithPrompt:defaultText:initiatedByFrame:completionHandler:))]
        fn prompt(
            &self,
            _webview: &WKWebView,
            message: &NSString,
            default: Option<&NSString>,
            frame: &WKFrameInfo,
            done: &Block<dyn Fn(*mut NSString)>,
        ) {
            let mtm = self.mtm();
            let dialog = dialog(mtm, frame, message, true);
            let field = NSTextField::initWithFrame(
                NSTextField::alloc(mtm),
                NSRect::new(NSPoint::new(0.0, 0.0), NSSize::new(280.0, 24.0)),
            );
            field.setStringValue(default.unwrap_or(ns_string!("")));
            dialog.setAccessoryView(Some(&field));
            dialog.window().setInitialFirstResponder(Some(&field));
            if dialog.runModal() == NSAlertFirstButtonReturn {
                done.call((Retained::as_ptr(&field.stringValue()).cast_mut(),));
            } else {
                done.call((ptr::null_mut(),));
            }
        }
    }
);

impl UiDelegate {
    fn new(
        mtm: MainThreadMarker,
        inner: Retained<ProtocolObject<dyn WKUIDelegate>>,
        id: TabId,
        proxy: EventLoopProxy<UserEvent>,
    ) -> Retained<Self> {
        let delegate = Self::alloc(mtm).set_ivars(UiDelegateIvars { inner, id, proxy });
        unsafe { msg_send![super(delegate), init] }
    }
}

/// Names the site, so that a page cannot pass its dialog off as one of Ferrium's.
fn dialog(
    mtm: MainThreadMarker,
    frame: &WKFrameInfo,
    message: &NSString,
    can_cancel: bool,
) -> Retained<NSAlert> {
    let host = unsafe { frame.securityOrigin().host() }.to_string();
    let site = if host.is_empty() { "This page" } else { &host };
    let dialog = NSAlert::new(mtm);
    dialog.setMessageText(&NSString::from_str(&format!("{site} says")));
    dialog.setInformativeText(message);
    dialog.addButtonWithTitle(ns_string!("OK"));
    if can_cancel {
        dialog.addButtonWithTitle(ns_string!("Cancel"));
    }
    dialog
}
