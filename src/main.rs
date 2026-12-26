// Copyright (C) 2026 PierrunoYT
// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission under GPLv3 section 7: see LICENSE-EXCEPTION.md.

#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

#[cfg(not(any(windows, target_os = "macos", target_os = "linux")))]
compile_error!("Ferrium supports Windows, macOS and Linux");

mod address;
mod blocker;
mod bookmarks;
mod directives;
mod downloads;
mod engine;
#[cfg(not(target_os = "macos"))]
mod handover;
mod history;
mod placement;
mod platform;
mod profile;
#[cfg(windows)]
mod reopen;
mod session;
mod settings;
mod start;
mod version;
mod zoom;

use std::{
    borrow::Cow,
    cell::{Cell, RefCell},
    env,
    rc::Rc,
    sync::mpsc::{self, Receiver, Sender},
    time::{Duration, Instant, SystemTime, UNIX_EPOCH},
};

use blocker::Blocker;
use bookmarks::{Bookmark, Bookmarks};
use history::History;
use placement::{Moves, Place, Placement, PlacementFile};
use profile::Search;
use serde::{Deserialize, Serialize};
use session::{SavedTab, Session, SessionFile};
use settings::{SearchEngine, Settings, SettingsFile};
use start::START;
use version::LatestVersion;
use zoom::ZoomLevels;
use tao::{
    event::{Event, WindowEvent},
    event_loop::{ControlFlow, EventLoop, EventLoopBuilder, EventLoopProxy},
    window::{Fullscreen, Window, WindowBuilder},
};
use wry::{WebContext, WebView, WebViewBuilder};

const SHELL_PAGE: &str = include_str!("shell.html");
/// A function that lets the user choose an element of the page.
const PICKER: &str = include_str!("picker.js");
/// How often to ask the element picker for its result.
const PICKER_CHECK: Duration = Duration::from_millis(200);
/// Height of the tab strip and toolbar in logical pixels; must match `#strip` and `#bar` in `shell.html`.
const SHELL_HEIGHT: f64 = 82.0;
/// Height of the bookmarks bar in logical pixels; must match `#favorites` in `shell.html`.
const BOOKMARKS_BAR_HEIGHT: f64 = 34.0;
/// How many bookmarks to put there. More do not fit on any screen.
const MAX_BAR_BOOKMARKS: usize = 60;
/// How long new titles wait, so that a page that changes its title all the time cannot keep Ferrium busy.
const TITLE_REST: Duration = Duration::from_millis(100);
const MAX_TITLE: usize = 300;
/// Ferrium gives up when the toolbar crashes this many times, each time soon after the last one.
const MAX_SHELL_CRASHES: u32 = 4;
const SHELL_CRASH_REST: Duration = Duration::from_secs(10);
/// How long to tell which site has gone fullscreen, and the height of that note in logical pixels.
const FULLSCREEN_NOTE: Duration = Duration::from_secs(4);
const FULLSCREEN_NOTE_HEIGHT: f64 = 44.0;
/// How often to look for settings that another window has changed, besides when the user comes back to this one.
const SETTINGS_CHECK: Duration = Duration::from_secs(60 * 60);
/// How long the window has to rest before its size and place are saved.
const PLACEMENT_REST: Duration = Duration::from_secs(1);
/// How many closed tabs can be reopened.
const MAX_CLOSED_TABS: usize = 25;
/// The argument that opens a private window.
const PRIVATE: &str = "--private";
/// How many visited pages the history shows. Searching finds the others.
const MAX_SHOWN_PAGES: usize = 500;

type TabId = u32;

/// Something the user asked for, from the shell page or a keyboard shortcut.
#[derive(Clone, Debug, PartialEq, Deserialize)]
#[serde(tag = "type", content = "value", rename_all = "camelCase")]
enum Command {
    /// The shell page has loaded and can be rendered.
    Ready,
    NewTab,
    /// Opens a window that forgets everything when it is closed.
    NewPrivateWindow,
    SelectTab(TabId),
    /// Selects a tab instead of opening its page here, and closes this tab if it is a new one.
    SwitchToTab(TabId),
    SelectTabAt(usize),
    SelectLastTab,
    NextTab,
    PreviousTab,
    /// Moves a tab to another place, counted from zero.
    MoveTab {
        id: TabId,
        index: usize,
    },
    /// Moves the active tab by one place.
    MoveActiveTab {
        backwards: bool,
    },
    /// Mutes a tab, or the active one without an ID. Does the opposite if it is muted.
    ToggleMute(Option<TabId>),
    CloseTab(TabId),
    CloseActiveTab,
    ReopenTab,
    /// Opens the address of a tab once more, next to it. Without an ID, that of the active one.
    DuplicateTab(Option<TabId>),
    CloseOtherTabs(TabId),
    CloseTabsToRight(TabId),
    /// Keeps a tab in front of the others, or stops that.
    TogglePin(TabId),
    /// Shows what the user can do with a tab.
    ShowTabMenu(TabId),
    Navigate(String),
    Back,
    Forward,
    Reload,
    /// Asks the site for everything again, also for what is in the cache.
    ReloadWithoutCache,
    Stop,
    FocusAddress,
    ToggleFullscreen,
    ZoomIn,
    ZoomOut,
    ZoomReset,
    Print,
    /// Adds the active page to the bookmarks, or removes it.
    ToggleBookmark,
    /// Shows a list in place of the page, or hides it again.
    TogglePanel(Panel),
    HidePanel,
    SearchPanel(String),
    RemoveItem(String),
    RenameBookmark {
        url: String,
        title: String,
    },
    /// Forgets the visits of the last hours, or everything.
    ClearHistory {
        hours: Option<u32>,
    },
    /// Deletes the cookies and everything else that websites keep.
    ClearSiteData,
    /// Blocks ads on the site of the active page, or allows them.
    ToggleBlocking,
    /// Blocks ads, except on the allowed sites, or nowhere.
    EnableBlocking(bool),
    /// Replaces the user's own rules for the ad blocker.
    SetRules(String),
    AddList(String),
    RemoveList(String),
    /// Lets the user click an element of the page to hide it from now on, or stops that.
    PickElement,
    SetSearchEngine(SearchEngine),
    /// Adds the bookmarks from a file of another browser.
    ImportBookmarks(Vec<Bookmark>),
    /// Saves the bookmarks in a file for other browsers.
    ExportBookmarks,
    /// Whether to look for new versions of Ferrium.
    CheckVersion(bool),
    /// Whether to open the tabs of the last time at the start.
    RestoreTabs(bool),
    /// Whether to show the bookmarks below the address bar.
    ShowBookmarksBar(bool),
    ToggleBookmarksBar,
    /// Has the system open links with Ferrium.
    BecomeDefaultBrowser,
    /// Keeps a download that could harm the computer.
    #[cfg(windows)]
    KeepDownload(std::path::PathBuf),
    /// Shows a downloaded file in its folder.
    ShowDownload(std::path::PathBuf),
    /// Opens the page with the latest version.
    ShowNewVersion,
    OpenInNewTab(String),
    /// Asks for pages that fit the text in the address bar.
    Suggest(String),
    /// Shows that many logical pixels of suggestions below the toolbar, in front of the page.
    ResizeSuggestions(f64),
    /// Shows the field for finding text in the page. WebView2 has its own.
    #[cfg(not(windows))]
    ShowFind,
    #[cfg(not(windows))]
    Find(FindQuery),
    /// Goes to the next match, or to the previous one.
    #[cfg(not(windows))]
    FindAgain {
        backwards: bool,
    },
    #[cfg(not(windows))]
    StopFind,
}

/// A line of a menu that the system shows at the mouse.
struct MenuEntry {
    text: &'static str,
    enabled: bool,
    command: Command,
}

#[cfg(not(windows))]
#[derive(Clone, Debug, PartialEq, Deserialize)]
struct FindQuery {
    text: String,
    backwards: bool,
    /// Whether to go on from the current match, rather than to check whether it still matches.
    again: bool,
}

#[derive(Serialize)]
struct Suggestions {
    /// What the user had typed, which may have changed by now.
    input: String,
    pages: Vec<SuggestedPage>,
}

#[derive(Serialize)]
struct SuggestedPage {
    #[serde(flatten)]
    page: Bookmark,
    /// Another tab that shows this page.
    tab: Option<TabId>,
}

/// A list that the toolbar can show in place of the page.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
enum Panel {
    Bookmarks,
    History,
    Downloads,
    AdBlocking,
    Settings,
}

/// What the panel for the settings shows.
#[derive(Serialize)]
struct ShellSettings {
    version: &'static str,
    check_version: bool,
    restore_tabs: bool,
    bookmarks_bar: bool,
    search: SearchEngine,
    /// All search engines with their names.
    engines: [(SearchEngine, &'static str); SearchEngine::ALL.len()],
}

/// The part of the panel for the ad blocker that is not a list of sites.
#[derive(Serialize)]
struct BlockerSettings {
    rules: String,
    /// The addresses of the lists that the user added, and whether each has been downloaded.
    lists: Vec<(String, bool)>,
}

/// What the element picker in the page has to say when it is done.
#[derive(Deserialize)]
struct Picked {
    /// Missing if the user cancelled.
    selector: Option<String>,
}

/// The element picker that is open in a page.
struct Picker {
    tab: TabId,
    /// The address of the page. It may have gone on to another one when the result arrives.
    url: String,
    /// The name of the variable in the page that holds the result.
    name: String,
    /// Pages cannot call Ferrium, so it asks them again and again.
    next: Instant,
    sender: Sender<String>,
    answers: Receiver<String>,
    /// Whether it had to close. The user may have chosen an element just before that.
    closing: bool,
}

#[derive(Serialize)]
struct PanelItem<'a> {
    title: &'a str,
    url: &'a str,
    /// The last visit, in seconds since 1970.
    time: Option<u64>,
    note: Option<&'static str>,
    /// Whether the user has yet to decide about this download.
    waiting: bool,
}

enum UserEvent {
    Command(Command),
    /// The URL or history of a tab changed.
    Changed(TabId),
    Title(TabId, String),
    Loading(TabId, bool),
    /// A page started or stopped to play sound.
    Playing(TabId, bool),
    /// The size of a page changed. WebView2 lets the user do that with the mouse wheel, too.
    #[cfg(windows)]
    Zoomed(TabId),
    /// An error replaced the page at this address. Arrives before the tab stops loading.
    Failed(TabId, String),
    /// A tab started to load this address.
    #[cfg(windows)]
    Navigating(TabId, String),
    /// The ad blocker stopped more requests of a tab. WebKitGTK does not tell.
    #[cfg(not(target_os = "linux"))]
    Blocked(TabId),
    /// WebKit reports another address, maybe of a page that has yet to answer.
    #[cfg(not(windows))]
    AddressReported(TabId),
    /// The page at this address replaced the previous one.
    #[cfg(not(windows))]
    Committed(TabId, String),
    /// How often a page contains the text to find, or `None` if it does but nobody knows how often.
    #[cfg(not(windows))]
    Found(TabId, Option<u32>, Option<String>),
    /// WebKit has loaded the filter lists, or failed to.
    #[cfg(not(windows))]
    FilterChanged {
        failed: bool,
    },
    /// A page entered or left fullscreen. WebKit handles this alone on macOS.
    #[cfg(not(target_os = "macos"))]
    Fullscreen(TabId, bool),
    Closed(TabId),
    /// The process that draws the toolbar crashed.
    ShellCrashed,
    /// The main process of WebView2 crashed, which closed every webview.
    #[cfg(windows)]
    EngineCrashed,
    /// The download from this address has ended.
    Downloaded { url: String, path: Option<std::path::PathBuf>, success: bool },
    /// A download goes to this file.
    DownloadStarted(String, std::path::PathBuf),
    /// A download could harm the computer, so the user has to decide.
    #[cfg(windows)]
    AskToKeep(platform::KeepRequest),
    /// Another Ferrium may have handed addresses over.
    #[cfg(not(target_os = "macos"))]
    HandedOver,
    /// A page asks for a popup, which needs a tab.
    #[cfg(windows)]
    NewWindow(platform::PopupRequest),
    /// A page opened a popup, whose tab exists already.
    #[cfg(not(windows))]
    Opened(Box<Tab>),
}

struct Page {
    webview: WebView,
    hooks: platform::Hooks,
    /// The size that Ferrium set last. WebView2 goes back to it when it loads another page.
    #[cfg(windows)]
    zoom: Cell<f64>,
}

struct Tab {
    id: TabId,
    /// `None` for a restored tab that was not selected yet. The active tab always has one.
    page: Option<Page>,
    title: String,
    /// Whether the title is not in the toolbar and in the history yet.
    title_changed: bool,
    /// The address of the page, or `START`. After a crash, the webview no longer knows it.
    url: String,
    /// The address the user asked for, shown until the page replaces the previous one. It goes as soon
    /// as the tab does anything else, so that a page cannot stay on screen under this address.
    pending: Option<String>,
    /// The page that the history has already.
    visited: String,
    /// The address of a page that could not be loaded, which the history leaves out.
    failed: Option<String>,
    loading: bool,
    /// Whether the page plays sound, even if nobody hears it because the tab is muted.
    playing: bool,
    muted: bool,
    /// Pinned tabs are in front of all others.
    pinned: bool,
}

/// A tab the user closed, and where it was.
struct ClosedTab {
    index: usize,
    tab: SavedTab,
}

#[derive(Serialize)]
struct ShellState<'a> {
    tabs: Vec<ShellTab<'a>>,
    active: TabId,
    url: Cow<'a, str>,
    /// Whether the page came over plain HTTP.
    insecure: bool,
    can_go_back: bool,
    can_go_forward: bool,
    /// `None` if the page cannot be a bookmark.
    bookmarked: Option<bool>,
    /// Whether ads are blocked on this page. `None` if that is off everywhere, or if it is no web page.
    blocking: Option<bool>,
    blocking_enabled: bool,
    /// How many requests of this page were blocked, if the engine tells.
    blocked: Option<u32>,
    panel: Option<Panel>,
    private: bool,
    /// The number of a newer version of Ferrium.
    new_version: Option<&'a str>,
    /// In percent. `None` if the page has its normal size.
    zoom: Option<u32>,
}

