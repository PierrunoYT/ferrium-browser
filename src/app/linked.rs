// Copyright (C) 2026 PierrunoYT
// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission under GPLv3 section 7: see LICENSE-EXCEPTION.md.

//! Taking over the tabs that other windows have changed. Which tab is active, and which are next to each other, stays
//! the choice of each window.

use std::{collections::HashMap, time::Instant};

#[cfg(windows)]
use crate::platform;
use crate::{
    App, address,
    linked::Board,
    session::{SavedTab, Session},
    settings::SearchEngine,
    tab::{Tab, TabId},
};

/// What is left to do once the tabs are those of the board.
#[derive(Default)]
struct Left {
    /// Tabs on screen whose pages have to load another address.
    loads: Vec<TabId>,
    /// Closed tabs, and those whose place a tab without a page has taken.
    gone: Vec<Tab>,
    /// The tabs that took such a place, and the IDs that they get.
    renamed: Vec<(TabId, TabId)>,
}

/// The address that a tab has to load, unless that is the start page.
fn target(saved: &SavedTab) -> Option<String> {
    address::resolve(&saved.url, SearchEngine::default())
}

/// Whether another window has gone to another page in this tab. A page that cannot be opened again stays.
fn has_left(tab: &Tab, saved: &SavedTab) -> bool {
    tab.save().is_some_and(|own| own.url != saved.url && Some(own.url) != target(saved))
}

/// The address is that of the next page right away. With the one before, this window would send the others back.
fn start_loading(tab: &mut Tab, url: String, title: &str) {
    tab.url.clear();
    tab.pending = Some(url);
    title.clone_into(&mut tab.title);
    tab.failed = None;
    tab.loading = true;
}

fn take_details(tab: &mut Tab, saved: &SavedTab) {
    // An open page knows its title better.
    if tab.page.is_none() {
        tab.title.clone_from(&saved.title);
    }
    (tab.pinned, tab.favorite) = (saved.pinned, saved.favorite);
    (tab.space, tab.folder) = (saved.space, saved.folder);
    tab.home.clone_from(&saved.home);
    tab.name.clone_from(&saved.name);
    tab.icon.clone_from(&saved.icon);
    tab.used = tab.used.max(saved.used);
}

impl App {
    /// Makes the tabs those of the board. Pages stay open unless their tab has another address or other logins now, and
    /// so do tabs that the board cannot have, such as an empty popup.
    pub fn apply_board(&mut self, board: &Board) -> wry::Result<()> {
        if board.session.spaces.is_empty() {
            return Err(std::io::Error::other("the linked window has no spaces").into());
        }
        let before = self.ids_on_screen();
        let active = self.tabs[self.active].id;
        let next = self.next_tabs();
        let in_shell = self.shell_focused.get();

        let has_new_spaces = self.linked_follower() && self.take_spaces(&board.session);
        let Left { loads, gone, renamed } = self.take_tabs(board, &before);
        self.choose_active(active, &next);
        for (old, id) in renamed {
            if let Some(index) = self.position(old) {
                self.rename_tab(index, id);
            }
        }

        let is_new = self.on_screen().iter().any(|index| self.tabs[*index].page.is_none());
        // The active tab must have a page, whatever else fails.
        if let Err(error) = self.wake(self.active) {
            self.stay_in(active, gone)?;
            return Err(error);
        }
        let is_other = self.tabs[self.active].id != active;
        if is_other {
            self.go_to(self.active);
            self.close_player(self.tabs[self.active].id);
        }
        let shown = self.show_board(&loads, &before, is_other);
        // Only now, so that the window never flashes empty.
        self.release(gone);
        // A tab with a new page has a new ID, too, unless it had none.
        if is_new || self.ids_on_screen() != before {
            self.give_back_focus(in_shell)?;
        }
        self.render()?;
        shown?;
        if is_other {
            self.ask_for_color(self.active)?;
        }
        if has_new_spaces { self.refresh_settings() } else { Ok(()) }
    }

    fn ids_on_screen(&self) -> Vec<TabId> {
        self.on_screen().into_iter().map(|index| self.tabs[index].id).collect()
    }

    /// Where to go on, the best tab first: the active one, those next to it, and the closest ones as after closing it.
    fn next_tabs(&self) -> Vec<TabId> {
        let main = self.behind_peek().unwrap_or(self.active);
        let (on_screen, shown) = (self.on_screen(), self.shown_tabs());
        let place = shown.iter().position(|index| *index == main).unwrap_or_default();
        let (before, behind) = shown.split_at(place);
        let next = std::iter::once(&self.active).chain(&on_screen).chain(behind).chain(before.iter().rev());
        next.map(|index| self.tabs[*index].id).collect()
    }

