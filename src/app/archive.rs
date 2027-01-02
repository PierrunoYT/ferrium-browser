// Copyright (C) 2026 PierrunoYT
// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission under GPLv3 section 7: see LICENSE-EXCEPTION.md.

//! Putting tabs into the archive, and taking them out again.

use std::{
    cell::Cell,
    rc::Rc,
    time::{Duration, Instant},
};

use super::sleep::ask_what_it_needs;
use crate::{
    App, UserEvent,
    archive::{ArchivedTab, OpenTabs},
    downloads,
    launch::Kind,
    platform,
    session::SavedTab,
    tab::{Page, Tab, TabId},
    unix_time,
};

/// How often to look for tabs that the user does not need anymore.
const ARCHIVE_CHECK: Duration = Duration::from_secs(60);

/// What the archive keeps of these tabs. It leaves out empty ones.
fn archived<'a>(tabs: impl Iterator<Item = &'a Tab>) -> Vec<ArchivedTab> {
    tabs.filter_map(Tab::save)
        .filter(|tab| !tab.url.is_empty())
        .map(|SavedTab { url, title, space, used, .. }| ArchivedTab { url, title, space, time: used })
        .collect()
}

impl App {
    /// Whether the user can archive tabs by hand. With the sidebar, there is an archive at hand, but nothing from a
    /// private window may get there.
    pub fn can_archive(&self) -> bool {
        self.has_spaces() && !self.private
    }

    /// Puts tabs into the archive. Returns whether they are there, so that they can be closed.
    pub fn archive(&self, tabs: &[TabId]) -> bool {
        if self.private {
            return true;
        }
        let tabs = archived(tabs.iter().filter_map(|id| self.position(*id)).map(|index| &self.tabs[index]));
        let saved = if tabs.is_empty() { Ok(()) } else { self.archive.add(tabs) };
        saved.inspect_err(|error| eprintln!("alp: cannot archive tabs: {error}")).is_ok()
    }

    /// Whether the tabs of this window go to the archive when it closes, as nothing else keeps them.
    fn archives_when_closing(&self) -> bool {
        !self.linked_follower() && matches!(self.kind(), Kind::Another | Kind::Small)
    }

    /// Notes the tabs of a window that archives them when it closes, in case it cannot do that.
    pub fn save_open_tabs(&mut self) {
        if !self.archives_when_closing() {
            return;
        }
        let tabs = archived(self.tabs.iter());
        if self.open_tabs.is_none() && !tabs.is_empty() {
            let new = platform::profile_dir().map(|profile| OpenTabs::new(&profile)).transpose();
            self.open_tabs = new.unwrap_or_else(|error| {
                eprintln!("alp: cannot save the open tabs: {error}");
                None
            });
        }
        if let Some(Err(error)) = self.open_tabs.as_mut().map(|open| open.save(tabs)) {
            eprintln!("alp: cannot save the open tabs: {error}");
        }
    }

    /// Puts the tabs into the archive if this window does not keep them.
    pub fn archive_when_closing(&mut self) {
        #[cfg(windows)]
        if self.crashed {
            // The next window opens them again.
            return;
        }
        let tabs: Vec<TabId> = self.tabs.iter().map(|tab| tab.id).collect();
        if self.archives_when_closing()
            && self.archive(&tabs)
            && let Some(open) = self.open_tabs.take()
        {
            open.delete();
        }
    }

    /// Whether the user has not looked at a tab for as long as the settings say, and Alp knows nothing that needs it.
    fn is_old(&self, index: usize, on_screen: &[usize]) -> bool {
        let Some(hours) = self.settings.get().archive_after else { return false };
        let tab = &self.tabs[index];
        let is_busy = tab.playing || tab.loading || tab.is_recording();
        let is_needed = tab.pinned || is_busy || on_screen.contains(&index) || tab.save().is_none();
        let old = |used| unix_time().saturating_sub(used) >= u64::from(hours) * 60 * 60;
        if is_needed || !old(tab.used) {
            return false;
        }
        let shared = self.linked.as_ref().and_then(|link| {
            let board = link.board();
            let index = board.ids.iter().position(|id| *id == tab.link_id)?;
            board.session.tabs.get(index)
        });
        shared.is_none_or(|other| old(other.used))
    }

