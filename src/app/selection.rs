// Copyright (C) 2026 PierrunoYT
// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission under GPLv3 section 7: see LICENSE-EXCEPTION.md.

//! What the user can do with several tabs at once.

use crate::{
    App,
    command::Command,
    session::{FolderId, Space, SpaceId},
    split::{self, Side, Split},
    start::START,
    tab::{Tab, TabId},
};

impl App {
    /// The tabs that the user sees, in their order. Those in closed folders are not among them, unless they use the camera
    /// or microphone.
    fn visible_tabs(&self) -> Vec<TabId> {
        let main = self.split_base();
        let is_open = |id: FolderId| {
            self.folders.iter().filter(|folder| self.is_folder_inside(id, folder.id)).all(|folder| folder.open)
        };
        let shown = self.shown_tabs().into_iter().map(|index| &self.tabs[index]);
        let is_visible = |tab: &&Tab| {
            tab.id == main || tab.is_recording() || !self.has_spaces() || tab.folder.is_none_or(is_open)
        };
        shown.filter(is_visible).map(|tab| tab.id).collect()
    }

    /// The selected tabs, in their order on screen.
    pub fn selected_tabs(&self) -> Vec<TabId> {
        if self.selection.is_empty() || self.selection.space != self.has_spaces().then_some(self.space) {
            return Vec::new();
        }
        self.visible_tabs().into_iter().filter(|id| self.selection.contains(*id)).collect()
    }

    /// Forgets the selected tabs that are gone or out of sight.
    pub fn tidy_selection(&mut self) {
        if !self.selection.is_empty() {
            let left = self.selected_tabs();
            self.selection.keep(left);
        }
    }

    pub fn toggle_selected(&mut self, id: TabId) -> wry::Result<()> {
        self.selection.toggle(id, self.split_base());
        self.selection.space = self.has_spaces().then_some(self.space);
        self.render()
    }

    pub fn select_up_to(&mut self, id: TabId) -> wry::Result<()> {
        self.selection.extend(id, self.split_base(), &self.visible_tabs());
        self.selection.space = self.has_spaces().then_some(self.space);
        self.render()
    }

    /// What the user can do with the selected tabs, in groups.
    pub fn selection_actions(&self) -> Vec<Vec<(String, Command)>> {
        let ids = self.selected_tabs();
        let count = ids.len();
        if count < 2 {
            return Vec::new();
        }
        let tabs: Vec<&Tab> = self.tabs.iter().filter(|tab| ids.contains(&tab.id)).collect();
        // Only the window that keeps its tabs could bring pinned ones back.
        let can_pin = self.keeps_tabs();
        let has_spaces = self.has_spaces();
        let mut groups = Vec::new();

        let mut first = Vec::new();
        if can_pin {
            let pinned = !tabs.iter().all(|tab| tab.pinned);
            let name = if pinned { "Pin" } else { "Unpin" };
            first.push((format!("{name} {count} tabs"), Command::PinTabs { ids: ids.clone(), pinned }));
        }
        let muted = !tabs.iter().all(|tab| tab.muted);
        let name = if muted { "Mute" } else { "Unmute" };
        first.push((format!("{name} {count} tabs"), Command::MuteTabs { ids: ids.clone(), muted }));
        first.push((format!("Copy links to {count} tabs"), Command::CopyTabLinks(ids.clone())));
        if count <= split::MAX_TABS {
            let warning = self.split_warning(ids[0], &ids);
            first.push((format!("Open {count} tabs as split view{warning}"), Command::SplitTabs(ids.clone())));
        }
        groups.push(first);

        let mut close = vec![(format!("Close {count} tabs"), Command::CloseTabs(ids.clone()))];
        if self.can_archive() {
            close.push((format!("Archive {count} tabs"), Command::ArchiveTabs(ids.clone())));
        }
        groups.push(close);

        if has_spaces && can_pin {
            let mut folders = vec![(format!("New folder with {count} tabs"), Command::AddFolder(ids.clone()))];
            if tabs.iter().any(|tab| tab.folder.is_some()) {
                let command = Command::MoveToFolder { ids: ids.clone(), folder: None };
                folders.push((format!("Take {count} tabs out of folders"), command));
            }
            let targets = self.folders.iter().filter(|folder| {
                folder.space == self.space && !tabs.iter().all(|tab| tab.folder == Some(folder.id))
            });
            folders.extend(targets.map(|folder| {
                let name = format!("Move {count} tabs to folder \"{}\"", self.folder_path(folder));
                (name, Command::MoveToFolder { ids: ids.clone(), folder: Some(folder.id) })
            }));
            groups.push(folders);
        }
        // Favorites are in every space.
        if has_spaces && self.spaces.len() > 1 && !tabs.iter().any(|tab| tab.favorite) {
            let spaces = self.spaces.iter().filter(|space| space.id != self.space);
            let entry = |space: &Space| {
                let command = Command::MoveToSpace { ids: ids.clone(), space: space.id };
                (format!("Move {count} tabs to \"{}\"", space.name), command)
            };
            groups.push(spaces.map(entry).collect());
        }
        groups
    }

