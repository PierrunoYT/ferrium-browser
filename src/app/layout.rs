// Copyright (C) 2026 PierrunoYT
// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission under GPLv3 section 7: see LICENSE-EXCEPTION.md.

//! What is where in the window, what has the keyboard, and what the toolbar shows.

use std::time::{Duration, Instant};

#[cfg(not(target_os = "macos"))]
use tao::window::Fullscreen;
use wry::WebView;

use crate::{
    App, COMMAND_BAR, SHELL_HEIGHT, address, blocker, calendar,
    factory::TabFactory,
    platform::{self, Area},
    shell::{ShellState, ShellTab, unread},
    start::START,
    tab::{Page, Tab, TabId},
    zoom,
};

/// Height of the bookmarks bar in logical pixels; must match `#favorites` in `shell/style.css`.
const BOOKMARKS_BAR_HEIGHT: f64 = 34.0;
/// How long to tell which site has gone fullscreen, and the height of that note in logical pixels.
const FULLSCREEN_NOTE: Duration = Duration::from_secs(4);
const FULLSCREEN_NOTE_HEIGHT: f64 = 44.0;

/// How long the mouse wheel must rest until Alp sets the size that it has led to.
#[cfg(windows)]
const WHEEL_REST: Duration = Duration::from_millis(400);

impl App {
    /// Changes the size of the pages of the site in the active tab.
    pub fn zoom(&mut self, change: impl Fn(f64) -> f64) -> wry::Result<()> {
        let url = self.tabs[self.active].url.clone();
        self.set_zoom(&url, change(self.zoom_levels.get(&url)))
    }

    /// Changes the size of the pages of a site.
    fn set_zoom(&mut self, url: &str, zoom: f64) -> wry::Result<()> {
        self.save_zoom(url, zoom)?;
        // What the wheel has led to before does not count anymore.
        #[cfg(windows)]
        self.wheel_rests
            .retain(|(id, ..)| !self.tabs.iter().any(|tab| tab.id == *id && zoom::same_site(&tab.url, url)));
        for tab in &self.tabs {
            if zoom::same_site(&tab.url, url) {
                self.apply_zoom(tab)?;
            }
        }
        self.render()
    }

    /// Follows the mouse wheel in a tab.
    #[cfg(windows)]
    pub fn follow_zoom(&mut self, id: TabId, url: &str, zoom: f64) -> wry::Result<()> {
        self.save_zoom(url, zoom)?;
        for tab in &self.tabs {
            if tab.id != id && zoom::same_site(&tab.url, url) {
                self.apply_zoom(tab)?;
            }
        }
        // Setting the size now would undo how far a fast wheel has got meanwhile. While a page loads, it cannot wait:
        // going back to the size that Alp has set last looks like what WebView2 does for the next page.
        let is_loading = self.tabs.iter().any(|tab| tab.id == id && tab.loading);
        let due = Instant::now() + if is_loading { Duration::ZERO } else { WHEEL_REST };
        self.wheel_rests.retain(|(other, ..)| *other != id);
        self.wheel_rests.push((id, zoom, due));
        self.keep_wheel_zoom()?;
        self.render()
    }

    /// Sets the sizes that the mouse wheel has led to, where it rests. WebView2 would otherwise go back to the one
    /// before when the tab loads another page.
    #[cfg(windows)]
    pub fn keep_wheel_zoom(&mut self) -> wry::Result<()> {
        let now = Instant::now();
        while let Some(index) = self.wheel_rests.iter().position(|(.., due)| *due <= now) {
            let (id, zoom, _) = self.wheel_rests.swap_remove(index);
            let Some(tab) = self.position(id).map(|index| &self.tabs[index]) else { continue };
            let Some(page) = &tab.page else { continue };
            // Otherwise, the wheel has gone on, and its next event is on the way.
            if (platform::zoom(&page.webview)? - zoom).abs() < 0.001 {
                self.apply_zoom(tab)?;
            }
        }
        Ok(())
    }

