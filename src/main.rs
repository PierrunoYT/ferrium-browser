// Copyright (C) 2026 PierrunoYT
// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission under GPLv3 section 7: see LICENSE-EXCEPTION.md.

#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

#[cfg(not(any(windows, target_os = "macos", target_os = "linux")))]
compile_error!("Alp supports Windows, macOS and Linux");

mod address;
mod ai;
mod anywhere;
mod app;
mod archive;
mod blocker;
mod bookmarks;
mod boosts;
mod calculator;
mod calendar;
mod capture;
mod cards;
mod command;
mod devices;
mod directives;
#[cfg(windows)]
mod extensions;
mod downloads;
mod engine;
mod factory;
mod handover;
mod history;
mod icons;
mod import;
mod launch;
mod library;
mod linked;
mod links;
mod live;
mod media;
mod naming;
mod notes;
mod placement;
mod platform;
mod profile;
mod quote;
#[cfg(not(windows))]
mod recording;
#[cfg(windows)]
mod reopen;
mod routes;
mod searches;
mod selection;
mod session;
mod settings;
mod share;
mod shell;
mod shortcuts;
mod split;
mod sqlite;
mod sync;
mod start;
mod summaries;
mod tab;
mod text;
mod tint;
mod trackers;
mod undo;
mod update;
mod version;
mod welcome;
mod zoom;

use std::{
    borrow::Cow,
    cell::{Cell, OnceCell, RefCell},
    collections::HashMap,
    rc::Rc,
    time::{Instant, SystemTime, UNIX_EPOCH},
};

#[cfg(not(windows))]
use std::sync::mpsc::{self, Receiver, Sender};

use app::{Moving, Picker, SETTINGS_CHECK};
use archive::{Archive, OpenTabs};
use blocker::Blocker;
use bookmarks::Bookmarks;
#[cfg(not(windows))]
use command::FindQuery;
use command::{Command, Panel};
#[cfg(target_os = "linux")]
use factory::with_downloads;
#[cfg(not(windows))]
use factory::Held;
use factory::{TabFactory, own_page};
use history::Histories;
use icons::Icons;
#[cfg(windows)]
use launch::restart;
use launch::{Kind, Start};
use placement::{Moves, Placement, PlacementFile};
use routes::Routes;
use searches::Searches;
use selection::Selection;
use session::{Folder, FolderId, SavedSplit, Session, SessionFile, Space, SpaceId};
use settings::SettingsFile;
use shell::{Offer, SHELL_PAGE};
use shortcuts::Shortcuts;
use start::START;
use split::{Side, Split};
use tab::{ClosedTab, Page, Tab, TabId};
use tint::Color;
use undo::Steps;
use update::Updater;
use version::LatestVersion;
use zoom::ZoomLevels;
use tao::{
    event::{Event, WindowEvent},
    event_loop::{ControlFlow, EventLoop, EventLoopBuilder},
    window::WindowBuilder,
};
#[cfg(target_os = "linux")]
use wry::WebViewBuilder;
use wry::WebContext;

/// The size of the command bar in logical pixels until its page tells how high it is.
const COMMAND_BAR: (f64, f64) = (640.0, 56.0);
/// Height of the tab strip and toolbar in logical pixels; must match `#strip` and `#bar` in `shell/style.css`.
const SHELL_HEIGHT: f64 = 82.0;
/// The size of a small window for a link in logical pixels.
const SMALL_WINDOW: (f64, f64) = (900.0, 680.0);

/// A line of a menu that the system shows at the mouse.
struct MenuEntry {
    text: Cow<'static, str>,
    enabled: bool,
    command: Command,
}