#[derive(Serialize)]
struct ShellTab<'a> {
    id: TabId,
    title: &'a str,
    loading: bool,
    playing: bool,
    muted: bool,
    /// The letter that a pinned tab shows in place of its title.
    pinned: Option<char>,
}

impl Tab {
    /// Only the active tab is certain to have a webview.
    fn webview(&self) -> &WebView {
        &self.page.as_ref().expect("selecting a tab creates its webview").webview
    }

    /// Reads the address from the webview.
    fn update_url(&mut self) {
        let Some(Page { webview, .. }) = &self.page else { return };
        // Fails after a crash, and in WKWebView until a page starts loading.
        let Ok(url) = webview.url() else { return };
        // While loading, WebKit gives the address of the next page, with the previous one still on
        // screen. Only accept what that page could also show with `history.pushState`.
        #[cfg(not(windows))]
        if platform::is_loading(webview) && !address::same_origin(&url, &self.url) {
            return;
        }
        self.url = start::recognize(url);
    }

    /// The address to show and to open again.
    fn address(&self) -> &str {
        self.pending.as_ref().unwrap_or(&self.url)
    }

    /// The address of the page on screen, unless it only makes sense in this tab.
    fn lasting_url(&self) -> Option<Cow<'_, str>> {
        let url = Some(&*self.url).filter(|url| is_lasting(url) && self.pending.is_none());
        url.map(address::without_password)
    }

    /// Returns `None` for pages that cannot be opened again, such as an empty popup. A pinned tab then keeps the
    /// page before.
    fn save(&self) -> Option<SavedTab> {
        let url = match self.address() {
            START => String::new(),
            url if is_lasting(url) => address::without_password(url).into(),
            _ if self.pinned => self.visited.clone(),
            _ => return None,
        };
        Some(SavedTab { url, title: self.title.clone(), pinned: self.pinned })
    }

    /// The letter for a pinned tab, from the name of the site.
    fn letter(&self) -> char {
        let address = url::Url::parse(self.address()).ok();
        let host = address.as_ref().and_then(|address| address.host_str()).unwrap_or(&self.title);
        let name = host.strip_prefix("www.").unwrap_or(host);
        let letter = name.chars().find(|letter| letter.is_alphanumeric()).unwrap_or('•');
        letter.to_uppercase().next().unwrap_or(letter)
    }
}

/// Whether the address can be opened again later.
fn is_lasting(url: &str) -> bool {
    address::is_address(url) && !url.starts_with("about:")
}

/// Creates tabs. Shared with the pages, because on macOS and Linux a popup needs its tab right away.
struct TabFactory {
    // Webviews are declared before the window so they are dropped first.
    shell: WebView,
    host: platform::Host,
    window: Window,
    /// Holds cookies and other site data. WebKitGTK needs it as long as any webview exists.
    context: RefCell<WebContext>,
    next_id: Cell<TabId>,
    proxy: EventLoopProxy<UserEvent>,
    blocker: Rc<Blocker>,
    /// The folder of the context if the window is private. Goes last, as the context still writes to it.
    #[cfg(target_os = "linux")]
    _private_data: Option<platform::PrivateData>,
}

impl TabFactory {
    /// Loads an address or `START`. Without one nothing is loaded, as a popup requires.
    fn build(
        self: &Rc<Self>,
        url: Option<&str>,
        opener: Option<platform::Opener>,
    ) -> wry::Result<Tab> {
        let id = self.new_id();
        Ok(Tab {
            id,
            page: Some(self.build_page(id, url, opener)?),
            title: String::new(),
            title_changed: false,
            url: String::new(),
            pending: url.filter(|url| *url != START).map(Into::into),
            visited: String::new(),
            failed: None,
            loading: url.is_some(),
            playing: false,
            muted: false,
            pinned: false,
        })
    }

    /// Makes a tab that loads its page when it is selected.
    fn restore(&self, tab: &SavedTab) -> Tab {
        // This is an address, so it is not searched.
        let pending = address::resolve(&tab.url, SearchEngine::default());
        Tab {
            id: self.new_id(),
            page: None,
            title: tab.title.clone(),
            title_changed: false,
            url: if pending.is_none() { START.to_owned() } else { String::new() },
            pending,
            visited: String::new(),
            failed: None,
            loading: false,
            playing: false,
            muted: false,
            pinned: tab.pinned,
        }
    }

    fn new_id(&self) -> TabId {
        let id = self.next_id.get();
        self.next_id.set(id + 1);
        id
    }

    #[cfg(windows)]
    fn build_page(
        self: &Rc<Self>,
        id: TabId,
        url: Option<&str>,
        opener: Option<platform::Opener>,
    ) -> wry::Result<Page> {
        platform::retry(|| self.try_build_page(id, url, opener), |error| error)
    }

    #[cfg(not(windows))]
    fn build_page(
        self: &Rc<Self>,
        id: TabId,
        url: Option<&str>,
        opener: Option<platform::Opener>,
    ) -> wry::Result<Page> {
        self.try_build_page(id, url, opener)
    }

    fn try_build_page(
        self: &Rc<Self>,
        id: TabId,
        url: Option<&str>,
        opener: Option<platform::Opener>,
    ) -> wry::Result<Page> {
        let titles = self.proxy.clone();
        let mut context = self.context.borrow_mut();
        let builder = WebViewBuilder::new_with_web_context(&mut context)
            .with_devtools(true)
            .with_hotkeys_zoom(true)
            .with_autoplay(false)
            .with_back_forward_navigation_gestures(true)
            .with_document_title_changed_handler(move |title| {
                let _ = titles.send_event(UserEvent::Title(id, title));
            });
        #[cfg(not(windows))]
        let builder = {
            let factory = self.clone();
            builder.with_new_window_req_handler(move |url, features| {
                let page = platform::opening_page(&features.opener);
                if page.is_some_and(|page| factory.blocker.blocks_popup(&page, &url)) {
                    return wry::NewWindowResponse::Deny;
                }
                match factory.build(None, Some(features.opener)) {
                    Ok(tab) => {
                        let response = platform::popup_response(tab.webview());
                        let _ = factory.proxy.send_event(UserEvent::Opened(Box::new(tab)));
                        response
                    }
                    Err(error) => {
                        eprintln!("ferrium: {error}");
                        wry::NewWindowResponse::Deny
                    }
                }
            })
        };
        #[cfg(target_os = "macos")]
        let builder = with_downloads(builder, &self.proxy);
        let webview = self.host.build_tab(&self.window, &self.shell, builder, opener)?;
        let hooks = platform::attach_tab(&webview, id, &self.proxy, &self.blocker)?;
        // Only now, so that nothing of the first page gets past the ad blocker.
        if let Some(url) = url {
            let url = if url == START { &start::ADDRESS } else { url };
            #[cfg(windows)]
            platform::load_first(&webview, &hooks, url)?;
            #[cfg(not(windows))]
            {
                platform::apply_filter(&webview, &hooks, &self.blocker, url);
                webview.load_url(url)?;
            }
        }
        Ok(Page {
            webview,
            hooks,
            #[cfg(windows)]
            zoom: Cell::new(1.0),
        })
    }
}

/// Saves downloads to the Downloads folder. On Windows, WebView2 does this.
#[cfg(not(windows))]
fn with_downloads<'a>(
    builder: WebViewBuilder<'a>,
    proxy: &EventLoopProxy<UserEvent>,
) -> WebViewBuilder<'a> {
    let (started, finished) = (proxy.clone(), proxy.clone());
    builder
        .with_download_started_handler(move |url, path| {
            platform::choose_download_path(path);
            // WebKit does not create a missing folder. If this fails, so does the download, which is shown.
            if let Some(folder) = path.parent() {
                let _ = std::fs::create_dir_all(folder);
            }
            let _ = started.send_event(UserEvent::DownloadStarted(url, path.clone()));
            true
        })
        // On macOS, a finished download only comes with its URL.
        .with_download_completed_handler(move |url, path, success| {
            let _ = finished.send_event(UserEvent::Downloaded { url, path, success });
        })
}

