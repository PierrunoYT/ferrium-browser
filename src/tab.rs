// Copyright (C) 2026 PierrunoYT
// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission under GPLv3 section 7: see LICENSE-EXCEPTION.md.

//! A tab and its page.

use std::borrow::Cow;
#[cfg(windows)]
use std::cell::Cell;

use wry::WebView;

use crate::{
    address,
    app::Look,
    platform,
    session::{FolderId, SavedTab, SpaceId},
    split::Split,
    start::{self, START},
};

pub type TabId = u32;

pub struct Page {
    pub webview: WebView,
    pub hooks: platform::Hooks,
    /// The size that Alp set last. WebView2 goes back to it when it loads another page.
    #[cfg(windows)]
    pub zoom: Cell<f64>,
}

pub struct Tab {
    pub id: TabId,
    /// Stable across linked windows and changes of webview.
    pub link_id: String,
    /// `None` for a restored tab that was not selected yet. The active tab always has one.
    pub page: Option<Page>,
    pub title: String,
    /// Whether the title is not in the toolbar and in the history yet.
    pub title_changed: bool,
    pub look: Look,
    /// The address of the page, or `START`. After a crash, the webview no longer knows it.
    pub url: String,
    /// The address the user asked for, until its page is there or the tab does anything else.
    pub pending: Option<String>,
    /// The page that the history has already, and the time of that visit there.
    pub visited: String,
    pub visited_at: u64,
    /// The address of a page that could not be loaded, which the history leaves out.
    pub failed: Option<String>,
    pub loading: bool,
    /// Whether the page plays sound, even if nobody hears it because the tab is muted.
    pub playing: bool,
    pub muted: bool,
    /// Pinned tabs are in front of all others.
    pub pinned: bool,
    pub favorite: bool,
    pub home: Option<String>,
    pub space: SpaceId,
    pub folder: Option<FolderId>,
    /// What the user calls it. If it is empty, the title takes its place.
    pub name: String,
    /// Usually an emoji.
    pub icon: String,
    /// When it was on screen last, in seconds since 1970.
    pub used: u64,
    /// Whether its page has stopped, or is gone, to save memory until the user comes back.
    pub sleeping: bool,
    /// The address and the state of the page that is gone, with the pages before and after it.
    #[cfg(not(windows))]
    pub kept: Option<(String, platform::PageState)>,
    /// The tab with the page that has opened this one, and whether the page may still need that.
    pub opener: Option<TabId>,
    pub needs_opener: bool,
    /// The profile of this page, which several spaces may use. None means the default.
    pub logins: Option<SpaceId>,
    /// The tab with the link, if the user only has a look at the page. It is in front of that tab, and not in the
    /// list of tabs.
    pub peek_of: Option<TabId>,
}

/// A tab the user closed, and where it was.
#[derive(Debug, PartialEq)]
pub struct ClosedTab {
    pub id: TabId,
    pub index: usize,
    pub tab: SavedTab,
    /// The split that it was in.
    pub split: Option<Split>,
}

impl ClosedTab {
    /// Notes that one of the tabs next to it has another ID now.
    pub fn rename_in_split(&mut self, old: TabId, id: TabId) {
        if let Some(split) = &mut self.split {
            split.rename(old, id);
        }
    }
}

impl Tab {
    /// Only the active tab is certain to have a webview.
    pub fn webview(&self) -> &WebView {
        &self.page.as_ref().expect("selecting a tab creates its webview").webview
    }

    /// Reads the address from the webview.
    pub fn update_url(&mut self) {
        let Some(Page { webview, .. }) = &self.page else { return };
        // Fails after a crash, and in WKWebView until a page starts loading.
        let Ok(url) = webview.url() else { return };
        // WebView2 also tells of the empty page that every tab begins with. Alp would forget the tab if it closed then.
        if url == "about:blank" && self.url.is_empty() && self.pending.as_ref().is_some_and(|pending| *pending != url) {
            return;
        }
        // While loading, WebKit gives the address of the next page, with the previous one still on
        // screen. Only accept what that page could also show with `history.pushState`.
        #[cfg(not(windows))]
        if platform::is_loading(webview) && !address::same_origin(&url, &self.url) {
            return;
        }
        self.url = start::recognize(url);
    }

    /// The address to show and to open again. A website keeps its own until the next page replaces it, which may
    /// never happen, as the user can choose to stay.
    pub fn address(&self) -> &str {
        let has_website = !self.url.is_empty() && self.url != START;
        self.pending.as_ref().filter(|_| !has_website).unwrap_or(&self.url)
    }

    /// The address of the page on screen, unless it only makes sense in this tab.
    pub fn lasting_url(&self) -> Option<Cow<'_, str>> {
        Some(&*self.url).filter(|url| is_lasting(url)).map(address::without_password)
    }

    /// The page to pin in place of the present one, if the tab is away from that. It may not have loaded since the
    /// start.
    pub fn page_to_pin(&self) -> Option<Cow<'_, str>> {
        Some(self.address()).filter(|url| self.is_away() && is_lasting(url)).map(address::without_password)
    }

    /// Returns `None` for pages that cannot be opened again, such as an empty popup. A pinned tab then keeps the
    /// page before.
    pub fn save(&self) -> Option<SavedTab> {
        if self.peek_of.is_some() {
            return None;
        }
        let url = match self.address() {
            START => String::new(),
            url if is_lasting(url) => address::without_password(url).into(),
            _ if self.pinned => self.visited.clone(),
            _ => return None,
        };
        Some(SavedTab {
            url,
            title: self.title.clone(),
            pinned: self.pinned,
            favorite: self.favorite,
            home: self.home.clone(),
            space: self.space,
            folder: self.folder,
            used: self.used,
            name: self.name.clone(),
            icon: self.icon.clone(),
        })
    }

    /// Whether the tab shows another page than the one that the user has pinned.
    pub fn is_away(&self) -> bool {
        self.home.as_ref().is_some_and(|home| *home != address::without_password(self.address()))
    }

    pub fn unpin(&mut self) {
        self.pinned = false;
        self.favorite = false;
        self.home = None;
        self.folder = None;
    }

    /// What the user calls the tab, or else the title of its page.
    pub fn shown_name(&self) -> &str {
        if self.name.is_empty() { &self.title } else { &self.name }
    }

    /// Whether the page uses the camera or microphone, as far as the web engine tells.
    pub fn is_recording(&self) -> bool {
        #[cfg(not(windows))]
        return self.look.recording.sign().is_some();
        #[cfg(windows)]
        false
    }

    /// The icon of a pinned tab, or else a letter from the name of the site.
    pub fn letter(&self) -> Cow<'_, str> {
        if !self.icon.is_empty() {
            return Cow::Borrowed(&self.icon);
        }
        let address = url::Url::parse(self.address()).ok();
        let host = address.as_ref().and_then(|address| address.host_str()).unwrap_or(&self.title);
        let name = host.strip_prefix("www.").unwrap_or(host);
        let letter = name.chars().find(|letter| letter.is_alphanumeric()).unwrap_or('•');
        Cow::Owned(letter.to_uppercase().next().unwrap_or(letter).to_string())
    }
}

/// Whether the address can be opened again later.
pub fn is_lasting(url: &str) -> bool {
    address::is_address(url) && !url.starts_with("about:")
}