    fn save_zoom(&mut self, url: &str, zoom: f64) -> wry::Result<()> {
        if let Err(error) = self.zoom_levels.set(url, zoom) {
            eprintln!("alp: cannot save the zoom level: {error}");
            self.notify("Could not save the size of this site")?;
        }
        Ok(())
    }

    /// Gives a tab the size that the user has chosen for the site on screen.
    pub fn apply_zoom(&self, tab: &Tab) -> wry::Result<()> {
        let Some(page) = &tab.page else { return Ok(()) };
        let zoom = self.zoom_levels.get(&tab.url);
        #[cfg(windows)]
        page.zoom.set(zoom);
        page.webview.zoom(zoom)
    }

    pub fn focus_page(&self) -> wry::Result<()> {
        self.shell_focused.set(false);
        self.focused_at.set(Instant::now());
        self.late_focus.set(None);
        self.focus_webview(self.tabs[self.active].webview())
    }

    pub fn focus_address(&mut self) -> wry::Result<()> {
        self.close_command_bar()?;
        self.focus_shell()?;
        // The page may still be loading; it asks again through `Command::Ready`.
        self.factory.shell.evaluate_script("window.focusAddress?.()")
    }

    /// Gives the toolbar the keyboard, and shows it for that.
    pub fn focus_shell(&mut self) -> wry::Result<()> {
        self.show_shell()?;
        self.reveal_sidebar()?;
        self.shell_focused.set(true);
        self.focus_webview(&self.factory.shell)
    }

    pub fn focus_webview(&self, webview: &WebView) -> wry::Result<()> {
        // WebView2 refuses focus while minimized; it is restored when the window is activated.
        if self.factory.window.is_minimized() { Ok(()) } else { webview.focus() }
    }

    pub fn is_fullscreen(&self) -> bool {
        self.fullscreen || self.page_fullscreen
    }

    /// Mac users expect the toolbar in fullscreen; WebKit shows fullscreen videos in a window of
    /// their own there.
    fn fullscreen_has_shell(&self) -> bool {
        cfg!(target_os = "macos") || !self.is_fullscreen()
    }

    fn shell_visible(&self) -> bool {
        let is_away = self.sidebar_hidden && self.has_spaces() && self.panel.is_none();
        self.fullscreen_has_shell() && !is_away
    }

    /// The width of the sidebar in this window, if the tabs are there. The page keeps some room, too.
    fn sidebar_width(&self) -> Option<f64> {
        let mut settings = self.settings.get();
        if let Some(width) = self.dragged_width {
            settings.set_sidebar_width(width.round() as u32);
        }
        let most = Area::of_window(&self.factory.window).width * 0.6;
        self.has_spaces().then(|| f64::from(settings.sidebar_width).min(most).round())
    }

    /// Shows the sidebar again if the user has hidden it.
    pub fn reveal_sidebar(&mut self) -> wry::Result<()> {
        if std::mem::take(&mut self.sidebar_hidden) { self.apply_fullscreen() } else { Ok(()) }
    }

    /// Leaves fullscreen if it hides the toolbar.
    pub fn show_shell(&mut self) -> wry::Result<()> {
        if self.fullscreen_has_shell() {
            return Ok(());
        }
        self.fullscreen = false;
        self.page_fullscreen = false;
        self.show_beside()?;
        self.note_fullscreen(None)?;
        self.apply_fullscreen()
    }

    /// Tells which site has gone fullscreen, as it could draw a toolbar of its own with another address. Without
    /// a tab, the note goes.
    pub fn note_fullscreen(&mut self, tab: Option<TabId>) -> wry::Result<()> {
        let tab = tab.and_then(|id| self.position(id)).map(|index| &self.tabs[index]);
        let page = tab.and_then(|tab| url::Url::parse(&tab.url).ok());
        let site = tab.map(|_| page.as_ref().and_then(|page| page.host_str()).unwrap_or("This page"));
        self.call_shell("noteFullscreen", &site)?;
        self.fullscreen_note = tab.map(|_| Instant::now() + FULLSCREEN_NOTE);
        Ok(())
    }