struct App {
    /// Goes before the pages that ask.
    #[cfg(windows)]
    keep_requests: Vec<platform::KeepRequest>,
    tabs: Vec<Tab>,
    /// The last one was closed last.
    closed_tabs: Vec<ClosedTab>,
    /// Whether to forget everything when the window closes, except for what the user keeps on purpose, such as
    /// bookmarks. A private window has its own process.
    private: bool,
    /// `None` if another running Ferrium keeps its tabs there, if the profile cannot be written, or if the
    /// window is private.
    session: Option<SessionFile>,
    /// Only the window that keeps its tabs saves this.
    placement_file: PlacementFile,
    placement: Placement,
    moves: Moves,
    /// When to save the placement, after the window has moved or changed its size.
    placement_due: Option<Instant>,
    /// When to show the titles that have changed.
    titles_due: Option<Instant>,
    bookmarks: Bookmarks,
    history: History,
    settings: SettingsFile,
    zoom_levels: ZoomLevels,
    next_settings_check: Instant,
    latest: LatestVersion,
    downloads: downloads::Downloads,
    /// The pages of closed tabs with running downloads.
    #[cfg(windows)]
    closed_pages: Vec<Page>,
    /// Tells when another Ferrium hands addresses over. Only the window that keeps its tabs takes them.
    #[cfg(not(target_os = "macos"))]
    _handover: Option<platform::FolderWatch>,
    /// Covers the page while it is shown.
    panel: Option<Panel>,
    picker: Option<Picker>,
    suggestions_height: f64,
    factory: Rc<TabFactory>,
    active: usize,
    /// Whether the user put the browser in fullscreen.
    fullscreen: bool,
    /// Whether the active page, such as a video, is in fullscreen.
    page_fullscreen: bool,
    /// When to hide the note that tells which site is in fullscreen.
    fullscreen_note: Option<Instant>,
    /// The addresses to open in a new process after WebView2 crashed.
    #[cfg(windows)]
    reopen: Option<Vec<String>>,
    /// Whether the toolbar has the keyboard, rather than the page.
    shell_focused: Rc<Cell<bool>>,
    /// How many times the toolbar has crashed in a row, and when it did last.
    shell_crashes: (u32, Instant),
}

impl App {
    fn new(event_loop: &EventLoop<UserEvent>) -> Result<Self, Box<dyn std::error::Error>> {
        let (private, arguments) = arguments();
        let folder = platform::profile_dir().ok_or("the folder for the browser profile is unknown")?;
        #[cfg(target_os = "linux")]
        if let Err(error) = platform::keep_from_others(&folder) {
            eprintln!("ferrium: other users may read the browser profile: {error}");
        }
        let blocker = Rc::new(Blocker::open(&folder));
        let session = if private { Ok(None) } else { SessionFile::open(&folder) };
        let session = session.unwrap_or_else(|error| {
            eprintln!("ferrium: cannot save the open tabs: {error}");
            None
        });
        let placement_file = PlacementFile::open(&folder);
        let placement = placement_file.saved();
        let mut window = WindowBuilder::new()
            .with_title("Ferrium")
            .with_inner_size(placement.size())
            .with_min_inner_size(placement::MIN_SIZE);
        // Other windows would cover the first one exactly.
        let screens = event_loop
            .available_monitors()
            .map(|screen| (screen.position(), screen.size(), screen.scale_factor()));
        let position = placement.position_on(screens).filter(|_| session.is_some());
        if let Some(position) = position {
            window = window.with_position(position);
        }
        #[cfg(target_os = "linux")]
        let window = window.with_maximized(placement.maximized && session.is_some());
        // Hides that the window moves once more.
        #[cfg(windows)]
        let window = window.with_visible(false);
        let window = platform::with_icon(window, event_loop)?.build(event_loop)?;
        #[cfg(not(target_os = "linux"))]
        {
            // On macOS, `with_position` leaves out the title bar, so the window would move up at every start. On
            // Windows, it does nothing if the corner of the window is on no screen.
            if let Some(position) = position {
                window.set_outer_position(position);
            }
            if placement.maximized && session.is_some() {
                window.set_maximized(true);
            }
        }
        #[cfg(windows)]
        window.set_visible(true);
        let proxy = event_loop.create_proxy();
        let shell_focused = Rc::new(Cell::new(false));

        let host = platform::Host::new(&window, &proxy, &shell_focused, private)?;
        #[cfg(not(target_os = "linux"))]
        let mut context = WebContext::new(platform::data_dir());
        #[cfg(target_os = "linux")]
        platform::delete_left_private_data();
        #[cfg(target_os = "linux")]
        let private_data = private.then(platform::PrivateData::new).transpose()?;
        #[cfg(target_os = "linux")]
        let mut context = WebContext::new(match &private_data {
            Some(data) => Some(data.folder().to_owned()),
            None => platform::data_dir(),
        });
        // WebKitGTK reports the downloads of all webviews of a context together.
        #[cfg(target_os = "linux")]
        platform::enable_sandbox(with_downloads(
            WebViewBuilder::new_with_web_context(&mut context),
            &proxy,
        ))?;
        let commands = proxy.clone();
        let shell = WebViewBuilder::new_with_web_context(&mut context)
            .with_devtools(false)
            .with_autoplay(false)
            .with_html(SHELL_PAGE)
            // The shell controls the browser, so nothing dropped on it may replace it.
            .with_navigation_handler(|url| url == "about:blank" || url.starts_with("data:text/html"))
            .with_ipc_handler(move |request| {
                if let Ok(command) = serde_json::from_str(request.body()) {
                    let _ = commands.send_event(UserEvent::Command(command));
                }
            });
        let shell = host.build_shell(&window, shell)?;
        let bookmarks = Bookmarks::open(&folder);
        if let Some(list) = blocker.first_list() {
            platform::install_list(&blocker, list, &proxy);
        }

        let mut app = Self {
            #[cfg(windows)]
            keep_requests: Vec::new(),
            tabs: Vec::new(),
            closed_tabs: Vec::new(),
            private,
            session,
            placement_file,
            placement,
            moves: Moves::default(),
            placement_due: None,
            titles_due: None,
            history: History::open(&folder),
            settings: SettingsFile::open(&folder),
            zoom_levels: ZoomLevels::open(&folder, private),
            next_settings_check: Instant::now() + SETTINGS_CHECK,
            latest: LatestVersion::open(&folder),
            downloads: Default::default(),
            #[cfg(windows)]
            closed_pages: Vec::new(),
            #[cfg(not(target_os = "macos"))]
            _handover: None,
            panel: None,
            picker: None,
            suggestions_height: 0.0,
            factory: Rc::new(TabFactory {
                shell,
                host,
                window,
                context: RefCell::new(context),
                next_id: Cell::new(0),
                proxy,
                blocker,
                #[cfg(target_os = "linux")]
                _private_data: private_data,
            }),
            bookmarks,
            active: 0,
            fullscreen: false,
            page_fullscreen: false,
            fullscreen_note: None,
            #[cfg(windows)]
            reopen: None,
            shell_focused,
            shell_crashes: (0, Instant::now()),
        };
        #[cfg(windows)]
        let left = if private { Vec::new() } else { reopen::left(platform::data_dir().as_deref()) };
        #[cfg(windows)]
        let arguments = arguments
            .into_iter()
            .chain(left.iter().flat_map(|left| left.addresses.lines().map(str::to_owned)));
        let engine = app.settings.get().search;
        let urls: Vec<String> =
            arguments.into_iter().filter_map(|argument| address::resolve(&argument, engine)).collect();
        let mut active = 0;
        let restore_all = app.settings.get().restore_tabs;
        if let Some(session) = &app.session {
            let Session { tabs, active: last } = session.saved();
            let tabs = tabs.iter().filter(|tab| restore_all || tab.pinned);
            // An empty tab is of no use next to the addresses to open, unless it is pinned.
            if urls.is_empty() || tabs.clone().any(|tab| !tab.url.is_empty() || tab.pinned) {
                app.tabs = tabs.map(|tab| app.factory.restore(tab)).collect();
                active = *last;
            }
        }
        for url in &urls {
            app.open_tab(Some(url))?;
        }
        #[cfg(windows)]
        left.into_iter().for_each(reopen::Left::delete);
        if urls.is_empty() {
            if app.tabs.is_empty() || !restore_all {
                app.open_tab(Some(START))?;
                app.focus_address()?;
            } else {
                app.select(active.min(app.tabs.len() - 1))?;
                if app.tabs[app.active].url == START {
                    app.focus_address()?;
                }
            }
        }
        #[cfg(not(target_os = "macos"))]
        if app.session.is_some()
            && let Err(error) = app.take_from_others(&folder)
        {
            eprintln!("ferrium: cannot take links from others: {error}");
        }
        Ok(app)
    }

    /// Opens what other Ferriums hand over from now on.
    #[cfg(not(target_os = "macos"))]
    fn take_from_others(&mut self, profile: &std::path::Path) -> Result<(), Box<dyn std::error::Error>> {
        let folder = handover::folder(profile);
        std::fs::create_dir_all(&folder)?;
        let proxy = &self.factory.proxy;
        let watch = platform::watch_folder(&folder, proxy, || UserEvent::HandedOver)?;
        // One may have waited since before.
        let _ = proxy.send_event(UserEvent::HandedOver);
        self._handover = Some(watch);
        Ok(())
    }

    /// Keeps the open tabs for the next start.
    fn save_session(&mut self, closing: bool) {
        let Some(file) = &mut self.session else { return };
        let before = &self.tabs[..self.active.min(self.tabs.len())];
        let active = before.iter().filter_map(Tab::save).count();
        let tabs = self.tabs.iter().filter_map(Tab::save).collect();
        if let Err(error) = file.save(Session { tabs, active }, closing) {
            eprintln!("ferrium: cannot save the open tabs: {error}");
        }
    }

    /// Whether the window is minimized or in fullscreen, and will go back to what it was before.
    fn is_away(&self) -> bool {
        let window = &self.factory.window;
        window.is_minimized() || self.is_fullscreen() || window.fullscreen().is_some()
    }

    /// Where the window is, unless it only is there for now.
    fn place(&self) -> Option<Place> {
        let window = &self.factory.window;
        if self.is_away() || window.is_maximized() {
            return None;
        }
        let size = window.inner_size().to_logical(window.scale_factor());
        let position = window.outer_position().ok().map(|place| (place.x, place.y));
        Some(Place { position, size: (size.width, size.height) })
    }

    /// Keeps the size and place of the window for the next start.
    fn save_placement(&mut self) {
        self.placement_due = None;
        self.moves = Moves::default();
        if self.session.is_none() {
            return;
        }
        if !self.is_away() {
            self.placement.maximized = self.factory.window.is_maximized();
        }
        if let Some(place) = self.place() {
            self.placement.set_place(place);
        }
        if let Err(error) = self.placement_file.save(self.placement) {
            eprintln!("ferrium: cannot save the size of the window: {error}");
        }
    }

    /// Opens a tab and switches to it.
    fn open_tab(&mut self, url: Option<&str>) -> wry::Result<()> {
        let tab = self.factory.build(url, None)?;
        self.add(tab)
    }

    /// Opens addresses that come from other programs, and shows the window.
    fn open_from_others(&mut self, addresses: impl IntoIterator<Item = String>) -> wry::Result<()> {
        let engine = self.settings.get().search;
        let urls: Vec<String> =
            addresses.into_iter().filter_map(|address| address::resolve(&address, engine)).collect();
        if urls.is_empty() {
            return Ok(());
        }
        self.factory.window.set_minimized(false);
        self.factory.window.set_focus();
        // On macOS, a link that starts Ferrium arrives after the start page, which may not have loaded yet.
        let first = &self.tabs[0];
        let is_loading = first.url.is_empty() && first.pending.is_none();
        let is_unused = self.tabs.len() == 1 && (is_loading || self.is_new_tab()?);
        for url in &urls {
            if let Err(error) = self.open_tab(Some(url)) {
                eprintln!("ferrium: cannot open {url}: {error}");
            }
        }
        if is_unused && self.tabs.len() > 1 {
            self.close(0)?;
        }
        Ok(())
    }