    /// Archives the tabs that the user has not looked at for long, if the settings say so. Pages first have to tell that
    /// nothing gets lost with them, such as what the user has typed.
    pub fn archive_old_tabs(&mut self) -> wry::Result<()> {
        self.next_archive_check = Instant::now() + ARCHIVE_CHECK;
        if self.private || self.linked_follower() {
            // Nothing may remember these tabs, so they stay.
            return Ok(());
        }
        let on_screen = self.on_screen();
        for index in &on_screen {
            self.tabs[*index].used = unix_time();
        }
        let mut old = Vec::new();
        for index in (0..self.tabs.len()).filter(|index| self.is_old(*index, &on_screen)) {
            let tab = &self.tabs[index];
            let id = tab.id;
            // One that sleeps has told already.
            let Some(page) = tab.page.as_ref().filter(|_| !tab.sleeping) else {
                old.push(id);
                continue;
            };
            let events = self.factory.proxy.clone();
            let asked = ask_what_it_needs(page, move |answer| {
                if !answer.busy && !answer.opener {
                    let _ = events.send_event(UserEvent::Unneeded(id));
                }
            });
            if let Err(error) = asked {
                eprintln!("alp: cannot ask a page whether it can go: {error}");
            }
        }
        if !old.is_empty() && self.archive(&old) {
            for id in old {
                if let Some(index) = self.position(id) {
                    self.close(index)?;
                }
            }
            self.save_session(false);
        }
        Ok(())
    }

    /// Archives a tab whose page does not need it, unless the user has come back since the question.
    pub fn archive_old_tab(&mut self, id: TabId) -> wry::Result<()> {
        if let Some(index) = self.position(id).filter(|index| self.is_old(*index, &self.on_screen()))
            && self.archive(&[id])
        {
            self.close(index)?;
        }
        Ok(())
    }

    /// When a small window counts as unused, if the settings say so.
    fn expiry(&self) -> Option<Instant> {
        let hours = self.settings.get().small_windows_after.filter(|_| self.small)?;
        Some(self.used_at + Duration::from_secs(u64::from(hours) * 60 * 60))
    }

    /// Whether Alp knows of something that would get lost with this window.
    fn is_window_needed(&self) -> bool {
        let is_busy = |tab: &Tab| tab.playing || tab.loading || tab.is_recording();
        self.factory.window.is_focused()
            || self.tabs.iter().any(is_busy)
            || self.notes.has_unsaved()
            // This includes those that wait for the user to decide about them.
            || self.downloads.list().any(|download| download.state == downloads::State::Running)
    }

    /// Asks the pages of a small window that nobody has used for long whether it can close. Returns when to look again.
    pub fn close_unused_window(&mut self) -> Option<Instant> {
        let due = self.expiry()?.max(self.next_expiry_check);
        if Instant::now() < due {
            return Some(due);
        }
        self.next_expiry_check = Instant::now() + ARCHIVE_CHECK;
        if !self.is_window_needed() {
            let awake = self.tabs.iter().filter(|tab| !tab.sleeping).filter_map(|tab| tab.page.as_ref());
            let pages: Vec<&Page> = awake.collect();
            // How many have not agreed yet.
            let left = Rc::new(Cell::new(pages.len()));
            for page in pages {
                let (left, events) = (left.clone(), self.factory.proxy.clone());
                let asked = ask_what_it_needs(page, move |answer| {
                    if !answer.busy {
                        left.set(left.get() - 1);
                        if left.get() == 0 {
                            let _ = events.send_event(UserEvent::Expired);
                        }
                    }
                });
                if let Err(error) = asked {
                    eprintln!("alp: cannot ask a page whether it can go: {error}");
                }
            }
        }
        Some(self.next_expiry_check)
    }

    /// Whether this small window closes now that its pages agree. They are in the archive then, which the main window
    /// takes from the file.
    pub fn expires(&self) -> bool {
        let tabs: Vec<TabId> = self.tabs.iter().map(|tab| tab.id).collect();
        // The user may have come back since the question.
        self.expiry().is_some_and(|due| due <= Instant::now()) && !self.is_window_needed() && self.archive(&tabs)
    }

    pub fn open_archived(&mut self, url: &str) -> wry::Result<()> {
        let tabs = self.archive.tabs().unwrap_or_default();
        let space = tabs.iter().find(|tab| tab.url == url).map(|tab| tab.space);
        if let Some(space) = space.filter(|id| self.spaces.iter().any(|space| space.id == *id)) {
            self.space = space;
        }
        self.open_tab(Some(url))?;
        // A private window forgets the tab, so the archive keeps it.
        if !self.private
            && let Err(error) = self.archive.remove(url)
        {
            eprintln!("alp: cannot change the archive: {error}");
        }
        Ok(())
    }
}