enum UserEvent {
    Command(Command),
    /// The URL or history of a tab changed.
    Changed(TabId),
    Title(TabId, String),
    /// The icon of the page at this address, as a PNG file.
    Icon(TabId, String, Vec<u8>),
    /// The color that a page names for the toolbar.
    ThemeColor(TabId, Option<Color>),
    Loading(TabId, bool),
    /// A page started or stopped to play sound.
    Playing(TabId, bool),
    /// A page started, paused or stopped to use the camera or microphone.
    #[cfg(not(windows))]
    RecordingChanged(TabId),
    /// The size of a page changed. WebView2 lets the user do that with the mouse wheel, too.
    #[cfg(windows)]
    Zoomed(TabId),
    /// Something to tell the user if this tab is on screen.
    #[cfg(windows)]
    Notice(TabId, &'static str),
    /// An error replaced the page at this address. Arrives before the tab stops loading.
    Failed(TabId, String),
    /// A tab started to load this address.
    #[cfg(windows)]
    Navigating(TabId, String),
    /// The text of a page for a question about it.
    PageRead {
        id: TabId,
        url: String,
        text: String,
        question: String,
    },
    /// The link below the mouse, for a summary of it.
    LinkRested {
        id: TabId,
        answer: String,
    },
    /// What a page says about letting it sleep.
    Rested {
        id: TabId,
        answer: String,
    },
    /// Nothing gets lost with the page of this old tab, so it can go to the archive.
    Unneeded(TabId),
    /// WebView2 has stopped the page of an unused tab.
    #[cfg(windows)]
    Suspended(TabId),
    /// The selected text of the page at this address and what is around it, for a link to it.
    QuoteRead {
        id: TabId,
        url: String,
        answer: String,
    },
    /// WebView2 has given an extension a name of its own, or could not load it.
    #[cfg(windows)]
    ExtensionLoaded(Option<SpaceId>, String, Result<String, String>),
    /// WebView2 has turned the extensions of a profile on or off, or has failed to.
    #[cfg(windows)]
    ExtensionsApplied(Option<SpaceId>, Result<(), String>),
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
    /// The cookies and other data of a site are gone, or an error has kept them.
    SiteDataDeleted(Result<(), String>),
    /// WebKit has loaded the filter lists, or failed to.
    #[cfg(not(windows))]
    FilterChanged {
        failed: bool,
    },
    /// A page entered or left fullscreen. WebKit handles this alone on macOS.
    #[cfg(not(target_os = "macos"))]
    Fullscreen(TabId, bool),
    Closed(TabId),
    /// Another window has opened the page of a tab that moves there.
    Moved,
    /// The user went to a page, which may be one of several on screen.
    #[cfg(not(target_os = "macos"))]
    PageFocused(TabId),
    #[cfg(target_os = "macos")]
    FocusMoved,
    /// The process that draws the toolbar crashed.
    ShellCrashed,
    /// The one that draws the command bar crashed.
    FrontCrashed,
    /// The main process of WebView2 crashed, which closed every webview.
    #[cfg(windows)]
    EngineCrashed,
    /// The download from this address has ended.
    Downloaded { url: String, path: Option<std::path::PathBuf>, success: bool },
    /// A download goes to this file. The tab has the page that it comes from.
    DownloadStarted { url: String, path: std::path::PathBuf, tab: Option<TabId> },
    /// A download could harm the computer, so the user has to decide.
    #[cfg(windows)]
    AskToKeep(platform::KeepRequest),
    Captured(TabId, Result<capture::Picture, String>),
    /// What a page does after an action of the sidebar.
    MediaControlled {
        id: TabId,
        action: media::Action,
        answer: media::Answer,
    },
    /// Another Alp may have handed addresses over.
    HandedOver,
    /// The user has pressed the shortcut that works in all programs.
    AnywherePressed,
    /// No other window of Alp has that shortcut anymore.
    AnywhereFree,
    /// Another window has changed it.
    AnywhereChanged,
    /// A page asks for a popup, which needs a tab.
    #[cfg(windows)]
    NewWindow(platform::PopupRequest),
    /// A page opened a popup, whose tab exists already.
    #[cfg(not(windows))]
    Opened {
        tab: Box<Tab>,
        /// Whether the user only wants to have a look at the page.
        peek: bool,
    },
    /// The user wants to have a look at the page of a link in this tab.
    PeekAt(TabId, String),
    /// The user wants a new tab for a link in this one. WebView2 opens it like a popup.
    #[cfg(not(windows))]
    OpenFrom(TabId, String),
    /// Nobody has used this small window for long, and nothing gets lost with its pages.
    Expired,
    /// The new version is there, and Alp has to close for it.
    UpdateReady,
}

/// A deleted space, and whether its logins are gone.
#[cfg(not(windows))]
type Deletion = (SpaceId, bool);

struct App {
    /// Goes before the window that has the shortcut.
    anywhere: anywhere::Anywhere,
    /// Goes before the pages that ask.
    #[cfg(windows)]
    keep_requests: Vec<platform::KeepRequest>,
    /// `shown_tabs` has the order on screen.
    tabs: Vec<Tab>,
    /// What the current command has closed.
    closed_now: Vec<ClosedTab>,
    /// The last tab, if closing it closes the window.
    closing_tab: Option<TabId>,
    steps: Steps,
    /// There is at least one.
    spaces: Vec<Space>,
    /// The one on screen.
    space: SpaceId,
    folders: Vec<Folder>,
    /// The number of the next folder.
    next_folder: FolderId,
    /// Whether spaces can have their own logins. Only the window that keeps its tabs knows the spaces of the user.
    has_own_logins: bool,
    /// The number of the next space.
    next_space: SpaceId,
    /// Deleted spaces whose logins may still be there.
    deleted_spaces: Vec<SpaceId>,
    /// Tells for a deleted space whether its logins are gone. Windows does that right away.
    #[cfg(not(windows))]
    deletions: (Sender<Deletion>, Receiver<Deletion>),
    /// How many answers are missing there.
    #[cfg(not(windows))]
    deleting: usize,
    /// How often to try again until the next start.
    #[cfg(not(windows))]
    deletion_tries: u32,
    /// Hidden pages that are only there until the web engine has deleted the data of their websites or changed the
    /// extensions, and the space whose own logins these are, if they are.
    clearing: Vec<(Instant, Option<SpaceId>, Page)>,
    /// The tab that was active last in each space.
    last_tabs: HashMap<SpaceId, TabId>,
    /// All tabs that were active, the last one first.
    recent: Vec<TabId>,
    selection: Selection,
    /// Tabs whose sound the user has controlled from the sidebar.
    controlled: Vec<media::Controlled>,
    live: live::Live,
    cards: cards::Cards,
    calendar: calendar::Calendar,
    ai: ai::Ai,
    devices: devices::Devices,
    /// Reads another browser.
    import: Option<import::Import>,
    #[cfg(windows)]
    extensions: extensions::Extensions,
    /// Tabs whose video is in a small window.
    floating: Vec<TabId>,
    /// The recent tabs that the user goes through, the place of the active one, and since when it is that.
    cycle: Option<(Vec<TabId>, usize, Instant)>,
    splits: Vec<Split>,
    /// Where the tab goes for which the command bar is open, if that is for a split.
    splitting: Option<Side>,
    /// Where the mouse is in the window itself, which only sees it between the pages.
    mouse: (f64, f64),
    /// The gap that the user moves, as the place of the tab before it.
    dragged_gap: Option<usize>,
    /// Where the tabs would go that the user drags over the page, and a warning about their logins.
    landing: Option<(platform::Area, &'static str)>,
    /// Whether to forget everything when the window closes, except for what the user keeps on purpose, such as
    /// bookmarks. A private window has its own process.
    private: bool,
    /// Whether this is a small window for a link of another program.
    small: bool,
    /// When this window has opened.
    #[cfg(target_os = "macos")]
    opened_at: Instant,
    /// When the user came to this window or left it last.
    used_at: Instant,
    /// `None` if another running Alp keeps its tabs there, if the profile cannot be written, or if the
    /// window is private.
    session: Option<SessionFile>,
    linked: Option<linked::Link>,
    membership: Option<app::Membership>,
    next_link: Instant,
    /// Only for a window that puts its tabs into the archive when it closes, and has some.
    open_tabs: Option<OpenTabs>,
    /// The tabs that are on their way to another window.
    moving: Vec<Moving>,
    archive: Archive,
    next_archive_check: Instant,
    /// When to ask next whether this small window can close.
    next_expiry_check: Instant,
    next_sleep_check: Instant,
    /// Only the window that keeps its tabs saves this.
    placement_file: PlacementFile,
    placement: Placement,
    moves: Moves,
    /// When to save the placement, after the window has moved or changed its size.
    placement_due: Option<Instant>,
    /// The tabs where the user turns the mouse wheel to change the size, the size it has led to, and when that counts
    /// as over.
    #[cfg(windows)]
    wheel_rests: Vec<(TabId, f64, Instant)>,
    /// When to show the titles that have changed.
    titles_due: Option<Instant>,
    icons: Icons,
    /// When to show the icons that have changed.
    icons_due: Option<Instant>,
    bookmarks: Bookmarks,
    histories: Histories,
    settings: SettingsFile,
    routes: Routes,
    searches: Searches,
    shortcuts: Shortcuts,
    notes: notes::Notes,
    /// When the window closes at the latest, while it waits for the end of a note.
    closing: Option<Instant>,
    zoom_levels: ZoomLevels,
    next_settings_check: Instant,
    latest: LatestVersion,
    updater: Updater,
    summaries: summaries::Summaries,
    downloads: downloads::Downloads,
    naming: naming::Naming,
    /// The pages of closed tabs with running downloads.
    #[cfg(windows)]
    closed_pages: Vec<Page>,
    /// Tells when another Alp hands addresses over. Only the window that keeps its tabs takes them.
    _handover: Option<platform::FolderWatch>,
    /// Covers the page while it is shown.
    panel: Option<Panel>,
    picker: Option<Picker>,
    suggestions_height: f64,
    /// The height of the command bar while it is open.
    command_bar: Option<f64>,
    /// When a click on the toolbar has closed the command bar.
    command_bar_left: Option<Instant>,
    /// Whether the mouse went down on the button for a new tab while the command bar was open.
    new_tab_closes: bool,
    offers: Vec<Offer>,
    /// Whether the user has hidden the sidebar for now.
    sidebar_hidden: bool,
    /// The width of the sidebar while the user changes it.
    dragged_width: Option<f64>,
    factory: Rc<TabFactory>,
    active: usize,
    /// Whether the user put the browser in fullscreen.
    fullscreen: bool,
    /// Whether the active page, such as a video, is in fullscreen.
    page_fullscreen: bool,
    /// When to hide the note that tells which site is in fullscreen.
    fullscreen_note: Option<Instant>,
    /// Whether WebView2 crashed, so that a new process has to open the tabs.
    #[cfg(windows)]
    crashed: bool,
    /// Whether the toolbar has the keyboard, rather than the page.
    shell_focused: Rc<Cell<bool>>,
    /// When Alp itself has given the keyboard to a page.
    focused_at: Cell<Instant>,
    /// The page that has told of the keyboard so soon after that that it may be late, and when to believe it.
    late_focus: Cell<Option<(TabId, Instant)>>,
    /// How many times the toolbar has crashed in a row, and when it did last.
    shell_crashes: (u32, Instant),
}

impl App {
    fn new(event_loop: &EventLoop<UserEvent>, start: &Start) -> Result<Self, Box<dyn std::error::Error>> {
        let (private, small) = (start.kind == Kind::Private, start.kind == Kind::Small);
        let folder = platform::profile_dir().ok_or("the folder for the browser profile is unknown")?;
        #[cfg(target_os = "linux")]
        if let Err(error) = platform::keep_from_others(&folder) {
            eprintln!("alp: other users may read the browser profile: {error}");
        }
        import::delete_left_copies(&folder);
        let blocker = Rc::new(Blocker::open(&folder));
        let session = if start.may_keep_tabs() { SessionFile::open(&folder) } else { Ok(None) };
        let session = session.unwrap_or_else(|error| {
            eprintln!("alp: cannot save the open tabs: {error}");
            None
        });
        let placement_file = PlacementFile::open(&folder);
        let placement = placement_file.saved();
        let size = if small { SMALL_WINDOW.into() } else { placement.size() };
        let size = match start.beside {
            Some(other) if !small && session.is_none() => Placement { size: other.size, ..placement }.size(),
            _ => size,
        };
        let mut window = WindowBuilder::new()
            .with_title("Alp")
            .with_inner_size(size)
            .with_min_inner_size(placement::MIN_SIZE);
        let screens = event_loop
            .available_monitors()
            .map(|screen| (screen.position(), screen.size(), screen.scale_factor()));
        // Other windows would cover the first one exactly.
        let position = if session.is_some() {
            placement.position_on(screens)
        } else {
            start.beside.and_then(|other| placement::beside(other, size, screens))
        };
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
        if start.kind != Kind::Main {
            // The user has asked for it in another window.
            window.set_focus();
        }
        let proxy = event_loop.create_proxy();
        let shell_focused = Rc::new(Cell::new(false));

        // The menu bar of macOS already needs them.
        let shortcuts = Shortcuts::open(&folder);
        let host = platform::Host::new(&window, &proxy, &shell_focused, private)?;
        #[cfg(not(target_os = "linux"))]
        let mut context = WebContext::new(platform::data_dir());
        #[cfg(target_os = "linux")]
        platform::delete_left_private_data();
        #[cfg(target_os = "linux")]
        let private_data = match platform::PrivateData::new() {
            Err(error) if private => return Err(error.into()),
            Err(error) => {
                eprintln!("alp: tabs do not show the icons of websites: {error}");
                None
            }
            Ok(data) => Some(data),
        };
        #[cfg(target_os = "linux")]
        let mut context = WebContext::new(match &private_data {
            Some(data) if private => Some(data.folder().to_owned()),
            _ => platform::data_dir(),
        });
        // WebKitGTK reports the downloads of all webviews of a context together.
        #[cfg(target_os = "linux")]
        platform::prepare_context(
            with_downloads(WebViewBuilder::new_with_web_context(&mut context), &proxy, platform::tab_of_download),
            !private,
            private_data.as_ref().map(|data| data.icons(None)).as_deref(),
        )?;
        let shell_load = Rc::default();
        let shell = host.build_shell(&window, own_page(&mut context, &SHELL_PAGE, &proxy, &shell_load))?;
        let settings = SettingsFile::open(&folder);
        let regular = !private && !small && (!start.takes || session.is_some());
        let membership = if regular {
            app::Membership::enter(&folder, session.is_some() && settings.get().share_windows)?
        } else {
            None
        };
        let linked = match &membership {
            Some(member) if !member.first => Some(linked::Link::join(&folder)?),
            _ => None,
        };
        let has_own_logins = (session.is_some() || linked.is_some()) && platform::has_own_logins(&shell);
        let bookmarks = Bookmarks::open(&folder);
        #[cfg(windows)]
        if let Some(list) = blocker.first_list() {
            platform::install_list(&blocker, list, &proxy);
        }
        // WebKit loads the rules on its own, so the first pages wait for them instead.
        #[cfg(not(windows))]
        let held = RefCell::new(blocker.is_reading().then(Held::new));

        let mut app = Self {
            anywhere: anywhere::Anywhere::new(&folder, &proxy),
            #[cfg(windows)]
            keep_requests: Vec::new(),
            tabs: Vec::new(),
            closed_now: Vec::new(),
            closing_tab: None,
            steps: Steps::default(),
            spaces: vec![Space::new(0, "Main".into())],
            space: 0,
            folders: Vec::new(),
            next_folder: 0,
            has_own_logins,
            next_space: 1,
            deleted_spaces: Vec::new(),
            #[cfg(not(windows))]
            deletions: mpsc::channel(),
            #[cfg(not(windows))]
            deleting: 0,
            #[cfg(not(windows))]
            deletion_tries: 20,
            clearing: Vec::new(),
            last_tabs: HashMap::new(),
            recent: Vec::new(),
            selection: Selection::default(),
            controlled: Vec::new(),
            live: live::Live::default(),
            cards: cards::Cards::default(),
            calendar: calendar::Calendar::open(&folder),
            ai: ai::Ai::open(&folder),
            devices: devices::Devices::open(&folder),
            import: None,
            #[cfg(windows)]
            extensions: extensions::Extensions::open(&folder, session.is_some()),
            floating: Vec::new(),
            cycle: None,
            splits: Vec::new(),
            splitting: None,
            mouse: (0.0, 0.0),
            dragged_gap: None,
            landing: None,
            private,
            small,
            #[cfg(target_os = "macos")]
            opened_at: Instant::now(),
            used_at: Instant::now(),
            session,
            open_tabs: None,
            moving: Vec::new(),
            archive: Archive::new(&folder),
            next_archive_check: Instant::now(),
            next_expiry_check: Instant::now(),
            next_sleep_check: Instant::now(),
            placement_file,
            placement,
            moves: Moves::default(),
            placement_due: None,
            #[cfg(windows)]
            wheel_rests: Vec::new(),
            titles_due: None,
            icons: Icons::open(&folder, private),
            icons_due: None,
            histories: Histories::new(&folder),
            settings,
            linked,
            membership,
            next_link: Instant::now(),
            routes: Routes::open(&folder),
            searches: Searches::open(&folder),
            shortcuts,
            notes: notes::Notes::new(&folder),
            closing: None,
            zoom_levels: ZoomLevels::open(&folder, private),
            next_settings_check: Instant::now() + SETTINGS_CHECK,
            latest: LatestVersion::open(&folder, private),
            updater: Updater::new(&folder),
            summaries: Default::default(),
            downloads: Default::default(),
            naming: Default::default(),
            #[cfg(windows)]
            closed_pages: Vec::new(),
            _handover: None,
            panel: None,
            picker: None,
            suggestions_height: 0.0,
            command_bar: None,
            command_bar_left: None,
            new_tab_closes: false,
            offers: Vec::new(),
            sidebar_hidden: false,
            dragged_width: None,
            factory: Rc::new(TabFactory {
                command_bar: OnceCell::new(),
                shell,
                host,
                window,
                context: RefCell::new(context),
                #[cfg(target_os = "linux")]
                own_contexts: RefCell::default(),
                shell_load,
                command_bar_load: Rc::default(),
                next_id: Cell::new(0),
                proxy,
                blocker,
                #[cfg(not(windows))]
                held,
                #[cfg(target_os = "linux")]
                private_data,
            }),
            bookmarks,
            active: 0,
            fullscreen: false,
            page_fullscreen: false,
            fullscreen_note: None,
            #[cfg(windows)]
            crashed: false,
            shell_focused,
            focused_at: Cell::new(Instant::now()),
            late_focus: Cell::new(None),
            shell_crashes: (0, Instant::now()),
        };
        #[cfg(windows)]
        let mut left = if private { Vec::new() } else { reopen::left(&folder, app.session.is_some()) };
        let joined = app.linked.as_ref().map(|link| link.board());
        let saved = joined.map(|board| &board.session).or_else(|| app.session.as_ref().map(SessionFile::saved));
        if let Some(saved) = saved {
            app.spaces = saved.spaces.clone();
        }
        let engine = app.settings.get().search;
        // The addresses to open, and their spaces if these are known already.
        let urls = start.addresses.iter().filter_map(|address| Some((None, address::resolve(address, engine)?)));
        #[cfg(windows)]
        let urls = urls.chain(app.pages_left(&left).unwrap_or_else(|error| {
            eprintln!("alp: cannot open the tabs of a window that has crashed: {error}");
            // They stay for the next start.
            left.clear();
            Vec::new()
        }));
        let urls: Vec<(Option<SpaceId>, String)> = urls.collect();
        let mut active = 0;
        let restore_all = joined.is_some() || app.settings.get().restore_tabs;
        // Undoing something cannot bring back a space of the last time anymore.
        if let Some(session) = &app.session
            && let Err(error) = app.routes.keep(|id| session.saved().spaces.iter().any(|space| space.id == id))
        {
            eprintln!("alp: cannot change the rules for links: {error}");
        }
        if let Some(saved) = saved {
            let Session { tabs, active: last, space, folders, last: last_tabs, splits, .. } = saved;
            app.next_space = saved.next_space;
            app.deleted_spaces = saved.deleted_spaces.clone();
            app.space = *space;
            app.folders = folders.clone();
            app.next_folder = folders.iter().map(|folder| folder.id + 1).max().unwrap_or_default();
            let tabs = tabs.iter().filter(|tab| restore_all || tab.pinned);
            // An empty tab is of no use next to the addresses to open, unless it is pinned.
            if joined.is_some() || urls.is_empty() || tabs.clone().any(|tab| !tab.url.is_empty() || tab.pinned) {
                app.tabs = tabs.map(|tab| app.factory.restore(tab)).collect();
                if let Some(board) = joined {
                    for (tab, id) in app.tabs.iter_mut().zip(&board.ids) {
                        tab.link_id.clone_from(id);
                    }
                }
                if restore_all {
                    let tab = |(space, index): (&SpaceId, &usize)| Some((*space, app.tabs.get(*index)?.id));
                    app.last_tabs = last_tabs.iter().filter_map(tab).collect();
                    let split = |SavedSplit { tabs, stacked, shares }: &SavedSplit| {
                        let tabs = tabs.iter().filter_map(|index| Some(app.tabs.get(*index)?.id)).collect();
                        Split::new(tabs, *stacked, shares.clone())
                    };
                    app.splits = splits.iter().map(split).filter(|split| split.tabs.len() > 1).collect();
                }
                active = *last;
            }
        }
        app.open_pages(&urls)?;
        #[cfg(windows)]
        left.into_iter().for_each(reopen::Left::delete);
        if urls.is_empty() {
            if active >= app.tabs.len() || !restore_all {
                app.open_tab(Some(START))?;
                app.focus_address()?;
            } else {
                app.select(active)?;
                if app.tabs[app.active].url == START {
                    app.focus_address()?;
                }
            }
        }
        // A profile from another computer may have some that this system knows nothing about. They stay in the list.
        if app.has_own_logins && app.linked.is_none() {
            for space in app.deleted_spaces.clone() {
                if let Err(error) = app.delete_logins(space) {
                    eprintln!("alp: cannot delete the logins of a space: {error}");
                }
            }
        }
        app.update_anywhere();
        if app.session.is_some() {
            app.updater.delete_left();
            if let Err(error) = app.take_from_others(&folder) {
                eprintln!("alp: cannot take links from others: {error}");
            }
            if let Err(error) = app.archive.add_left() {
                eprintln!("alp: cannot archive the tabs of a window that did not close: {error}");
            }
        }
        app.welcome(!urls.is_empty())?;
        app.start_link(&folder)?;
        Ok(app)
    }
}

fn unix_time() -> u64 {
    SystemTime::now().duration_since(UNIX_EPOCH).unwrap_or_default().as_secs()
}

fn main() {
    let Some(start) = launch::start() else { return };
    let event_loop = EventLoopBuilder::<UserEvent>::with_user_event().build();
    #[cfg(windows)]
    let app = platform::retry(|| App::new(&event_loop, &start), |error| &**error);
    #[cfg(target_os = "macos")]
    let pool = platform::event_pool();
    #[cfg(not(windows))]
    let app = App::new(&event_loop, &start);
    #[cfg(target_os = "macos")]
    drop(pool);
    let mut app = match app {
        Ok(app) => {
            start.tell_open();
            Some(app)
        }
        Err(error) => {
            platform::show_error(&format!(
                "Alp could not start.\n\n{error}\n\n{}",
                platform::START_HINT
            ));
            return;
        }
    };

    event_loop.run(move |event, _, control_flow| {
        #[cfg(target_os = "macos")]
        let _pool = platform::event_pool();
        *control_flow = ControlFlow::Wait;
        let Some(browser) = &mut app else { return };
        let next = browser.update();
        #[cfg(target_os = "linux")]
        platform::wake_at(next);
        *control_flow = ControlFlow::WaitUntil(next);
        let keep_running = match event {
            // What the toolbar has sent may still be waiting here, and goes first.
            _ if browser.closing.is_some_and(|due| Instant::now() >= due) && !matches!(event, Event::UserEvent(_)) => {
                browser.finish_notes()
            }
            Event::WindowEvent { event: WindowEvent::CloseRequested, .. } => Ok(browser.waits_for_note()),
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
                let result = browser.open_links(urls.into_iter().map(String::from).collect());
                browser.save_session(false);
                result.map(|()| true)
            }
            _ => Ok(true),
        };
        match keep_running {
            Ok(true) => {
                // Not every event is followed by another one that would look at this.
                if let Some(due) = browser.closing {
                    *control_flow = ControlFlow::WaitUntil(next.min(due));
                }
            }
            Ok(false) => {
                browser.forget_closing_tab();
                browser.exchange_tabs();
                browser.note_last_changes();
                browser.save_session(true);
                browser.archive_when_closing();
                browser.save_placement();
                // The event loop exits the process without dropping its state, and the engines need
                // a clean shutdown to save cookies.
                #[cfg(windows)]
                let (reopen, kind) = (browser.crashed.then(|| browser.tabs_to_reopen()), browser.kind());
                let package = browser.updater.take_ready();
                app = None;
                *control_flow = ControlFlow::Exit;
                if let Some(Err(error)) = package.map(|package| platform::finish_update(&package)) {
                    platform::show_error(&format!("Alp could not start its new version.\n\n{error}"));
                }
                #[cfg(windows)]
                match reopen {
                    // Its cookies are gone, and its addresses must not get into a file.
                    Some(_) if kind == Kind::Private => platform::show_error(
                        "Microsoft Edge WebView2, which displays the pages, stopped working.\n\n\
                         The private window had to close.",
                    ),
                    Some(addresses) => restart(kind, &addresses),
                    None => {}
                }
            }
            Err(error) => eprintln!("alp: {error}"),
        }
    });
}