    /// Whether the active tab shows the start page and nothing else before, and is not pinned.
    fn is_new_tab(&self) -> wry::Result<bool> {
        let tab = &self.tabs[self.active];
        let page = tab.webview();
        let is_start = tab.url == START && tab.pending.is_none() && !tab.pinned;
        Ok(is_start && !page.can_go_back()? && !page.can_go_forward()?)
    }

    fn add(&mut self, tab: Tab) -> wry::Result<()> {
        self.tabs.push(tab);
        self.select(self.tabs.len() - 1)
    }

    /// Loads the page of a restored tab, unless that has happened.
    fn wake(&mut self, index: usize) -> wry::Result<()> {
        let tab = &mut self.tabs[index];
        if tab.page.is_none() {
            tab.page = Some(self.factory.build_page(tab.id, Some(tab.address()), None)?);
            tab.loading = true;
        }
        Ok(())
    }

    fn select(&mut self, index: usize) -> wry::Result<()> {
        if index >= self.tabs.len() {
            return Ok(());
        }
        self.wake(index)?;
        self.active = index;
        self.panel = None;
        self.show_shell()?;
        self.layout()?;
        // Show the new page before hiding the old one so the window never flashes empty.
        self.tabs[index].webview().set_visible(true)?;
        for (i, tab) in self.tabs.iter().enumerate() {
            if let Some(Page { webview, .. }) = &tab.page
                && i != index
            {
                webview.set_visible(false)?;
                #[cfg(not(windows))]
                platform::stop_find(webview);
            }
        }
        self.focus_page()?;
        self.render()
    }

    fn pinned_count(&self) -> usize {
        self.tabs.iter().filter(|tab| tab.pinned).count()
    }

    /// The place closest to this one where a tab can be inserted, as pinned tabs stay in front.
    fn allowed_place(&self, index: usize, pinned: bool) -> usize {
        let first_other = self.pinned_count();
        if pinned { index.min(first_other) } else { index.clamp(first_other, self.tabs.len()) }
    }

    /// Moves a tab to another place, or as close to it as possible.
    fn move_tab(&mut self, from: usize, to: usize) -> wry::Result<()> {
        let active = self.tabs[self.active].id;
        let tab = self.tabs.remove(from);
        let to = self.allowed_place(to, tab.pinned);
        self.tabs.insert(to, tab);
        self.active = self.position(active).expect("the active tab is still there");
        if from == to { Ok(()) } else { self.render() }
    }

    fn toggle_pin(&mut self, index: usize) -> wry::Result<()> {
        let active = self.tabs[self.active].id;
        let mut tab = self.tabs.remove(index);
        tab.pinned = !tab.pinned;
        self.tabs.insert(self.pinned_count(), tab);
        self.active = self.position(active).expect("the active tab is still there");
        self.render()
    }

    /// Closes a tab for the user, who may want it back. Returns `false` once none are left.
    fn close_for_user(&mut self, index: usize) -> wry::Result<bool> {
        if let Some(tab) = self.tabs[index].save() {
            if self.closed_tabs.len() == MAX_CLOSED_TABS {
                self.closed_tabs.remove(0);
            }
            self.closed_tabs.push(ClosedTab { index, tab });
        }
        self.close(index)
    }

    /// Closes the other tabs, or only those to the right. The active tab stays if it can.
    fn close_others(&mut self, id: TabId, only_right: bool) -> wry::Result<()> {
        // The tab may have closed itself while its menu was open. Then it is unclear what the others are.
        let Some(index) = self.position(id) else { return Ok(()) };
        let others = self.others(index, only_right);
        if others.contains(&self.tabs[self.active].id) {
            self.select(index)?;
        }
        // Backwards, so that reopening them puts each in its place.
        for id in others.into_iter().rev() {
            if let Some(index) = self.position(id) {
                self.close_for_user(index)?;
            }
        }
        Ok(())
    }

    /// The other tabs that are not pinned, or only those to the right.
    fn others(&self, index: usize, only_right: bool) -> Vec<TabId> {
        let others = self.tabs.iter().enumerate().filter(|(other, tab)| {
            !tab.pinned && if only_right { *other > index } else { *other != index }
        });
        others.map(|(_, tab)| tab.id).collect()
    }

    fn show_tab_menu(&self, index: usize) {
        let tab = &self.tabs[index];
        let entry = |text, enabled, command| Some(MenuEntry { text, enabled, command });
        let id = tab.id;
        let mute = if tab.muted { "Unmute tab" } else { "Mute tab" };
        let pin = if tab.pinned { "Unpin tab" } else { "Pin tab" };
        self.factory.host.show_menu(
            &self.factory.window,
            vec![
                // Only the window that keeps its tabs could bring a pinned one back.
                entry(
                    pin,
                    self.session.is_some() && (tab.pinned || tab.save().is_some()),
                    Command::TogglePin(id),
                ),
                entry("Duplicate tab", tab.save().is_some(), Command::DuplicateTab(Some(id))),
                entry(mute, tab.page.is_some(), Command::ToggleMute(Some(id))),
                None,
                entry("Close tab", true, Command::CloseTab(id)),
                entry("Close other tabs", !self.others(index, false).is_empty(), Command::CloseOtherTabs(id)),
                entry(
                    "Close tabs to the right",
                    !self.others(index, true).is_empty(),
                    Command::CloseTabsToRight(id),
                ),
                None,
                entry("Reopen closed tab", !self.closed_tabs.is_empty(), Command::ReopenTab),
            ],
        );
    }

    /// Closes a tab. Returns `false` once none are left.
    fn close(&mut self, index: usize) -> wry::Result<bool> {
        // The active tab must have a page, so give one to the next tab before this one is gone.
        if index == self.active && self.tabs.len() > 1 {
            self.wake(if index + 1 < self.tabs.len() { index + 1 } else { index - 1 })?;
        }
        let page = self.tabs.remove(index).page;
        #[cfg(not(windows))]
        drop(page);
        if self.tabs.is_empty() {
            return Ok(false);
        }
        #[cfg(windows)]
        if let Some(page) = page
            && platform::keep_for_downloads(&page.webview, &page.hooks, &self.factory.proxy)
        {
            self.closed_pages.push(page);
        }
        if index == self.active {
            self.select(index.min(self.tabs.len() - 1))?;
        } else {
            if index < self.active {
                self.active -= 1;
            }
            self.render()?;
        }
        Ok(true)
    }

    fn show_panel(&mut self, panel: Panel) -> wry::Result<()> {
        self.show_shell()?;
        #[cfg(not(windows))]
        platform::stop_find(self.tabs[self.active].webview());
        self.panel = Some(panel);
        self.layout()?;
        self.tabs[self.active].webview().set_visible(false)?;
        self.shell_focused.set(true);
        self.focus_webview(&self.factory.shell)?;
        self.render()?;
        if panel == Panel::AdBlocking {
            self.show_blocker_settings()?;
        } else if panel == Panel::Settings {
            self.show_settings()?;
        }
        self.fill_panel("")
    }

    fn show_settings(&self) -> wry::Result<()> {
        let engines = SearchEngine::ALL.map(|engine| (engine, engine.name()));
        let Settings { search, check_version, restore_tabs, bookmarks_bar } = self.settings.get();
        let version = version::CURRENT;
        let settings =
            ShellSettings { version, check_version, restore_tabs, bookmarks_bar, search, engines };
        self.call_shell("showSettings", &settings)
    }

    fn show_blocker_settings(&self) -> wry::Result<()> {
        let blocker = &self.factory.blocker;
        let settings = BlockerSettings { rules: blocker.rules(), lists: blocker.added_lists() };
        self.call_shell("showBlockerSettings", &settings)
    }

    fn toggle_picker(&mut self) -> wry::Result<()> {
        if self.picker.as_ref().is_some_and(|picker| !picker.closing) {
            return self.close_picker();
        }
        let tab = &self.tabs[self.active];
        if !self.factory.blocker.is_active_on(&tab.url) {
            return Ok(());
        }
        let time = SystemTime::now().duration_since(UNIX_EPOCH).unwrap_or_default();
        let name = format!("ferrium{:x}", time.as_nanos());
        tab.webview().evaluate_script(&format!("({PICKER})({name:?})"))?;
        let (sender, answers) = mpsc::channel();
        let (id, url) = (tab.id, tab.url.clone());
        let next = Instant::now();
        self.picker = Some(Picker { tab: id, url, name, next, sender, answers, closing: false });
        self.focus_page()
    }

    /// Closes the element picker, which `update_picker` still asks for its result.
    fn close_picker(&mut self) -> wry::Result<()> {
        let Some(picker) = &mut self.picker else { return Ok(()) };
        picker.closing = true;
        let tab = self.tabs.iter().find(|tab| tab.id == picker.tab);
        match tab.and_then(|tab| tab.page.as_ref()) {
            Some(page) => page.webview.evaluate_script(&format!("window.{}?.close()", picker.name)),
            None => Ok(()),
        }
    }

    /// Asks the element picker for its result. Returns when to call this again.
    fn update_picker(&mut self) -> wry::Result<Option<Instant>> {
        let left = |picker: &Picker| self.tabs[self.active].id != picker.tab || self.panel.is_some();
        if self.picker.as_ref().is_some_and(|picker| !picker.closing && left(picker)) {
            self.close_picker()?;
        }
        let Some(picker) = &mut self.picker else { return Ok(None) };
        let tab = self.tabs.iter().find(|tab| tab.id == picker.tab);
        let Some(page) = tab.and_then(|tab| tab.page.as_ref()) else {
            self.picker = None;
            return Ok(None);
        };
        let answer = picker.answers.try_iter().find_map(|answer| {
            serde_json::from_str::<Option<Picked>>(&answer).ok().flatten()
        });
        if let Some(Picked { selector }) = answer {
            let url = self.picker.take().map(|picker| picker.url).unwrap_or_default();
            let Some(selector) = selector else { return Ok(None) };
            let message = match self.factory.blocker.hide_on(&url, &selector) {
                Ok(true) => "Hidden from now on. \"Ad blocking\" lists the rule.",
                Ok(false) => "This element cannot be hidden",
                Err(error) => {
                    eprintln!("ferrium: cannot save the rule: {error}");
                    "Could not save the rule"
                }
            };
            if self.panel == Some(Panel::AdBlocking) {
                self.show_blocker_settings()?;
            }
            self.notify(message)?;
            return Ok(None);
        }
        let now = Instant::now();
        if picker.next <= now {
            picker.next = now + PICKER_CHECK;
            let name = &picker.name;
            let sender = picker.sender.clone();
            // The variable is gone after the page has loaded another one.
            let script = format!("window.{name} ? window.{name}.result : {{ selector: null }}");
            page.webview.evaluate_script_with_callback(&script, move |answer| {
                let _ = sender.send(answer);
            })?;
        }
        Ok(Some(picker.next))
    }

    fn hide_panel(&mut self) -> wry::Result<()> {
        if self.panel.take().is_none() {
            return Ok(());
        }
        self.tabs[self.active].webview().set_visible(true)?;
        self.layout()?;
        self.focus_page()?;
        self.render()
    }