    /// Takes the spaces and folders of the window that keeps them. Returns whether the spaces have changed.
    fn take_spaces(&mut self, session: &Session) -> bool {
        let has_changed = self.spaces != session.spaces;
        if has_changed {
            self.spaces.clone_from(&session.spaces);
            let spaces = &self.spaces;
            self.last_tabs.retain(|id, _| spaces.iter().any(|space| space.id == *id));
            if !spaces.iter().any(|space| space.id == self.space) {
                self.space = spaces[0].id;
            }
        }
        self.folders.clone_from(&session.folders);
        let next_folder = self.folders.iter().map(|folder| folder.id + 1).max().unwrap_or_default();
        self.next_folder = self.next_folder.max(next_folder);
        // This window may have to keep the tabs later.
        self.next_space = session.next_space;
        self.deleted_spaces.clone_from(&session.deleted_spaces);
        has_changed
    }

    /// Puts a tab into a space and folder that exist. All windows come to the same result.
    fn settle(&self, tab: &mut Tab) {
        if !self.spaces.iter().any(|space| space.id == tab.space) {
            tab.space = self.spaces[0].id;
        }
        let (pinned, space) = (tab.pinned, tab.space);
        tab.folder.take_if(|id| {
            !pinned || !self.folders.iter().any(|folder| (folder.id, folder.space) == (*id, space))
        });
    }

    /// Changes, orders, adds and removes tabs, but neither loads nor shows a page. New IDs wait until the active tab is
    /// known.
    fn take_tabs(&mut self, Board { session, ids }: &Board, on_screen: &[TabId]) -> Left {
        let places: HashMap<&str, usize> = ids.iter().enumerate().map(|(place, id)| (id.as_str(), place)).collect();
        let mut known: Vec<Option<Tab>> = ids.iter().map(|_| None).collect();
        let mut left = Left::default();
        let mut tabs: Vec<(usize, Tab)> = Vec::with_capacity(ids.len());
        let mut others = Vec::new();
        let mut last = 0;
        for mut tab in std::mem::take(&mut self.tabs) {
            if let Some(place) = places.get(tab.link_id.as_str()) {
                last = place + 1;
                known[*place] = Some(tab);
            } else if tab.save().is_none() {
                // It stays behind the tab before it.
                self.settle(&mut tab);
                others.push((last, tab));
            } else {
                left.gone.push(tab);
            }
        }

        // Those that may not fit their split anymore.
        let mut moved = Vec::new();
        for (place, ((saved, id), tab)) in session.tabs.iter().zip(ids).zip(known).enumerate() {
            let was_in = tab.as_ref().map(|tab| (tab.space, tab.favorite));
            let mut tab = match tab {
                Some(mut tab) if has_left(&tab, saved) => match target(saved) {
                    Some(url) if tab.page.is_some() && on_screen.contains(&tab.id) => {
                        start_loading(&mut tab, url, &saved.title);
                        left.loads.push(tab.id);
                        tab
                    }
                    // Out of sight, the page loads when the user comes back, as after the start.
                    _ => {
                        let mut new = self.factory.restore(saved);
                        new.muted = tab.muted;
                        // Until `renamed` is done, splits and others still know the old one.
                        left.renamed.push((tab.id, std::mem::replace(&mut new.id, tab.id)));
                        left.gone.push(tab);
                        new
                    }
                },
                Some(tab) => tab,
                None => self.factory.restore(saved),
            };
            tab.link_id.clone_from(id);
            take_details(&mut tab, saved);
            self.settle(&mut tab);
            if was_in.is_some_and(|was_in| was_in != (tab.space, tab.favorite)) {
                moved.push(tab.id);
            }
            tabs.push((place + 1, tab));
        }
        tabs.extend(others);
        // This keeps the order of those with the same number.
        tabs.sort_by_key(|(number, _)| *number);
        self.tabs = tabs.into_iter().map(|(_, tab)| tab).collect();

        for tab in &left.gone {
            self.forget_media(tab.id);
            if self.position(tab.id).is_none() {
                self.leave_split(tab.id);
                self.recent.retain(|id| *id != tab.id);
                self.last_tabs.retain(|_, id| *id != tab.id);
            }
        }
        for id in moved {
            let Some(index) = self.position(id) else { continue };
            let Tab { space, favorite, .. } = self.tabs[index];
            if !favorite && self.has_split_outside(id, space) {
                self.leave_split(id);
            }
        }
        // A page in front of a closed tab becomes a tab.
        for index in 0..self.tabs.len() {
            if self.tabs[index].peek_of.is_some_and(|behind| self.position(behind).is_none()) {
                self.tabs[index].peek_of = None;
            }
        }
        left
    }

