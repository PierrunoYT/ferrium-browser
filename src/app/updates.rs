// Copyright (C) 2026 PierrunoYT
// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission under GPLv3 section 7: see LICENSE-EXCEPTION.md.

//! What has to happen from time to time, and taking over what other windows have changed.

use std::time::{Duration, Instant};

#[cfg(not(windows))]
use crate::factory::Held;
use crate::{App, command::Panel, factory::TabFactory, platform, tab::Page, version::Checked};

/// How long a page stays only to delete the data of its websites, which the web engine does on its own.
const CLEARING_TIME: Duration = Duration::from_secs(30);
/// How often to look whether the logins of a deleted space are gone.
#[cfg(not(windows))]
const DELETION_CHECK: Duration = Duration::from_secs(1);
/// How often to look for settings that another window has changed, besides when the user comes back to this one.
pub const SETTINGS_CHECK: Duration = Duration::from_secs(60 * 60);

impl App {
    /// Does what has to happen from time to time. Returns when to call this again.
    pub fn update(&mut self) -> Instant {
        self.tidy_selection();
        // A list that another window has removed must not be downloaded again.
        if (Instant::now() >= self.next_settings_check || self.factory.blocker.is_due())
            && let Err(error) = self.reload_settings()
        {
            eprintln!("alp: {error}");
        }
        if Instant::now() >= self.next_archive_check
            && let Err(error) = self.archive_old_tabs()
        {
            eprintln!("alp: {error}");
        }
        let mut next = self.update_blocker().min(self.next_settings_check);
        if self.linked.is_some() {
            if Instant::now() >= self.next_link {
                self.exchange_tabs();
                self.next_link = Instant::now() + Duration::from_millis(300);
            }
            next = next.min(self.next_link);
        }
        self.clearing.retain(|(since, ..)| since.elapsed() < CLEARING_TIME);
        if let Some((since, ..)) = self.clearing.first() {
            next = next.min(*since + CLEARING_TIME);
        }
        #[cfg(not(windows))]
        {
            let due = self.factory.held.borrow().as_ref().map(|held| held.due);
            match due {
                Some(due) if due <= Instant::now() => {
                    if let Err(error) = self.load_held_pages() {
                        eprintln!("alp: {error}");
                    }
                }
                Some(due) => next = next.min(due),
                None => {}
            }
            if let Err(error) = self.finish_deletions() {
                eprintln!("alp: cannot delete the logins of a space: {error}");
            }
            if self.deleting > 0 {
                next = next.min(Instant::now() + DELETION_CHECK);
            }
        }
        if self.settings.get().archive_after.is_some() {
            next = next.min(self.next_archive_check);
        }
        if let Some(due) = self.closing {
            next = next.min(due);
        }
        if let Some(due) = self.close_unused_window() {
            next = next.min(due);
        }
        match self.placement_due {
            Some(due) if due <= Instant::now() => self.save_placement(),
            Some(due) => next = next.min(due),
            None => {}
        }
        #[cfg(windows)]
        {
            if let Err(error) = self.keep_wheel_zoom() {
                eprintln!("alp: {error}");
            }
            if let Some(due) = self.wheel_rests.iter().map(|(.., due)| *due).min() {
                next = next.min(due);
            }
        }
        match self.titles_due {
            Some(due) if due <= Instant::now() => {
                if let Err(error) = self.show_titles() {
                    eprintln!("alp: {error}");
                }
            }
            Some(due) => next = next.min(due),
            None => {}
        }
        match self.icons_due {
            Some(due) if due <= Instant::now() => {
                if let Err(error) = self.show_new_icons() {
                    eprintln!("alp: {error}");
                }
            }
            Some(due) => next = next.min(due),
            None => {}
        }
        match self.fullscreen_note {
            Some(due) if due <= Instant::now() => {
                if let Err(error) = self.note_fullscreen(None).and_then(|()| self.apply_fullscreen()) {
                    eprintln!("alp: {error}");
                }
            }
            Some(due) => next = next.min(due),
            None => {}
        }
        match self.follow_late_focus() {
            Ok(check) => next = check.map_or(next, |check| check.min(next)),
            Err(error) => eprintln!("alp: {error}"),
        }
        #[cfg(windows)]
        match self.check_first_pages() {
            Ok(check) => next = check.map_or(next, |check| check.min(next)),
            Err(error) => eprintln!("alp: {error}"),
        }
        if self.checks_version() || self.latest.is_checking() {
            let (next_check, checked) = self.latest.update();
            next = next.min(next_check);
            if let Err(error) = self.tell_checked(checked) {
                eprintln!("alp: {error}");
            }
        }
        match self.update_installation() {
            Ok(check) => next = check.map_or(next, |check| check.min(next)),
            Err(error) => eprintln!("alp: {error}"),
        }
        #[cfg(windows)]
        match self.update_extensions() {
            Ok(check) => next = check.map_or(next, |check| check.min(next)),
            Err(error) => eprintln!("alp: {error}"),
        }
        match self.update_ai() {
            Ok(check) => next = check.map_or(next, |check| check.min(next)),
            Err(error) => eprintln!("alp: {error}"),
        }
        match self.update_pinned_names() {
            Ok(check) => next = check.map_or(next, |check| check.min(next)),
            Err(error) => eprintln!("alp: {error}"),
        }
        match self.update_summaries() {
            Ok(check) => next = check.map_or(next, |check| check.min(next)),
            Err(error) => eprintln!("alp: {error}"),
        }
        match self.update_moving() {
            Ok(check) => next = check.map_or(next, |check| check.min(next)),
            Err(error) => eprintln!("alp: {error}"),
        }
        match self.update_naming() {
            Ok(check) => next = check.map_or(next, |check| check.min(next)),
            Err(error) => eprintln!("alp: {error}"),
        }
        match self.update_devices() {
            Ok(check) => next = check.map_or(next, |check| check.min(next)),
            Err(error) => eprintln!("alp: {error}"),
        }
        match self.update_import() {
            Ok(check) => next = check.map_or(next, |check| check.min(next)),
            Err(error) => eprintln!("alp: {error}"),
        }
        match self.update_calendar() {
            Ok(check) => next = check.map_or(next, |check| check.min(next)),
            Err(error) => eprintln!("alp: {error}"),
        }
        match self.let_tabs_sleep() {
            Ok(check) => next = check.map_or(next, |check| check.min(next)),
            Err(error) => eprintln!("alp: {error}"),
        }
        match self.update_cards() {
            Ok(check) => next = check.map_or(next, |check| check.min(next)),
            Err(error) => eprintln!("alp: {error}"),
        }
        match self.update_details() {
            Ok(check) => next = check.map_or(next, |check| check.min(next)),
            Err(error) => eprintln!("alp: {error}"),
        }
        match self.update_live() {
            Ok(check) => next = check.map_or(next, |check| check.min(next)),
            Err(error) => eprintln!("alp: {error}"),
        }
        match self.update_picker() {
            Ok(picker) => picker.map_or(next, |picker| picker.min(next)),
            Err(error) => {
                eprintln!("alp: {error}");
                self.picker = None;
                next
            }
        }
    }