    /// Lists what matches the query.
    fn fill_panel(&self, query: &str) -> wry::Result<()> {
        let search = Search::new(query);
        let allowed_sites;
        let downloads: Vec<(String, String, Option<&str>, bool)>;
        let items: Vec<PanelItem> = match self.panel {
            Some(Panel::Bookmarks) => self
                .bookmarks
                .list()
                .iter()
                .filter(|bookmark| search.matches(&bookmark.title, &bookmark.url))
                .map(|Bookmark { title, url }| PanelItem { title, url, time: None, note: None, waiting: false })
                .collect(),
            Some(Panel::History) => self
                .history
                .search(&search)
                .take(MAX_SHOWN_PAGES)
                .map(|page| {
                    let time = Some(page.time);
                    PanelItem { title: &page.title, url: &page.url, time, note: None, waiting: false }
                })
                .collect(),
            Some(Panel::Downloads) => {
                downloads = self
                    .downloads
                    .list()
                    .map(|download| {
                        #[cfg(windows)]
                        let waiting = self.keep_requests.iter().any(|request| request.path == download.path);
                        #[cfg(not(windows))]
                        let waiting = false;
                        let note = match download.state {
                            _ if waiting => Some("This type of file can harm your computer. Keep it?"),
                            downloads::State::Running => Some("Downloading"),
                            downloads::State::Done => None,
                            downloads::State::Failed => Some("Failed"),
                            downloads::State::Unclear => Some("May have failed"),
                        };
                        (download.name(), download.path.to_string_lossy().into_owned(), note, waiting)
                    })
                    .collect();
                let items = downloads.iter().filter(|(name, path, ..)| search.matches(name, path));
                items
                    .map(|(title, url, note, waiting)| {
                        PanelItem { title, url, time: None, note: *note, waiting: *waiting }
                    })
                    .collect()
            }
            Some(Panel::AdBlocking) => {
                allowed_sites = self.factory.blocker.allowed_sites();
                let sites = allowed_sites.iter().filter(|site| search.matches(site, ""));
                sites
                    .map(|site| PanelItem { title: site, url: site, time: None, note: None, waiting: false })
                    .collect()
            }
            Some(Panel::Settings) | None => return Ok(()),
        };
        self.call_shell("showItems", &items)
    }

    /// Adds the page on screen to the history, or corrects its title there. `loaded` tells whether the page
    /// has just been loaded.
    fn record_visit(&mut self, index: usize, loaded: bool) {
        let tab = &mut self.tabs[index];
        if self.private || tab.failed.as_ref() == Some(&tab.url) {
            return;
        }
        let Some(url) = tab.lasting_url().map(Cow::into_owned) else { return };
        // The user may have removed the page from the history before loading it again.
        let saved = if tab.visited == url && !(loaded && !self.history.contains(&url)) {
            self.history.set_title(&url, &tab.title)
        } else {
            let saved = self.history.visit(&url, &tab.title);
            tab.visited = url;
            saved
        };
        if let Err(error) = saved {
            eprintln!("ferrium: cannot save the history: {error}");
        }
    }

    fn change_history(
        &mut self,
        change: impl FnOnce(&mut History) -> std::io::Result<()>,
    ) -> wry::Result<()> {
        match change(&mut self.history) {
            Ok(()) => Ok(()),
            Err(error) => {
                eprintln!("ferrium: cannot change the history: {error}");
                self.call_shell("refreshPanel", &())?;
                self.notify("Could not change the history")
            }
        }
    }

    /// Applies a changed setting of the ad blocker.
    fn change_blocking(&self, saved: std::io::Result<()>) -> wry::Result<()> {
        if let Err(error) = saved {
            eprintln!("ferrium: cannot save the settings of the ad blocker: {error}");
            self.call_shell("refreshPanel", &())?;
            return self.notify("Could not change the ad blocker");
        }
        self.apply_filter();
        self.render()
    }

    /// Brings the ad blocker of every tab up to date.
    fn apply_filter(&self) {
        for tab in &self.tabs {
            if let Some(Page { webview, hooks, .. }) = &tab.page {
                platform::apply_filter(webview, hooks, &self.factory.blocker, tab.address());
            }
        }
    }

    /// Does what has to happen from time to time. Returns when to call this again.
    fn update(&mut self) -> Instant {
        // A list that another window has removed must not be downloaded again.
        if (Instant::now() >= self.next_settings_check || self.factory.blocker.is_due())
            && let Err(error) = self.reload_settings()
        {
            eprintln!("ferrium: {error}");
        }
        let mut next = self.update_blocker().min(self.next_settings_check);
        match self.placement_due {
            Some(due) if due <= Instant::now() => self.save_placement(),
            Some(due) => next = next.min(due),
            None => {}
        }
        match self.titles_due {
            Some(due) if due <= Instant::now() => {
                if let Err(error) = self.show_titles() {
                    eprintln!("ferrium: {error}");
                }
            }
            Some(due) => next = next.min(due),
            None => {}
        }
        match self.fullscreen_note {
            Some(due) if due <= Instant::now() => {
                if let Err(error) = self.note_fullscreen(None).and_then(|()| self.apply_fullscreen()) {
                    eprintln!("ferrium: {error}");
                }
            }
            Some(due) => next = next.min(due),
            None => {}
        }
        if self.checks_version() {
            let (next_check, checked) = self.latest.update();
            next = next.min(next_check);
            if checked && let Err(error) = self.render() {
                eprintln!("ferrium: {error}");
            }
        }
        match self.update_picker() {
            Ok(picker) => picker.map_or(next, |picker| picker.min(next)),
            Err(error) => {
                eprintln!("ferrium: {error}");
                self.picker = None;
                next
            }
        }
    }

    fn show_titles(&mut self) -> wry::Result<()> {
        self.titles_due = None;
        for index in 0..self.tabs.len() {
            // Sites that change the page without loading a new one give it a new title. Those that only keep the
            // address up to date, such as maps, would flood the history.
            if std::mem::take(&mut self.tabs[index].title_changed) && !self.tabs[index].loading {
                self.record_visit(index, false);
            }
        }
        self.render()
    }

    /// Takes over the settings and bookmarks that another window has changed.
    fn reload_settings(&mut self) -> wry::Result<()> {
        self.next_settings_check = Instant::now() + SETTINGS_CHECK;
        let before = self.settings.get();
        self.settings.reload();
        let settings = self.settings.get();
        let bookmarks_changed = self.bookmarks.reload().unwrap_or_else(|error| {
            eprintln!("ferrium: cannot read the bookmarks: {error}");
            false
        });
        if bookmarks_changed || settings.search != before.search {
            self.fill_start_pages()?;
        }
        if bookmarks_changed || settings.bookmarks_bar != before.bookmarks_bar {
            self.fill_bookmarks_bar()?;
        }
        if bookmarks_changed && self.panel == Some(Panel::Bookmarks) {
            self.call_shell("refreshPanel", &())?;
        }
        let zoom_changed = self.zoom_levels.reload();
        if zoom_changed {
            self.tabs.iter().try_for_each(|tab| self.apply_zoom(tab))?;
        }
        let blocker_changed = self.factory.blocker.reload();
        if blocker_changed {
            self.apply_filter();
            if self.panel == Some(Panel::AdBlocking) {
                self.show_blocker_settings()?;
                self.call_shell("refreshPanel", &())?;
            }
        }
        let changed = bookmarks_changed || blocker_changed || zoom_changed || settings != before;
        if changed { self.render() } else { Ok(()) }
    }

    /// A private window leaves this to the others.
    fn checks_version(&self) -> bool {
        self.settings.get().check_version && !self.private
    }

    /// Keeps the filter lists up to date. Returns when to call this again.
    fn update_blocker(&self) -> Instant {
        let TabFactory { blocker, proxy, .. } = &*self.factory;
        let (next, list) = blocker.update();
        if let Some(list) = list {
            platform::install_list(blocker, list, proxy);
            // WebKit still has to compile the list, but its scripts are ready.
            self.apply_filter();
            if self.panel == Some(Panel::AdBlocking)
                && let Err(error) = self.show_blocker_settings()
            {
                eprintln!("ferrium: {error}");
            }
        }
        next
    }

    /// Also brings the start pages up to date.
    fn change_bookmarks(
        &mut self,
        change: impl FnOnce(&mut Bookmarks) -> std::io::Result<()>,
    ) -> wry::Result<()> {
        if let Err(error) = change(&mut self.bookmarks) {
            eprintln!("ferrium: cannot save the bookmarks: {error}");
            self.call_shell("refreshPanel", &())?;
            return self.notify("Could not save the bookmarks");
        }
        self.fill_start_pages()?;
        self.fill_bookmarks_bar()?;
        self.render()
    }

    /// Shows or hides the bookmarks bar, as the settings say.
    fn fill_bookmarks_bar(&self) -> wry::Result<()> {
        let list = self.bookmarks.list();
        let shown = self.settings.get().bookmarks_bar.then(|| &list[..list.len().min(MAX_BAR_BOOKMARKS)]);
        self.call_shell("showBookmarksBar", &shown)?;
        self.layout()
    }

    /// Shows the settings as they were if the change cannot be saved.
    fn change_settings(&mut self, change: impl FnOnce(&mut Settings)) -> wry::Result<()> {
        if let Err(error) = self.settings.change(change) {
            eprintln!("ferrium: cannot save the settings: {error}");
            self.show_settings()?;
            self.notify("Could not save the settings")?;
        }
        Ok(())
    }

    /// Also brings the start pages up to date.
    fn set_search_engine(&mut self, engine: SearchEngine) -> wry::Result<()> {
        self.change_settings(|settings| settings.search = engine)?;
        self.fill_start_pages()
    }

    fn import_bookmarks(&mut self, new: Vec<Bookmark>) -> wry::Result<()> {
        let mut imported = None;
        self.change_bookmarks(|bookmarks| {
            imported = Some(bookmarks.import(new)?);
            Ok(())
        })?;
        let Some((usable, added)) = imported else { return Ok(()) };
        self.call_shell("refreshPanel", &())?;
        self.notify(&match (usable, added) {
            (0, _) => "This file has no bookmarks that Ferrium can open".to_owned(),
            (_, 0) => "You already have these bookmarks".to_owned(),
            (_, 1) => "Added 1 bookmark".to_owned(),
            _ => format!("Added {added} bookmarks"),
        })
    }

    fn export_bookmarks(&mut self) -> wry::Result<()> {
        // Rather no file than one without the bookmarks from another window.
        let current = self.bookmarks.reload();
        let save = |folder: std::path::PathBuf| {
            std::fs::create_dir_all(&folder)?;
            let file = profile::write_new(&folder.join("Ferrium bookmarks.html"), self.bookmarks.to_html().as_bytes())?;
            Ok::<_, std::io::Error>(file.file_name().unwrap_or_default().to_string_lossy().into_owned())
        };
        let folder = platform::downloads_dir().ok_or_else(|| std::io::Error::other("there is no folder"));
        match current.and(folder).and_then(save) {
            Ok(name) => self.notify(&format!("Saved \"{name}\" in your downloads")),
            Err(error) => {
                eprintln!("ferrium: cannot export the bookmarks: {error}");
                self.notify("Could not save the bookmarks")
            }
        }
    }

    fn fill_start_pages(&self) -> wry::Result<()> {
        self.tabs.iter().try_for_each(|tab| self.fill_start_page(tab))
    }

    /// Lists the bookmarks and sets the search engine if the tab shows the start page.
    fn fill_start_page(&self, tab: &Tab) -> wry::Result<()> {
        match &tab.page {
            Some(Page { webview, .. }) if tab.url == START => {
                let engine = self.settings.get().search;
                webview.evaluate_script(&start::script(self.bookmarks.list(), engine, self.private))
            }
            _ => Ok(()),
        }
    }

    fn notify(&self, message: &str) -> wry::Result<()> {
        self.call_shell("notify", message)
    }

    /// Calls a function of the shell page, once that has loaded.
    fn call_shell(&self, function: &str, value: &(impl Serialize + ?Sized)) -> wry::Result<()> {
        let value = serde_json::to_string(value).expect("values for the shell are serializable");
        self.factory.shell.evaluate_script(&format!("window.{function}?.({value})"))
    }