    /// The part of the window that is for pages.
    pub fn page_area(&self) -> Area {
        let all = Area::of_window(&self.factory.window);
        let bar = if self.settings.get().bookmarks_bar { BOOKMARKS_BAR_HEIGHT } else { 0.0 };
        let (left, top) = match self.sidebar_width() {
            _ if !self.shell_visible() => (0.0, 0.0),
            Some(width) => (width, 0.0),
            None => (0.0, (SHELL_HEIGHT + bar).min(all.height)),
        };
        Area { x: left, y: top, width: all.width - left, height: all.height - top }
    }

    pub fn layout(&self) -> wry::Result<()> {
        let TabFactory { window, shell, .. } = &*self.factory;
        if window.is_minimized() {
            return Ok(());
        }
        let all = Area::of_window(window);
        let bar = if self.settings.get().bookmarks_bar { BOOKMARKS_BAR_HEIGHT } else { 0.0 };
        let toolbar = SHELL_HEIGHT + bar;
        let visible = self.shell_visible();
        let sidebar = self.sidebar_width();
        let page_area = self.page_area();
        let shell_area = if self.fullscreen_note.is_some() {
            Some(Area { height: FULLSCREEN_NOTE_HEIGHT.min(all.height), ..all })
        } else if !visible {
            None
        } else if self.panel.is_some() {
            Some(all)
        } else if let Some(width) = sidebar {
            Some(Area { width, ..all })
        } else {
            Some(Area { height: (toolbar + self.suggestions_height).min(all.height), ..all })
        };
        let mut pages: Vec<(&WebView, Area)> = Vec::new();
        for (index, area) in self.divide(page_area) {
            if let Some(Page { webview, .. }) = &self.tabs[index].page {
                pages.push((webview, area));
            }
        }
        if let (Some(height), Some(bar)) = (self.command_bar, self.factory.command_bar.get()) {
            let width = COMMAND_BAR.0.min(page_area.width - 32.0).max(200.0);
            let y = (all.height * 0.16).round();
            let height = height.min(all.height - y - 16.0).max(COMMAND_BAR.1);
            let x = page_area.x + ((page_area.width - width) / 2.0).round();
            pages.push((bar, Area { x, y, width, height }));
        } else if let (Some((area, _)), Some(front)) = (self.landing, self.factory.command_bar.get()) {
            pages.push((front, area));
        } else if let (Some(area), Some(front)) = (self.card_area(all, page_area), self.factory.command_bar.get()) {
            pages.push((front, area));
        }
        platform::layout(window, shell, shell_area, &pages)
    }

    pub fn apply_fullscreen(&self) -> wry::Result<()> {
        // On macOS, only the menu bar and the green button of the window change this, without telling Alp.
        #[cfg(not(target_os = "macos"))]
        {
            let (window, fullscreen) = (&self.factory.window, self.is_fullscreen());
            if window.fullscreen().is_some() != fullscreen {
                window.set_fullscreen(fullscreen.then_some(Fullscreen::Borderless(None)));
            }
        }
        self.factory.shell.set_visible(self.shell_visible() || self.fullscreen_note.is_some())?;
        self.layout()
    }

    /// Tells the pages which tabs should stay on their site.
    fn update_pinned(&self) {
        let is_on = self.has_spaces() && self.settings.get().peek_from_pinned;
        // An address that the user has typed may go anywhere.
        let pinned = self.tabs.iter().filter(|tab| is_on && tab.pinned && tab.pending.is_none());
        let site = |tab: &Tab| Some((tab.id, blocker::domain(tab.home.as_ref()?)?));
        *self.factory.blocker.pinned.borrow_mut() = pinned.filter_map(site).collect();
    }

