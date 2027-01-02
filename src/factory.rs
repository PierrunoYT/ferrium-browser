// Copyright (C) 2026 PierrunoYT
// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission under GPLv3 section 7: see LICENSE-EXCEPTION.md.

//! Making tabs, and the pages of Alp itself.

#[cfg(target_os = "linux")]
use std::collections::{HashMap, hash_map::Entry};
use std::{
    cell::{Cell, OnceCell, RefCell},
    rc::Rc,
};
#[cfg(not(windows))]
use std::time::{Duration, Instant};

use tao::{event_loop::EventLoopProxy, window::Window};
use wry::{WebContext, WebView, WebViewBuilder};

#[cfg(not(windows))]
use crate::blocker::site;
use crate::{
    UserEvent, address,
    blocker::Blocker,
    platform,
    session::{SavedTab, SpaceId},
    settings::SearchEngine,
    start::{self, START},
    tab::{Page, Tab, TabId},
    unix_time,
};

pub const COMMAND_BAR_PAGE: &str = include_str!("command_bar.html");
/// How long the first pages wait for the ad blocker at most. WebKit takes longer only if it has to compile the rules
/// again.
#[cfg(not(windows))]
const MAX_HOLD: Duration = Duration::from_secs(2);

/// Addresses that load once the ad blocker is ready after the start.
#[cfg(not(windows))]
pub struct Held {
    pub pages: Vec<(TabId, String)>,
    /// When they load at the latest.
    pub due: Instant,
}

#[cfg(not(windows))]
impl Held {
    pub fn new() -> Self {
        Self { pages: Vec::new(), due: Instant::now() + MAX_HOLD }
    }
}

/// Creates tabs. Shared with the pages, because on macOS and Linux a popup needs its tab right away.
pub struct TabFactory {
    // Webviews are declared before the window so they are dropped first.
    /// Made when the user needs it for the first time.
    pub command_bar: OnceCell<WebView>,
    pub shell: WebView,
    pub host: platform::Host,
    pub window: Window,
    /// Holds cookies and other site data. WebKitGTK needs it as long as any webview exists.
    pub context: RefCell<WebContext>,
    /// Those of the spaces with their own logins. The other systems need only one context.
    #[cfg(target_os = "linux")]
    pub own_contexts: RefCell<HashMap<SpaceId, WebContext>>,
    /// Whether the toolbar or the command bar is about to load its own page.
    pub shell_load: Rc<Cell<bool>>,
    pub command_bar_load: Rc<Cell<bool>>,
    pub next_id: Cell<TabId>,
    pub proxy: EventLoopProxy<UserEvent>,
    pub blocker: Rc<Blocker>,
    /// Missing if no page has to wait anymore.
    #[cfg(not(windows))]
    pub held: RefCell<Option<Held>>,
    /// The folder of the context if the window is private, and that for icons. Goes last, as the contexts still write
    /// to it.
    #[cfg(target_os = "linux")]
    pub private_data: Option<platform::PrivateData>,
}

/// Prepares a page of Alp itself, which controls the browser. Nothing else may have its IPC handler.
pub fn own_page<'a>(
    context: &'a mut WebContext,
    page: &str,
    proxy: &EventLoopProxy<UserEvent>,
    own_load: &Rc<Cell<bool>>,
) -> WebViewBuilder<'a> {
    let commands = proxy.clone();
    own_load.set(true);
    let own_load = own_load.clone();
    WebViewBuilder::new_with_web_context(context)
        .with_devtools(false)
        .with_autoplay(false)
        .with_html(page)
        // Nothing dropped on it may replace it. WebView2 gives Alp's own page such an address, too.
        .with_navigation_handler(move |url| {
            let is_own = cfg!(windows) && url.starts_with("data:text/html") && own_load.replace(false);
            url == "about:blank" || is_own
        })
        .with_ipc_handler(move |request| {
            if let Ok(command) = serde_json::from_str(request.body()) {
                let _ = commands.send_event(UserEvent::Command(command));
            }
        })
}