    fn position(&self, id: TabId) -> Option<usize> {
        self.tabs.iter().position(|tab| tab.id == id)
    }

    /// Handles an event. Returns `false` when the browser should exit.
    fn handle(&mut self, event: UserEvent) -> wry::Result<bool> {
        match event {
            UserEvent::Command(command) => return self.run(command),
            UserEvent::Changed(id) => {
                if let Some(index) = self.position(id) {
                    let tab = &mut self.tabs[index];
                    tab.update_url();
                    tab.pending = None;
                    #[cfg(windows)]
                    if self.tabs[index].loading {
                        self.apply_zoom(&self.tabs[index])?;
                    }
                    if index == self.active {
                        self.render()?;
                    }
                }
            }
            UserEvent::Title(id, title) => {
                if let Some(index) = self.position(id) {
                    let tab = &mut self.tabs[index];
                    tab.title = title.chars().take(MAX_TITLE).collect();
                    tab.title_changed = true;
                    self.titles_due.get_or_insert_with(|| Instant::now() + TITLE_REST);
                }
            }
            UserEvent::Loading(id, loading) => {
                if let Some(index) = self.position(id) {
                    let tab = &mut self.tabs[index];
                    tab.loading = loading;
                    if !loading {
                        tab.pending = None;
                        #[cfg(not(windows))]
                        {
                            tab.update_url();
                            if let Some(Page { webview, hooks }) = &tab.page {
                                platform::restore_filter(webview, hooks, &self.factory.blocker, &tab.url);
                            }
                        }
                        // WebView2 may have gone back to the size of the page before.
                        #[cfg(windows)]
                        self.apply_zoom(&self.tabs[index])?;
                        self.record_visit(index, true);
                        self.fill_start_page(&self.tabs[index])?;
                    }
                    self.render()?;
                }
            }
            UserEvent::Playing(id, playing) => {
                if let Some(index) = self.position(id) {
                    self.tabs[index].playing = playing;
                    self.render()?;
                }
            }
            #[cfg(windows)]
            UserEvent::Zoomed(id) => {
                if let Some(index) = self.position(id)
                    && let Tab { url, loading, page: Some(page), .. } = &self.tabs[index]
                {
                    // A fast mouse wheel may have gone on since this event.
                    let zoom = platform::zoom(&page.webview)?;
                    let is = |other: f64| (other - zoom).abs() < 0.001;
                    // For the next page, WebView2 goes back to the size that Ferrium has set.
                    let is_reset = *loading && is(page.zoom.get());
                    if !is_reset && !is(self.zoom_levels.get(url)) {
                        let url = url.clone();
                        self.set_zoom(&url, zoom)?;
                    }
                }
            }
            UserEvent::Failed(id, url) => {
                if let Some(index) = self.position(id) {
                    self.tabs[index].failed = Some(url);
                }
            }
            #[cfg(not(windows))]
            UserEvent::AddressReported(id) => {
                if let Some(index) = self.position(id) {
                    let tab = &mut self.tabs[index];
                    tab.update_url();
                    let reported = tab.webview().url().ok();
                    // A new tab has no page yet that could pose as the next one.
                    if !tab.url.is_empty() {
                        tab.pending.take_if(|pending| Some(&*pending) != reported.as_ref());
                    }
                    self.render()?;
                }
            }
            #[cfg(not(windows))]
            UserEvent::Committed(id, url) => {
                if let Some(index) = self.position(id) {
                    let tab = &mut self.tabs[index];
                    tab.url = start::recognize(url);
                    tab.pending = None;
                    // The error itself arrives as a page at the address that failed.
                    tab.failed.take_if(|failed| *failed != tab.url);
                    self.apply_zoom(&self.tabs[index])?;
                    self.render()?;
                }
            }
            #[cfg(not(windows))]
            UserEvent::Found(id, matches, text) => {
                if self.tabs[self.active].id == id {
                    self.call_shell("showMatches", &(matches, text))?;
                }
            }
            #[cfg(not(windows))]
            UserEvent::FilterChanged { failed } => {
                self.apply_filter();
                if failed {
                    self.notify("WebKit cannot use the new filter rules")?;
                }
            }
            #[cfg(not(target_os = "linux"))]
            UserEvent::Blocked(id) => {
                if self.tabs[self.active].id == id {
                    self.render()?;
                }
            }
            #[cfg(windows)]
            UserEvent::Navigating(id, url) => {
                if let Some(index) = self.position(id) {
                    let tab = &mut self.tabs[index];
                    tab.loading = true;
                    tab.failed = None;
                    tab.pending.take_if(|pending| *pending != url);
                    self.render()?;
                }
            }
            #[cfg(not(target_os = "macos"))]
            UserEvent::Fullscreen(id, fullscreen) => {
                if self.tabs[self.active].id == id {
                    self.page_fullscreen = fullscreen;
                    self.note_fullscreen(fullscreen.then_some(id))?;
                    self.apply_fullscreen()?;
                }
            }
            UserEvent::Closed(id) => {
                if let Some(index) = self.position(id) {
                    return self.close(index);
                }
            }
            UserEvent::ShellCrashed => {
                let (count, last) = self.shell_crashes;
                let count = if last.elapsed() < SHELL_CRASH_REST { count + 1 } else { 1 };
                self.shell_crashes = (count, Instant::now());
                if count == MAX_SHELL_CRASHES {
                    platform::show_error("The toolbar keeps crashing, so Ferrium has to close.");
                    return Ok(false);
                }
                self.factory.shell.load_html(SHELL_PAGE)?;
                self.suggestions_height = 0.0;
                self.hide_panel()?;
                self.layout()?;
            }
            #[cfg(windows)]
            UserEvent::EngineCrashed => {
                // Another window may have changed this.
                self.settings.reload();
                let restores_all = self.settings.get().restore_tabs;
                let is_restored = |tab: &Tab| self.session.is_some() && (restores_all || tab.pinned);
                let tabs = self.tabs.iter().filter(|tab| !is_restored(tab)).filter_map(Tab::save);
                self.reopen =
                    Some(tabs.map(|tab| tab.url).filter(|url| !url.is_empty()).collect());
                return Ok(false);
            }
            UserEvent::DownloadStarted(url, path) => {
                let name = path.file_name().unwrap_or_default().to_string_lossy().into_owned();
                self.downloads.start(url, path);
                self.refresh_downloads()?;
                self.notify(&format!("Downloading {name}"))?;
            }
            UserEvent::Downloaded { url, path, success } => {
                let name = self.downloads.finish(&url, path.as_deref(), success);
                #[cfg(windows)]
                {
                    self.keep_requests.retain(|request| Some(&request.path) != path.as_ref());
                    self.closed_pages.retain(|page| {
                        let mut running = page.hooks.downloads.borrow_mut();
                        running.retain(|(_, file)| Some(file) != path.as_ref());
                        !running.is_empty()
                    });
                    // Both the page and its file may tell, or the user has removed the download from the list.
                    if name.is_none() {
                        return Ok(true);
                    }
                }
                self.refresh_downloads()?;
                self.notify(&match name {
                    _ if !success => "Download failed".to_owned(),
                    Some(name) => format!("Downloaded {name}"),
                    None => "Downloaded file".to_owned(),
                })?;
            }
            #[cfg(windows)]
            UserEvent::AskToKeep(request) => {
                if !self.downloads.list().any(|download| download.path == request.path) {
                    // The user has just chosen to save this file.
                    request.keep()?;
                    return Ok(true);
                }
                self.keep_requests.push(request);
                if self.panel == Some(Panel::Downloads) {
                    self.refresh_downloads()?;
                } else if !self.is_fullscreen() {
                    self.show_panel(Panel::Downloads)?;
                }
            }
            #[cfg(not(target_os = "macos"))]
            UserEvent::HandedOver => {
                if let Some(folder) = platform::profile_dir() {
                    self.open_from_others(handover::receive(&folder))?;
                }
            }
            #[cfg(windows)]
            UserEvent::NewWindow(request) => {
                let tab = self.factory.build(None, None)?;
                let page = tab.page.as_ref().expect("a built tab has its page");
                let opened = request.open(&page.webview, &page.hooks);
                self.add(tab)?;
                opened?;
            }
            #[cfg(not(windows))]
            UserEvent::Opened(tab) => self.add(*tab)?,
        }
        Ok(true)
    }