    /// Stays in the active tab if it is still there, also in another space. Otherwise, goes to the closest one in the
    /// space on screen. Only adds a tab if there is none at all, as the other windows would get that, too.
    fn choose_active(&mut self, active: TabId, next: &[TabId]) {
        if self.tabs.is_empty() {
            let mut tab = self.factory.restore(&SavedTab {
                url: String::new(),
                title: String::new(),
                pinned: false,
                favorite: false,
                home: None,
                space: self.space,
                folder: None,
                used: 0,
                name: String::new(),
                icon: String::new(),
            });
            self.settle(&mut tab);
            self.tabs.push(tab);
        }
        let shown = self.shown_tabs();
        let closest = next.iter().find_map(|id| {
            self.position(*id).filter(|index| *id == active || shown.contains(index))
        });
        self.active = closest.or_else(|| shown.first().copied()).unwrap_or_default();
        let Tab { space, favorite, .. } = self.tabs[self.behind_peek().unwrap_or(self.active)];
        if !favorite {
            self.space = space;
        }
    }

    /// Goes back to the tab that was active, as no other page could open. The other windows get it back if they have
    /// closed it.
    fn stay_in(&mut self, active: TabId, mut gone: Vec<Tab>) -> wry::Result<()> {
        if let Some(place) = gone.iter().position(|tab| tab.id == active) {
            let mut tab = gone.swap_remove(place);
            self.settle(&mut tab);
            if !tab.favorite {
                self.space = tab.space;
            }
            match self.tabs.iter().position(|other| other.link_id == tab.link_id) {
                Some(index) => {
                    self.rename_tab(index, active);
                    self.tabs[index] = tab;
                    self.active = index;
                }
                None => {
                    self.tabs.push(tab);
                    self.active = self.tabs.len() - 1;
                }
            }
        }
        self.release(gone);
        self.show_pages()?;
        self.layout()?;
        self.render()
    }

    /// Loads what has changed, and shows the pages that belong on screen. The active tab has its page already.
    fn show_board(&mut self, loads: &[TabId], before: &[TabId], is_other: bool) -> wry::Result<()> {
        for id in loads {
            let Some(index) = self.position(*id) else { continue };
            let tab = &self.tabs[index];
            // With other logins, a new page loads the address below.
            if tab.logins == self.logins_of(tab.space)
                && let (Some(page), Some(url)) = (&tab.page, &tab.pending)
            {
                self.factory.load(*id, &page.webview, url)?;
            }
        }
        // All pages at once, as some with the old logins and some with the new ones would mix them up.
        let prepare = |index| self.prepare_logins(index).map(|new| Some((index, new?))).transpose();
        let prepared: wry::Result<Vec<_>> = (0..self.tabs.len()).filter_map(prepare).collect();
        let prepared = prepared?;
        if self.page_fullscreen && (is_other || prepared.iter().any(|(index, _)| *index == self.active)) {
            // That was the page before.
            self.page_fullscreen = false;
            self.note_fullscreen(None)?;
            self.apply_fullscreen()?;
        }
        for (index, new) in prepared {
            self.change_logins(index, new)?;
        }
        for index in self.on_screen() {
            self.wake(index)?;
        }
        self.move_videos(before)?;
        self.show_pages()?;
        self.layout()
    }

    /// Closes the pages of these tabs, except for those with running downloads.
    fn release(&mut self, gone: Vec<Tab>) {
        #[cfg(windows)]
        for page in gone.into_iter().filter_map(|tab| tab.page) {
            if platform::keep_for_downloads(&page.webview, &page.hooks, &self.factory.proxy) {
                self.closed_pages.push(page);
            }
        }
        #[cfg(not(windows))]
        drop(gone);
    }

    /// Returns the keyboard to what had it in this window, as a new page takes it.
    fn give_back_focus(&self, in_shell: bool) -> wry::Result<()> {
        self.shell_focused.set(in_shell);
        // What the new page tells of that comes late, and must not count as a click of the user.
        self.focused_at.set(Instant::now());
        self.late_focus.set(None);
        // The user may be typing in the window that has changed the tabs. This one does the same once it is in front.
        if cfg!(windows) && !self.factory.window.is_focused() {
            return Ok(());
        }
        if in_shell || self.panel.is_some() {
            let bar = self.factory.command_bar.get().filter(|_| self.command_bar.is_some());
            return self.focus_webview(bar.unwrap_or(&self.factory.shell));
        }
        self.focus_page()
    }
}