impl TabFactory {
    /// Returns the command bar and whether its page is about to load.
    pub fn command_bar(&self) -> wry::Result<(&WebView, bool)> {
        if let Some(bar) = self.command_bar.get() {
            return Ok((bar, false));
        }
        let mut context = self.context.borrow_mut();
        let builder = own_page(&mut context, COMMAND_BAR_PAGE, &self.proxy, &self.command_bar_load);
        // A card must not take the keyboard from the page.
        let builder = builder.with_focused(false);
        let bar = self.host.build_front(&self.window, &self.shell, builder)?;
        Ok((self.command_bar.get_or_init(|| bar), true))
    }

    /// Drops the address that still waits for the ad blocker in this tab. Returns whether there was one.
    #[cfg(not(windows))]
    pub fn drop_held(&self, id: TabId) -> bool {
        let mut held = self.held.borrow_mut();
        let Some(Held { pages, .. }) = &mut *held else { return false };
        let count = pages.len();
        pages.retain(|(other, _)| *other != id);
        pages.len() < count
    }

    /// Loads an address in the page of this tab. Right after the start, that may have to wait.
    #[cfg_attr(windows, expect(unused_variables))]
    pub fn load(&self, id: TabId, webview: &WebView, url: &str) -> wry::Result<()> {
        #[cfg(not(windows))]
        {
            self.drop_held(id);
            if let Some(held) = &mut *self.held.borrow_mut()
                && site(url).is_some()
            {
                held.pages.push((id, url.to_owned()));
                return Ok(());
            }
        }
        webview.load_url(url)
    }

    /// Loads an address or `START`. Without one nothing is loaded, as a popup requires.
    pub fn build(
        self: &Rc<Self>,
        url: Option<&str>,
        opener: Option<platform::Opener>,
        logins: Option<SpaceId>,
    ) -> wry::Result<Tab> {
        let id = self.new_id();
        Ok(Tab {
            link_id: String::new(),
            sleeping: false,
            #[cfg(not(windows))]
            kept: None,
            opener: None,
            needs_opener: false,
            id,
            page: Some(self.build_page(id, url, opener, logins)?),
            title: String::new(),
            title_changed: false,
            look: Default::default(),
            url: String::new(),
            pending: url.filter(|url| *url != START).map(Into::into),
            visited: String::new(),
            visited_at: 0,
            failed: None,
            loading: url.is_some(),
            playing: false,
            muted: false,
            pinned: false,
            favorite: false,
            home: None,
            space: 0,
            folder: None,
            name: String::new(),
            icon: String::new(),
            used: unix_time(),
            logins,
            peek_of: None,
        })
    }

    /// Makes a tab that loads its page when it is selected.
    pub fn restore(&self, tab: &SavedTab) -> Tab {
        // This is an address, so it is not searched.
        let pending = address::resolve(&tab.url, SearchEngine::default());
        // Older versions did not keep the page that the user has pinned.
        let pinned = Some(&tab.url).filter(|url| tab.pinned && !url.is_empty());
        Tab {
            link_id: String::new(),
            sleeping: false,
            #[cfg(not(windows))]
            kept: None,
            opener: None,
            needs_opener: false,
            id: self.new_id(),
            page: None,
            title: tab.title.clone(),
            title_changed: false,
            look: Default::default(),
            url: if pending.is_none() { START.to_owned() } else { String::new() },
            pending,
            visited: String::new(),
            visited_at: 0,
            failed: None,
            loading: false,
            playing: false,
            muted: false,
            pinned: tab.pinned,
            favorite: tab.favorite,
            home: tab.home.as_ref().or(pinned).cloned(),
            space: tab.space,
            folder: tab.folder,
            name: tab.name.clone(),
            icon: tab.icon.clone(),
            used: if tab.used == 0 { unix_time() } else { tab.used },
            logins: None,
            peek_of: None,
        }
    }

    pub fn new_id(&self) -> TabId {
        let id = self.next_id.get();
        self.next_id.set(id + 1);
        id
    }

    #[cfg(windows)]
    pub fn build_page(
        self: &Rc<Self>,
        id: TabId,
        url: Option<&str>,
        opener: Option<platform::Opener>,
        logins: Option<SpaceId>,
    ) -> wry::Result<Page> {
        platform::retry(|| self.try_build_page(id, url, opener, logins), |error| error)
    }