    /// Goes to the closest other tab if the active one is among these, which are about to go. If there is no other,
    /// that is a new one.
    fn leave_tabs(&mut self, ids: &[TabId]) -> wry::Result<()> {
        let main = self.split_base();
        if !ids.contains(&main) {
            return Ok(());
        }
        let shown = self.shown_tabs();
        let place = shown.iter().position(|index| self.tabs[*index].id == main).unwrap_or_default();
        let (before, behind) = shown.split_at(place);
        // The rest of a split stays on screen.
        let on_screen = self.on_screen();
        let closest = on_screen.iter().chain(behind).chain(before.iter().rev());
        let next = closest.copied().find(|index| {
            let tab = &self.tabs[*index];
            tab.peek_of.is_none() && !ids.contains(&tab.id)
        });
        match next {
            Some(index) => self.select(index),
            None => self.open_tab(Some(START)),
        }
    }

    /// Closes tabs for the user, who may want them back. The window stays.
    pub fn close_tabs(&mut self, ids: &[TabId]) -> wry::Result<()> {
        self.leave_tabs(ids)?;
        // Backwards, so that reopening them puts each in its place.
        for id in ids.iter().rev() {
            if let Some(index) = self.position(*id) {
                self.close_for_user(index)?;
            }
        }
        Ok(())
    }

    pub fn archive_tabs(&mut self, ids: &[TabId]) -> wry::Result<()> {
        if !self.archive(ids) {
            return self.notify("Could not archive the tabs");
        }
        self.close_tabs(ids)
    }

    /// Pins those that are not pinned yet, or unpins all.
    pub fn pin_tabs(&mut self, ids: &[TabId], pinned: bool) -> wry::Result<()> {
        // Each goes behind the other pinned ones, or in front of the rest.
        let ids: Vec<TabId> = if pinned { ids.to_vec() } else { ids.iter().rev().copied().collect() };
        for id in ids {
            if let Some(index) = self.position(id).filter(|index| self.tabs[*index].pinned != pinned) {
                self.toggle_pin(index)?;
            }
        }
        Ok(())
    }

    pub fn move_tabs_to_space(&mut self, ids: &[TabId], space: SpaceId) -> wry::Result<()> {
        let moves = |id: &TabId| {
            let tab = self.position(*id).map(|index| &self.tabs[index]);
            tab.is_some_and(|tab| !tab.favorite && tab.space != space)
        };
        let ids: Vec<TabId> = ids.iter().copied().filter(moves).collect();
        if !self.spaces.iter().any(|other| other.id == space) {
            return Ok(());
        }
        self.leave_tabs(&ids)?;
        for id in ids {
            if let Some(index) = self.position(id) {
                self.move_to_space(index, space)?;
            }
        }
        Ok(())
    }

    /// Moves tabs to a folder of the space on screen, or out of all.
    pub fn move_tabs_to_folder(&mut self, ids: &[TabId], folder: Option<FolderId>) -> wry::Result<()> {
        if folder.is_some_and(|id| !self.folders.iter().any(|folder| folder.id == id)) {
            return Ok(());
        }
        for id in ids {
            if let Some(index) = self.position(*id) {
                self.bring_into(index, self.space)?;
                self.pin(index, false, folder)?;
            }
        }
        Ok(())
    }

    /// Shows only these tabs next to each other.
    pub fn split_tabs(&mut self, ids: &[TabId]) -> wry::Result<()> {
        let ids: Vec<TabId> = ids.iter().copied().filter(|id| self.position(*id).is_some()).collect();
        let [first, others @ ..] = &*ids else { return Ok(()) };
        if others.is_empty() || ids.len() > split::MAX_TABS {
            return Ok(());
        }
        let main = self.split_base();
        let Some(split) = Split::new(vec![*first], false, Vec::new()).with(others, *first, Side::Right) else {
            return Ok(());
        };
        self.show_split(split, *first, others)?;
        // The page that the user was on keeps the keyboard.
        match self.position(main).filter(|_| ids.contains(&main)) {
            Some(index) => self.select(index),
            None => Ok(()),
        }
    }
}