    /// Shows what a check for a new version has found.
    fn tell_checked(&self, checked: Checked) -> wry::Result<()> {
        if checked == Checked::Nothing {
            return Ok(());
        }
        self.render()?;
        let Checked::ForUser { has_answer } = checked else { return Ok(()) };
        let answer = match self.latest.newer() {
            _ if !has_answer => "Could not find out the latest version. Try again later.".to_owned(),
            None => "You have the latest version".to_owned(),
            Some(number) if self.offered_version().is_some() => format!("Alp {number} is available"),
            Some(number) => format!("Alp {number} is available. Install it in the window that keeps your tabs."),
        };
        self.notify(&answer)
    }

    /// Helps new tabs whose page does not start. Returns when to call this again.
    #[cfg(windows)]
    fn check_first_pages(&mut self) -> wry::Result<Option<Instant>> {
        let (mut next, mut failed) = (None::<Instant>, None);
        for (index, tab) in self.tabs.iter_mut().enumerate() {
            let Some(Page { hooks, .. }) = &tab.page else { continue };
            match platform::check_first(hooks) {
                platform::FirstLoad::Started => {}
                platform::FirstLoad::Waiting(due) => next = Some(next.map_or(due, |next| next.min(due))),
                platform::FirstLoad::Failed => {
                    tab.loading = false;
                    failed = Some(index);
                }
            }
        }
        if failed.is_some() {
            self.render()?;
        }
        if failed == Some(self.active) {
            self.notify("This page did not open. Press Enter in the address bar to try again.")?;
        }
        Ok(next)
    }