    #[cfg(not(windows))]
    pub fn build_page(
        self: &Rc<Self>,
        id: TabId,
        url: Option<&str>,
        opener: Option<platform::Opener>,
        logins: Option<SpaceId>,
    ) -> wry::Result<Page> {
        self.try_build_page(id, url, opener, logins)
    }

    /// Makes the context for the pages of a space with its own logins.
    #[cfg(target_os = "linux")]
    fn own_context(&self, space: SpaceId) -> wry::Result<WebContext> {
        let mut context = WebContext::new(platform::logins_dir(space));
        let builder = WebViewBuilder::new_with_web_context(&mut context);
        let builder = with_downloads(builder, &self.proxy, platform::tab_of_download);
        let icons = self.private_data.as_ref().map(|data| data.icons(Some(space)));
        platform::prepare_context(builder, false, icons.as_deref())
            .map_err(|error| std::io::Error::other(error.to_string()))?;
        Ok(context)
    }

    fn try_build_page(
        self: &Rc<Self>,
        id: TabId,
        url: Option<&str>,
        opener: Option<platform::Opener>,
        logins: Option<SpaceId>,
    ) -> wry::Result<Page> {
        let titles = self.proxy.clone();
        #[cfg_attr(not(target_os = "linux"), expect(unused_mut))]
        let mut context = &mut *self.context.borrow_mut();
        #[cfg(target_os = "linux")]
        let mut own_contexts = self.own_contexts.borrow_mut();
        #[cfg(target_os = "linux")]
        if let Some(space) = logins {
            context = match own_contexts.entry(space) {
                Entry::Occupied(known) => known.into_mut(),
                Entry::Vacant(new) => new.insert(self.own_context(space)?),
            };
        }
        let builder = WebViewBuilder::new_with_web_context(context)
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
                match factory.build(None, Some(features.opener), logins) {
                    Ok(mut tab) => {
                        (tab.opener, tab.needs_opener) = (Some(id), true);
                        let response = platform::popup_response(tab.webview());
                        let (tab, peek) = (Box::new(tab), platform::wants_peek());
                        let _ = factory.proxy.send_event(UserEvent::Opened { tab, peek });
                        response
                    }
                    Err(error) => {
                        eprintln!("alp: {error}");
                        wry::NewWindowResponse::Deny
                    }
                }
            })
        };
        #[cfg(target_os = "macos")]
        let builder = with_downloads(builder, &self.proxy, move |_| Some(id));
        let webview = self.host.build_tab(&self.window, &self.shell, builder, opener, logins)?;
        let hooks = platform::attach_tab(&webview, id, logins, &self.proxy, &self.blocker)?;
        // Only now, so that nothing of the first page gets past the ad blocker.
        if let Some(url) = url {
            let url = if url == START { &start::ADDRESS } else { url };
            #[cfg(windows)]
            platform::load_first(&webview, &hooks, url)?;
            #[cfg(not(windows))]
            {
                platform::apply_filter(&webview, &hooks, &self.blocker, url);
                self.load(id, &webview, url)?;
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

/// Saves downloads to the Downloads folder. On Windows, WebView2 does this. `tab_of` finds the tab for the address of
/// a download that is about to start.
#[cfg(not(windows))]
pub fn with_downloads<'a>(
    builder: WebViewBuilder<'a>,
    proxy: &EventLoopProxy<UserEvent>,
    tab_of: impl Fn(&str) -> Option<TabId> + 'static,
) -> WebViewBuilder<'a> {
    let (started, finished) = (proxy.clone(), proxy.clone());
    builder
        .with_download_started_handler(move |url, path| {
            platform::choose_download_path(path);
            // WebKit does not create a missing folder. If this fails, so does the download, which is shown.
            if let Some(folder) = path.parent() {
                let _ = std::fs::create_dir_all(folder);
            }
            let tab = tab_of(&url);
            let _ = started.send_event(UserEvent::DownloadStarted { url, path: path.clone(), tab });
            true
        })
        // On macOS, a finished download only comes with its URL.
        .with_download_completed_handler(move |url, path, success| {
            let _ = finished.send_event(UserEvent::Downloaded { url, path, success });
        })
}