    fn run(&mut self, command: Command) -> wry::Result<bool> {
        // These act on the page, so show it.
        if matches!(
            command,
            Command::Navigate(_)
                | Command::Back
                | Command::Forward
                | Command::Reload
                | Command::ReloadWithoutCache
                | Command::Print
                | Command::PickElement
                | Command::ToggleFullscreen
        ) {
            self.hide_panel()?;
        }
        if matches!(command, Command::Navigate(_) | Command::Reload | Command::ReloadWithoutCache) {
            self.tabs[self.active].failed = None;
        }
        if command == Command::Ready && self.fullscreen_note.is_some() {
            // The toolbar crashed while it showed the note.
            self.note_fullscreen(Some(self.tabs[self.active].id))?;
        }
        if command == Command::Ready {
            self.fill_bookmarks_bar()?;
        }
        let count = self.tabs.len();
        let page = self.tabs[self.active].webview();
        match command {
            Command::Ready => match self.panel {
                // Opened while the toolbar was loading, which may have missed its content.
                Some(panel) => self.show_panel(panel)?,
                None => {
                    self.render()?;
                    if self.shell_focused.get() {
                        self.focus_webview(&self.factory.shell)?;
                        self.call_shell("startTyping", &())?;
                    }
                }
            },
            Command::NewTab => {
                self.open_tab(Some(START))?;
                self.focus_address()?;
            }
            Command::NewPrivateWindow => {
                if let Err(error) = open_private_window() {
                    eprintln!("ferrium: cannot open a private window: {error}");
                    self.notify("Could not open a private window")?;
                }
            }
            Command::SelectTab(id) => {
                if let Some(index) = self.position(id) {
                    self.select(index)?;
                }
            }
            Command::SwitchToTab(id) => {
                if let Some(index) = self.position(id) {
                    let left = self.tabs[self.active].id;
                    let is_new = self.is_new_tab()?;
                    self.select(index)?;
                    if let Some(index) = self.position(left).filter(|_| is_new && left != id) {
                        self.close(index)?;
                    }
                }
            }
            Command::SelectTabAt(index) => self.select(index)?,
            Command::SelectLastTab => self.select(count - 1)?,
            Command::NextTab => self.select((self.active + 1) % count)?,
            Command::PreviousTab => self.select((self.active + count - 1) % count)?,
            Command::MoveTab { id, index } => {
                if let Some(from) = self.position(id) {
                    self.move_tab(from, index)?;
                }
            }
            Command::MoveActiveTab { backwards } => {
                let to = if backwards { self.active.saturating_sub(1) } else { self.active + 1 };
                self.move_tab(self.active, to)?;
            }
            Command::ToggleMute(id) => {
                if let Some(index) = id.map_or(Some(self.active), |id| self.position(id))
                    && let Tab { page: Some(page), muted, .. } = &mut self.tabs[index]
                {
                    if platform::set_muted(&page.webview, !*muted).is_err() {
                        self.notify("Tabs cannot be muted with this version of the web engine")?;
                    } else {
                        *muted = !*muted;
                        self.render()?;
                    }
                }
            }
            Command::CloseTab(id) => {
                if let Some(index) = self.position(id) {
                    return self.close_for_user(index);
                }
            }
            Command::CloseActiveTab => return self.close_for_user(self.active),
            Command::ReopenTab => {
                if let Some(ClosedTab { index, tab }) = self.closed_tabs.pop() {
                    let index = self.allowed_place(index, tab.pinned);
                    self.tabs.insert(index, self.factory.restore(&tab));
                    if index <= self.active {
                        self.active += 1;
                    }
                    self.select(index)?;
                }
            }
            Command::DuplicateTab(id) => {
                if let Some(index) = id.map_or(Some(self.active), |id| self.position(id))
                    && let Some(tab) = self.tabs[index].save()
                {
                    let copy = self.allowed_place(index + 1, false);
                    self.tabs.insert(copy, self.factory.restore(&SavedTab { pinned: false, ..tab }));
                    if copy <= self.active {
                        self.active += 1;
                    }
                    self.select(copy)?;
                }
            }
            Command::TogglePin(id) => {
                if let Some(index) = self.position(id) {
                    self.toggle_pin(index)?;
                }
            }
            Command::CloseOtherTabs(id) => self.close_others(id, false)?,
            Command::CloseTabsToRight(id) => self.close_others(id, true)?,
            Command::ShowTabMenu(id) => {
                if let Some(index) = self.position(id) {
                    self.show_tab_menu(index);
                }
            }
            Command::Navigate(input) => {
                if let Some(url) = address::resolve(&input, self.settings.get().search) {
                    page.load_url(&url)?;
                    self.tabs[self.active].pending = Some(url);
                    self.focus_page()?;
                    self.render()?;
                }
            }
            Command::Back => page.go_back()?,
            Command::Forward => page.go_forward()?,
            Command::Reload => page.reload()?,
            Command::ReloadWithoutCache => {
                let tab = &self.tabs[self.active];
                if let Some(Page { webview, hooks, .. }) = &tab.page {
                    platform::reload_without_cache(webview, hooks, &tab.url)?;
                }
            }
            Command::Stop => platform::stop(page)?,
            Command::Print => page.print()?,
            Command::ZoomIn => self.zoom(zoom::larger)?,
            Command::ZoomOut => self.zoom(zoom::smaller)?,
            Command::ZoomReset => self.zoom(|_| 1.0)?,
            Command::FocusAddress => {
                self.show_shell()?;
                self.focus_address()?;
            }
            Command::ToggleFullscreen => {
                self.fullscreen = !self.is_fullscreen();
                self.page_fullscreen = false;
                self.note_fullscreen(None)?;
                self.apply_fullscreen()?;
            }
            Command::ToggleBookmark => {
                let tab = &self.tabs[self.active];
                if let Some(url) = tab.lasting_url().map(Cow::into_owned) {
                    if self.bookmarks.contains(&url) {
                        self.change_bookmarks(|bookmarks| bookmarks.remove(&url))?;
                    } else {
                        let title = if tab.title.is_empty() { &url } else { &tab.title }.clone();
                        self.change_bookmarks(|bookmarks| bookmarks.add(Bookmark { title, url }))?;
                    }
                    self.call_shell("refreshPanel", &())?;
                }
            }
            Command::TogglePanel(panel) if self.panel == Some(panel) => self.hide_panel()?,
            Command::TogglePanel(panel) => self.show_panel(panel)?,
            Command::HidePanel => self.hide_panel()?,
            Command::SearchPanel(query) => self.fill_panel(&query)?,
            Command::RemoveItem(url) => match self.panel {
                Some(Panel::Bookmarks) => self.change_bookmarks(|bookmarks| bookmarks.remove(&url))?,
                Some(Panel::History) => self.change_history(|history| history.remove(&url))?,
                Some(Panel::AdBlocking) => self.change_blocking(self.factory.blocker.remove_site(&url))?,
                Some(Panel::Downloads) => {
                    self.downloads.remove(url.as_ref());
                    // Without an answer, the file goes.
                    #[cfg(windows)]
                    self.keep_requests.retain(|request| request.path != std::path::Path::new(&url));
                }
                Some(Panel::Settings) | None => {}
            },
            Command::RenameBookmark { url, title } => {
                self.change_bookmarks(|bookmarks| bookmarks.rename(&url, &title))?;
                self.call_shell("refreshPanel", &())?;
            }
            #[cfg(windows)]
            Command::KeepDownload(path) => {
                if let Some(index) = self.keep_requests.iter().position(|request| request.path == path) {
                    self.keep_requests.remove(index).keep()?;
                    self.refresh_downloads()?;
                }
            }
            Command::ShowDownload(path) => {
                if !path.exists() {
                    self.notify("This file is not there anymore")?;
                } else if let Err(error) = platform::show_in_folder(&path) {
                    eprintln!("ferrium: cannot show {}: {error}", path.display());
                    self.notify("Could not show the file")?;
                }
            }
            Command::BecomeDefaultBrowser => match platform::become_default_browser() {
                Ok(message) => self.notify(message)?,
                Err(error) => {
                    eprintln!("ferrium: cannot become the default browser: {error}");
                    self.notify("Could not make Ferrium the default browser")?;
                }
            },
            Command::ToggleBlocking => {
                let blocker = &self.factory.blocker;
                if let Some(url) = self.tabs[self.active].lasting_url() {
                    let active = blocker.is_active_on(&url);
                    let url = url.into_owned();
                    self.change_blocking(if active { blocker.allow(&url) } else { blocker.disallow(&url) })?;
                    // The notice in place of a blocked page counts as failed, but the page may load now.
                    self.tabs[self.active].failed = None;
                    // Ads that are in the cache already would stay.
                    if let Some(Page { webview, hooks, .. }) = &self.tabs[self.active].page {
                        platform::reload_without_cache(webview, hooks, &url)?;
                    }
                    self.call_shell("refreshPanel", &())?;
                }
            }
            Command::EnableBlocking(enabled) => {
                self.change_blocking(self.factory.blocker.enable(enabled))?;
            }
            Command::SetRules(rules) => {
                let saved = self.factory.blocker.set_rules(rules);
                let done = saved.is_ok();
                self.change_blocking(saved)?;
                if done {
                    self.call_shell("rulesSaved", &())?;
                    self.show_blocker_settings()?;
                    self.notify("Rules saved")?;
                }
            }
            Command::AddList(address) => match self.factory.blocker.add_list(&address) {
                Ok(false) => self.notify("A list needs an address that starts with https://")?,
                saved => {
                    self.change_blocking(saved.map(|_| ()))?;
                    self.show_blocker_settings()?;
                }
            },
            Command::RemoveList(url) => {
                self.change_blocking(self.factory.blocker.remove_list(&url))?;
                self.show_blocker_settings()?;
            }
            Command::PickElement => self.toggle_picker()?,
            Command::SetSearchEngine(engine) => self.set_search_engine(engine)?,
            Command::ImportBookmarks(bookmarks) => self.import_bookmarks(bookmarks)?,
            Command::ExportBookmarks => self.export_bookmarks()?,
            Command::CheckVersion(check) => {
                self.change_settings(|settings| settings.check_version = check)?;
                self.render()?;
            }
            Command::RestoreTabs(restore) => {
                self.change_settings(|settings| settings.restore_tabs = restore)?;
            }
            Command::ShowBookmarksBar(show) => {
                self.change_settings(|settings| settings.bookmarks_bar = show)?;
                self.fill_bookmarks_bar()?;
            }
            Command::ToggleBookmarksBar => {
                let show = !self.settings.get().bookmarks_bar;
                self.change_settings(|settings| settings.bookmarks_bar = show)?;
                self.fill_bookmarks_bar()?;
                if self.panel == Some(Panel::Settings) {
                    self.show_settings()?;
                }
            }
            Command::ShowNewVersion => self.open_tab(Some(version::DOWNLOAD_PAGE))?,
            Command::ClearHistory { hours: Some(hours) } => {
                self.change_history(|history| history.clear_last(hours))?;
                self.call_shell("refreshPanel", &())?;
            }
            Command::ClearHistory { hours: None } => {
                self.change_history(History::clear)?;
                if let Err(error) = self.zoom_levels.clear() {
                    eprintln!("ferrium: cannot delete the zoom levels: {error}");
                    self.notify("Could not delete the sizes of sites")?;
                }
                self.tabs.iter().try_for_each(|tab| self.apply_zoom(tab))?;
                self.render()?;
                self.call_shell("refreshPanel", &())?;
            }
            Command::ClearSiteData => match platform::clear_site_data(page) {
                Ok(()) => self.notify("Deleting cookies and site data")?,
                Err(error) => {
                    eprintln!("ferrium: cannot delete the data of websites: {error}");
                    self.notify("Could not delete the cookies and site data")?;
                }
            },
            Command::Suggest(input) => {
                let others = self.tabs.iter().enumerate().filter(|(index, _)| *index != self.active);
                let (ids, open): (Vec<TabId>, Vec<Bookmark>) = others
                    .filter_map(|(_, tab)| Some((tab.id, tab.save()?)))
                    .filter(|(_, tab)| !tab.url.is_empty())
                    .map(|(id, SavedTab { url, title, .. })| (id, Bookmark { title, url }))
                    .unzip();
                let pages = self.history.suggest(&input, self.bookmarks.list().iter().chain(&open));
                let suggested = |page: Bookmark| match history::find_tab(&input, &page.url, &open) {
                    Some(index) => SuggestedPage { page: open[index].clone(), tab: Some(ids[index]) },
                    None => SuggestedPage { page, tab: None },
                };
                let pages = pages.into_iter().map(suggested).collect();
                self.call_shell("suggest", &Suggestions { input, pages })?;
            }
            Command::ResizeSuggestions(height) => {
                self.suggestions_height = height;
                self.layout()?;
            }
            #[cfg(not(windows))]
            Command::ShowFind => {
                self.hide_panel()?;
                self.show_shell()?;
                self.shell_focused.set(true);
                self.focus_webview(&self.factory.shell)?;
                self.call_shell("showFind", &())?;
            }
            #[cfg(not(windows))]
            Command::Find(query) => {
                let Tab { id, .. } = self.tabs[self.active];
                platform::find(page, id, &self.factory.proxy, &query);
            }
            #[cfg(not(windows))]
            Command::FindAgain { backwards } => self.call_shell("findAgain", &backwards)?,
            #[cfg(not(windows))]
            Command::StopFind => {
                platform::stop_find(page);
                self.focus_page()?;
            }
            Command::OpenInNewTab(input) => {
                if let Some(url) = address::resolve(&input, self.settings.get().search) {
                    self.open_tab(Some(&url))?;
                }
            }
        }
        Ok(true)
    }

    fn refresh_downloads(&self) -> wry::Result<()> {
        if self.panel == Some(Panel::Downloads) { self.call_shell("refreshPanel", &()) } else { Ok(()) }
    }

    /// Changes the size of the pages of the site in the active tab.
    fn zoom(&mut self, change: impl Fn(f64) -> f64) -> wry::Result<()> {
        let url = self.tabs[self.active].url.clone();
        self.set_zoom(&url, change(self.zoom_levels.get(&url)))
    }

    /// Changes the size of the pages of a site. This includes the tab where the user turned the mouse wheel:
    /// WebView2 would otherwise go back to the size before when that loads another page.
    fn set_zoom(&mut self, url: &str, zoom: f64) -> wry::Result<()> {
        if let Err(error) = self.zoom_levels.set(url, zoom) {
            eprintln!("ferrium: cannot save the zoom level: {error}");
            self.notify("Could not save the size of this site")?;
        }
        for tab in &self.tabs {
            if zoom::same_site(&tab.url, url) {
                self.apply_zoom(tab)?;
            }
        }
        self.render()
    }