    /// Loads the pages that have waited for the ad blocker since the start.
    #[cfg(not(windows))]
    pub fn load_held_pages(&mut self) -> wry::Result<()> {
        let Some(Held { pages, .. }) = self.factory.held.take() else { return Ok(()) };
        for (id, url) in pages {
            let Some(index) = self.position(id) else { continue };
            let tab = &mut self.tabs[index];
            let Some(Page { webview, hooks }) = &tab.page else { continue };
            platform::apply_filter(webview, hooks, &self.factory.blocker, &url);
            webview.load_url(&url)?;
            // The start page that was there before may have replaced this.
            tab.pending = Some(url);
        }
        self.render()
    }

    /// Takes over the settings, bookmarks and history that another window has changed.
    pub fn reload_settings(&mut self) -> wry::Result<()> {
        self.next_settings_check = Instant::now() + SETTINGS_CHECK;
        self.reload_model()?;
        self.reload_calendar()?;
        let before = self.settings.get();
        self.settings.reload();
        let settings = self.settings.get();
        let bookmarks_changed = self.bookmarks.reload().unwrap_or_else(|error| {
            eprintln!("alp: cannot read the bookmarks: {error}");
            false
        });
        let history_changed = self.histories.reload();
        if bookmarks_changed || history_changed || settings.search != before.search {
            self.fill_start_pages()?;
        }
        if bookmarks_changed || settings.bookmarks_bar != before.bookmarks_bar {
            self.fill_bookmarks_bar()?;
        }
        let searches_changed = self.searches.reload();
        let shortcuts_changed = self.shortcuts.reload();
        if shortcuts_changed {
            self.update_menu_bar();
        }
        if settings != before || searches_changed || shortcuts_changed {
            self.refresh_settings()?;
        }
        if bookmarks_changed && self.panel == Some(Panel::Bookmarks) {
            self.call_shell("refreshPanel", &())?;
        }
        if history_changed && self.panel == Some(Panel::History) {
            self.call_shell("refreshPanel", &())?;
        }
        if settings.sidebar != before.sidebar {
            self.show_right_tabs()?;
        }
        if settings.color_toolbar && !before.color_toolbar {
            self.ask_for_color(self.active)?;
        }
        if (settings.sidebar, settings.sidebar_width) != (before.sidebar, before.sidebar_width) {
            self.apply_fullscreen()?;
        }
        let zoom_changed = self.zoom_levels.reload();
        if zoom_changed {
            self.tabs.iter().try_for_each(|tab| self.apply_zoom(tab))?;
        }
        if self.factory.blocker.boosts.reload() {
            self.apply_filter();
        }
        let blocker_changed = self.factory.blocker.reload();
        if blocker_changed {
            self.apply_filter();
            if self.panel == Some(Panel::AdBlocking) {
                self.show_blocker_settings()?;
                self.call_shell("refreshPanel", &())?;
            }
        }
        self.update_anywhere();
        let changed = bookmarks_changed || blocker_changed || zoom_changed || settings != before;
        if changed { self.render() } else { Ok(()) }
    }

    /// A private window leaves this to the others.
    pub fn checks_version(&self) -> bool {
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
                eprintln!("alp: {error}");
            }
        }
        next
    }
}