    pub fn render(&self) -> wry::Result<()> {
        self.update_pinned();
        let tab = &self.tabs[self.active];
        let title = if tab.title.is_empty() { "New tab" } else { &tab.title };
        let name = if self.private { "Private - Alp" } else { "Alp" };
        self.factory.window.set_title(&format!("{title} - {name}"));

        let beside = self.shown_split(self.split_base());
        let selected = self.selected_tabs();
        let zoom = self.zoom_levels.get(&tab.url);
        let blocker = &self.factory.blocker;
        let web_page = tab.lasting_url().filter(|url| url.starts_with("http") && blocker.is_enabled());
        let shown = self.shown_tabs();
        // What the user has chosen goes before the icon of the website.
        let site_icon = |index: &usize| Some(&self.tabs[*index]).filter(|tab| tab.icon.is_empty());
        let site_icons: Vec<_> = shown.iter().map(|index| self.site_icon(site_icon(index)?)).collect();
        let site_icons = self.send_icons(&site_icons)?;
        let state = ShellState {
            tabs: shown
                .into_iter()
                .map(|index| &self.tabs[index])
                .zip(site_icons)
                .map(|(tab, site_icon)| ShellTab {
                    id: tab.id,
                    title: tab.shown_name(),
                    icon: &tab.icon,
                    site_icon,
                    loading: tab.loading,
                    sleeping: tab.sleeping,
                    playing: tab.playing,
                    muted: tab.muted,
                    #[cfg(not(windows))]
                    recording: tab.look.recording.sign(),
                    pinned: tab.pinned,
                    letter: (tab.favorite || tab.pinned && !self.has_spaces()).then(|| tab.letter()),
                    folder: tab.folder.filter(|_| self.has_spaces()),
                    away: tab.is_away(),
                    beside: beside.is_some_and(|split| split.tabs.contains(&tab.id)),
                    selected: selected.contains(&tab.id),
                    unread: if tab.favorite { unread(&tab.title) } else { None },
                    calendar: calendar::is_calendar(tab.address()),
                })
                .collect(),
            // The one behind stays marked while the user has a look at another page.
            active: tab.peek_of.unwrap_or(tab.id),
            previews: self.settings.get().tab_previews,
            loading: tab.loading,
            peek: tab.peek_of.is_some(),
            small: self.small,
            another: self.is_another(),
            linked: self.linked_follower(),
            share_windows: self.settings.get().share_windows,
            has_own_logins: self.has_own_logins,
            spaces: &self.spaces,
            space: self.space,
            #[cfg(not(windows))]
            recording_spaces: self.recording_spaces(),
            folders: self.folders.iter().filter(|folder| folder.space == self.space).collect(),
            live: self.live_folders(),
            // The start page leaves the address bar empty.
            url: address::without_password(Some(tab.address()).filter(|url| *url != START).unwrap_or_default()),
            insecure: address::is_insecure(tab.address()),
            can_go_back: tab.webview().can_go_back()?,
            can_go_forward: tab.webview().can_go_forward()?,
            bookmarked: tab.lasting_url().map(|url| self.bookmarks.contains(&url)),
            players: self.players(),
            developer: web_page.as_ref().is_some_and(|url| {
                self.settings.get().developer_mode || address::is_local(url)
            }),
            blocking: web_page.map(|url| blocker.is_active_on(&url)),
            blocking_enabled: blocker.is_enabled(),
            blocked: tab.page.as_ref().and_then(|page| platform::blocked_requests(&page.hooks)),
            panel: self.panel,
            sidebar: self.sidebar_width(),
            tint: self.tint(),
            private: self.private,
            new_version: self.offered_version(),
            updating: self.updater.is_working(),
            zoom: (!zoom::is_normal(zoom)).then(|| (zoom * 100.0).round() as u32),
        };
        self.call_shell("render", &state)
    }
}