    /// Gives a tab the size that the user has chosen for the site on screen.
    fn apply_zoom(&self, tab: &Tab) -> wry::Result<()> {
        let Some(page) = &tab.page else { return Ok(()) };
        let zoom = self.zoom_levels.get(&tab.url);
        #[cfg(windows)]
        page.zoom.set(zoom);
        page.webview.zoom(zoom)
    }

    fn focus_page(&self) -> wry::Result<()> {
        self.shell_focused.set(false);
        self.focus_webview(self.tabs[self.active].webview())
    }

    fn focus_address(&self) -> wry::Result<()> {
        self.shell_focused.set(true);
        self.focus_webview(&self.factory.shell)?;
        // The page may still be loading; it asks again through `Command::Ready`.
        self.factory.shell.evaluate_script("window.focusAddress?.()")
    }

    fn focus_webview(&self, webview: &WebView) -> wry::Result<()> {
        // WebView2 refuses focus while minimized; it is restored when the window is activated.
        if self.factory.window.is_minimized() { Ok(()) } else { webview.focus() }
    }

    fn is_fullscreen(&self) -> bool {
        self.fullscreen || self.page_fullscreen
    }

    /// Mac users expect the toolbar in fullscreen; WebKit shows fullscreen videos in a window of
    /// their own there.
    fn shell_visible(&self) -> bool {
        cfg!(target_os = "macos") || !self.is_fullscreen()
    }

    /// Leaves fullscreen if it hides the toolbar.
    fn show_shell(&mut self) -> wry::Result<()> {
        if self.shell_visible() {
            return Ok(());
        }
        self.fullscreen = false;
        self.page_fullscreen = false;
        self.note_fullscreen(None)?;
        self.apply_fullscreen()
    }

    /// Tells which site has gone fullscreen, as it could draw a toolbar of its own with another address. Without
    /// a tab, the note goes.
    fn note_fullscreen(&mut self, tab: Option<TabId>) -> wry::Result<()> {
        let tab = tab.and_then(|id| self.position(id)).map(|index| &self.tabs[index]);
        let page = tab.and_then(|tab| url::Url::parse(&tab.url).ok());
        let site = tab.map(|_| page.as_ref().and_then(|page| page.host_str()).unwrap_or("This page"));
        self.call_shell("noteFullscreen", &site)?;
        self.fullscreen_note = tab.map(|_| Instant::now() + FULLSCREEN_NOTE);
        Ok(())
    }

    fn layout(&self) -> wry::Result<()> {
        let TabFactory { window, shell, .. } = &*self.factory;
        if window.is_minimized() {
            return Ok(());
        }
        let page = self.tabs[self.active].webview();
        let bar = if self.settings.get().bookmarks_bar { BOOKMARKS_BAR_HEIGHT } else { 0.0 };
        let toolbar = SHELL_HEIGHT + bar;
        // Without a height, the toolbar fills the window.
        let height = match self.fullscreen_note {
            Some(_) => Some(FULLSCREEN_NOTE_HEIGHT),
            None => self.panel.is_none().then_some(toolbar + self.suggestions_height),
        };
        platform::layout(window, shell, page, self.shell_visible().then_some(toolbar), height)
    }

    fn apply_fullscreen(&self) -> wry::Result<()> {
        let TabFactory { window, shell, .. } = &*self.factory;
        let fullscreen = self.is_fullscreen();
        if window.fullscreen().is_some() != fullscreen {
            window.set_fullscreen(fullscreen.then_some(Fullscreen::Borderless(None)));
        }
        shell.set_visible(self.shell_visible() || self.fullscreen_note.is_some())?;
        self.layout()
    }

    fn render(&self) -> wry::Result<()> {
        let tab = &self.tabs[self.active];
        let title = if tab.title.is_empty() { "New tab" } else { &tab.title };
        let name = if self.private { "Private - Ferrium" } else { "Ferrium" };
        self.factory.window.set_title(&format!("{title} - {name}"));

        let zoom = self.zoom_levels.get(&tab.url);
        let blocker = &self.factory.blocker;
        let web_page = tab.lasting_url().filter(|url| url.starts_with("http") && blocker.is_enabled());
        let state = ShellState {
            tabs: self
                .tabs
                .iter()
                .map(|tab| ShellTab {
                    id: tab.id,
                    title: &tab.title,
                    loading: tab.loading,
                    playing: tab.playing,
                    muted: tab.muted,
                    pinned: tab.pinned.then(|| tab.letter()),
                })
                .collect(),
            active: tab.id,
            // The start page leaves the address bar empty.
            url: address::without_password(Some(tab.address()).filter(|url| *url != START).unwrap_or_default()),
            insecure: address::is_insecure(tab.address()),
            can_go_back: tab.webview().can_go_back()?,
            can_go_forward: tab.webview().can_go_forward()?,
            bookmarked: tab.lasting_url().map(|url| self.bookmarks.contains(&url)),
            blocking: web_page.map(|url| blocker.is_active_on(&url)),
            blocking_enabled: blocker.is_enabled(),
            blocked: tab.page.as_ref().and_then(|page| platform::blocked_requests(&page.hooks)),
            panel: self.panel,
            private: self.private,
            new_version: self.latest.newer().filter(|_| self.checks_version()),
            zoom: (!zoom::is_normal(zoom)).then(|| (zoom * 100.0).round() as u32),
        };
        self.call_shell("render", &state)
    }

    fn window_event(&mut self, event: WindowEvent) -> wry::Result<()> {
        if matches!(event, WindowEvent::Focused(true)) {
            self.reload_settings()?;
        }
        if matches!(event, WindowEvent::Resized(_) | WindowEvent::Moved(_)) {
            let now = Instant::now();
            // The user may maximize the window before its place is saved.
            if let Some(place) = self.moves.add(now, self.place()) {
                self.placement.set_place(place);
            }
            self.placement_due = Some(now + PLACEMENT_REST);
        }
        match event {
            WindowEvent::Resized(_) => self.layout(),
            // macOS and GTK return the keyboard to the right webview themselves.
            #[cfg(windows)]
            WindowEvent::Focused(true) if self.shell_focused.get() || self.panel.is_some() => {
                self.focus_webview(&self.factory.shell)
            }
            #[cfg(windows)]
            WindowEvent::Focused(true) => self.focus_page(),
            #[cfg(windows)]
            WindowEvent::Moved(_) => {
                platform::window_moved([&self.factory.shell, self.tabs[self.active].webview()])
            }
            _ => Ok(()),
        }
    }

    #[cfg(target_os = "macos")]
    fn run_menu_commands(&mut self) -> wry::Result<bool> {
        for command in self.factory.host.menu_commands() {
            if !self.run(command)? {
                return Ok(false);
            }
            self.save_session(false);
        }
        Ok(true)
    }
}

/// Whether the window is private, and the addresses to open.
fn arguments() -> (bool, Vec<String>) {
    // Unlike `args`, this accepts file names that are not valid Unicode.
    let arguments = env::args_os().skip(1).map(|arg| arg.to_string_lossy().into_owned());
    let (options, addresses): (Vec<_>, Vec<_>) = arguments.partition(|argument| argument == PRIVATE);
    (!options.is_empty(), addresses)
}

/// Lets a Ferrium that runs already open the addresses. Returns whether it does.
#[cfg(not(target_os = "macos"))]
fn hand_over() -> bool {
    let (private, mut addresses) = arguments();
    addresses.retain(|address| !address.trim().is_empty());
    let Some(folder) = platform::profile_dir() else { return false };
    if private || addresses.is_empty() || !SessionFile::is_in_use(&folder) {
        return false;
    }
    #[cfg(windows)]
    platform::allow_others_to_focus();
    handover::send(&folder, &addresses).unwrap_or_else(|error| {
        eprintln!("ferrium: cannot hand the addresses over: {error}");
        false
    })
}

/// Starts Ferrium once more, as all tabs of a process share their data.
fn open_private_window() -> std::io::Result<()> {
    let mut window = std::process::Command::new(env::current_exe()?).arg(PRIVATE).spawn()?;
    // macOS and Linux keep a process that has ended until someone asks for its result.
    std::thread::spawn(move || window.wait());
    Ok(())
}

/// Asks before it starts Ferrium again, so that repeated crashes cannot go on forever.
#[cfg(windows)]
fn restart(addresses: &[String]) {
    let saved = reopen::Pending::save(&platform::data_dir().unwrap_or_default(), addresses);
    platform::show_error(
        "Microsoft Edge WebView2, which displays the pages, stopped working.\n\n\
         Ferrium will start again and reopen your tabs.",
    );
    let started = saved.and_then(|pending| {
        let mut program = std::process::Command::new(env::current_exe()?);
        let mut new = program.env(reopen::REOPEN, pending.file()).spawn()?;
        pending.wait_for(&mut new);
        Ok(())
    });
    if let Err(error) = started {
        platform::show_error(&format!("Ferrium could not start again.\n\n{error}"));
    }
}

fn main() {
    #[cfg(not(target_os = "macos"))]
    if hand_over() {
        return;
    }
    let event_loop = EventLoopBuilder::<UserEvent>::with_user_event().build();
    #[cfg(windows)]
    let app = platform::retry(|| App::new(&event_loop), |error| &**error);
    #[cfg(not(windows))]
    let app = App::new(&event_loop);
    let mut app = match app {
        Ok(app) => Some(app),
        Err(error) => {
            platform::show_error(&format!(
                "Ferrium could not start.\n\n{error}\n\n{}",
                platform::START_HINT
            ));
            return;
        }
    };

    event_loop.run(move |event, _, control_flow| {
        *control_flow = ControlFlow::Wait;
        let Some(browser) = &mut app else { return };
        let next = browser.update();
        #[cfg(target_os = "linux")]
        platform::wake_at(next);
        *control_flow = ControlFlow::WaitUntil(next);
        let keep_running = match event {
            Event::WindowEvent { event: WindowEvent::CloseRequested, .. } => Ok(false),
            // On macOS, quitting from the menu ends the loop without closing the window.
            Event::LoopDestroyed => Ok(false),
            Event::WindowEvent { event, .. } => browser.window_event(event).map(|()| true),
            Event::UserEvent(event) => {
                let result = browser.handle(event);
                browser.save_session(false);
                result
            }
            #[cfg(target_os = "macos")]
            Event::MainEventsCleared => browser.run_menu_commands(),
            #[cfg(target_os = "macos")]
            Event::Opened { urls } => {
                let result = browser.open_from_others(urls.into_iter().map(String::from));
                browser.save_session(false);
                result.map(|()| true)
            }
            _ => Ok(true),
        };
        match keep_running {
            Ok(true) => {}
            Ok(false) => {
                browser.save_session(true);
                browser.save_placement();
                // The event loop exits the process without dropping its state, and the engines need
                // a clean shutdown to save cookies.
                #[cfg(windows)]
                let (reopen, private) = (browser.reopen.take(), browser.private);
                app = None;
                *control_flow = ControlFlow::Exit;
                #[cfg(windows)]
                match reopen {
                    // Its cookies are gone, and its addresses must not get into a file.
                    Some(_) if private => platform::show_error(
                        "Microsoft Edge WebView2, which displays the pages, stopped working.\n\n\
                         The private window had to close.",
                    ),
                    Some(addresses) => restart(&addresses),
                    None => {}
                }
            }
            Err(error) => eprintln!("ferrium: {error}"),
        }
    });
}

