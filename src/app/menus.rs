// Copyright (C) 2026 PierrunoYT
// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission under GPLv3 section 7: see LICENSE-EXCEPTION.md.

//! The menus of a tab, a folder and the site on screen.

use crate::{
    App, MenuEntry, capture,
    command::{Command, Panel},
    session::{Folder, FolderId, SpaceId},
};

impl App {
    pub fn show_site_menu(&self) {
        let tab = &self.tabs[self.active];
        let Some(url) = tab.lasting_url().filter(|url| url.starts_with("http")) else { return };
        let entry = |text: &'static str, enabled, command| Some(MenuEntry { text: text.into(), enabled, command });
        let blocker = &self.factory.blocker;
        let is_blocking = blocker.is_active_on(&url);
        let ads = if is_blocking { "Allow ads on this site" } else { "Block ads on this site" };
        let size = (self.zoom_levels.get(&tab.url) * 100.0).round();
        let entries = vec![
            entry("Hide an element of this page", is_blocking, Command::PickElement),
            entry(ads, blocker.is_enabled(), Command::ToggleBlocking),
            entry("Change the look of this site", true, Command::TogglePanel(Panel::Boost)),
            None,
            entry("Capture an area", true, Command::Capture(capture::Kind::Area)),
            entry("Capture what is visible", true, Command::Capture(capture::Kind::Visible)),
            entry("Capture the whole page", true, Command::Capture(capture::Kind::Whole)),
            None,
            entry("Larger", true, Command::ZoomIn),
            entry("Smaller", true, Command::ZoomOut),
            Some(MenuEntry {
                text: format!("Normal size (now {size} %)").into(),
                enabled: size != 100.0,
                command: Command::ZoomReset,
            }),
            None,
            entry("Copy address", true, Command::CopyAddress { markdown: false }),
            entry("Copy address as Markdown", true, Command::CopyAddress { markdown: true }),
            entry("Copy link to the selected text", true, Command::CopyQuote),
            None,
            entry("Reload without cache", true, Command::ReloadWithoutCache),
            entry("Developer tools", true, Command::ShowDeveloperTools),
            #[cfg(windows)]
            entry("Source of this page", true, Command::ViewSource),
            None,
            // The other systems ask every time.
            #[cfg(windows)]
            entry("Ask again for camera, location and others", true, Command::ForgetPermissions),
            entry("Delete cookies and data of this site", true, Command::ClearThisSite),
        ];
        self.factory.host.show_menu(&self.factory.window, entries);
    }

    /// Shows the spaces where this one can become a folder.
    pub fn show_folder_places(&self, id: SpaceId) {
        let targets = self.spaces.iter().filter(|space| space.id != id).map(|space| {
            let warning = self.logins_warning(id, Some(space.id));
            let text = format!("Folder in \"{}\"{warning}", space.name).into();
            Some(MenuEntry { text, enabled: true, command: Command::SpaceToFolder { id, target: space.id } })
        });
        self.factory.host.show_menu(&self.factory.window, targets.collect());
    }

    pub fn show_folder_menu(&self, id: FolderId) {
        let entry = |text: String, command| Some(MenuEntry { text: text.into(), enabled: true, command });
        let Some(folder) = self.folders.iter().find(|folder| folder.id == id) else { return };
        let mut entries = vec![
            entry("Rename folder".into(), Command::AskForFolderName(id)),
            entry("New folder inside".into(), Command::AddFolderInside(id)),
            entry("Copy links to its tabs".into(), Command::CopyLinks(Some(id))),
            entry("Copy folder to share".into(), Command::ShareFolder(id)),
            entry(format!("Turn into a space{}", self.logins_warning(folder.space, None)), Command::FolderToSpace(id)),
            entry("Remove folder, keep its tabs".into(), Command::RemoveFolder(id)),
        ];
        let is_target = |other: &&Folder| {
            other.space == folder.space && folder.parent != Some(other.id) && !self.is_folder_inside(other.id, id)
        };
        let mut targets: Vec<_> = self.folders.iter().filter(is_target).map(|other| {
            let text = format!("Move into \"{}\"", self.folder_path(other));
            entry(text, Command::MoveFolder { id, parent: Some(other.id) })
        }).collect();
        if folder.parent.is_some() {
            targets.insert(0, entry("Take out of folder".into(), Command::MoveFolder { id, parent: None }));
        }
        if !targets.is_empty() {
            entries.push(None);
            entries.append(&mut targets);
        }
        self.factory.host.show_menu(&self.factory.window, entries);
    }

    /// Shows what the user can do with all selected tabs.
    pub fn show_selection_menu(&self) {
        let mut entries = Vec::new();
        for group in self.selection_actions() {
            if !entries.is_empty() {
                entries.push(None);
            }
            let entry = |(text, command): (String, _)| Some(MenuEntry { text: text.into(), enabled: true, command });
            entries.extend(group.into_iter().map(entry));
        }
        self.factory.host.show_menu(&self.factory.window, entries);
    }

    pub fn show_tab_menu(&self, index: usize) {
        let tab = &self.tabs[index];
        let entry = |text: &'static str, enabled, command| Some(MenuEntry { text: text.into(), enabled, command });
        let named = |text: String, command| Some(MenuEntry { text: text.into(), enabled: true, command });
        let id = tab.id;
        let mute = if tab.muted { "Unmute tab" } else { "Mute tab" };
        let pin = if tab.pinned { "Unpin tab" } else { "Pin tab" };
        let has_spaces = self.has_spaces();
        // Only the window that keeps its tabs could bring a pinned one back.
        let can_pin = self.keeps_tabs() && (tab.pinned || tab.save().is_some());
        let other = if self.can_archive() { "Archive other tabs" } else { "Close other tabs" };
        let right = match (self.can_archive(), has_spaces) {
            (true, _) => "Archive tabs below",
            (false, true) => "Close tabs below",
            (false, false) => "Close tabs to the right",
        };
        let mut entries = vec![
            entry(pin, can_pin, Command::TogglePin(id)),
            entry("Duplicate tab", tab.save().is_some(), Command::DuplicateTab(Some(id))),
            entry(mute, true, Command::ToggleMute(Some(id))),
            None,
            entry("Close tab", true, Command::CloseTab(id)),
            entry(other, !self.others(index, false).is_empty(), Command::CloseOtherTabs(id)),
            entry(right, !self.others(index, true).is_empty(), Command::CloseTabsToRight(id)),
            None,
            entry("Reopen closed tab", self.steps.has_closed(), Command::ReopenTab),
        ];
        if tab.pinned {
            entries.extend([
                None,
                entry("Back to pinned page", tab.is_away(), Command::BackToPinned(id)),
                entry("Pin this page instead", tab.page_to_pin().is_some(), Command::ReplacePinned(id)),
            ]);
        }
        entries.push(None);
        if let Some(split) = self.shown_split(id) {
            let turn = if split.stacked { "Put split view side by side" } else { "Stack split view" };
            entries.extend([
                entry("Leave split view", true, Command::LeaveSplit(id)),
                entry(turn, true, Command::TurnSplit(id)),
            ]);
        } else {
            entries.push(Some(MenuEntry {
                text: format!("Show next to the active tab{}", self.split_warning(self.split_base(), &[id])).into(),
                enabled: index != self.active,
                command: Command::SplitWith(id),
            }));
        }
        if has_spaces && can_pin {
            let favorite = if tab.favorite { "Remove from favorites" } else { "Add to favorites" };
            entries.extend([None, entry(favorite, true, Command::ToggleFavorite(id))]);
            entries.push(entry("New folder with this tab", true, Command::AddFolder(vec![id])));
            entries.push(entry("Change name and icon", true, Command::AskForTabName(Some(id))));
            if tab.folder.is_some() {
                entries.push(entry("Take out of folder", true, Command::MoveToFolder { ids: vec![id], folder: None }));
            }
            let folders = self.folders.iter().filter(|folder| folder.space == self.space);
            entries.extend(folders.filter(|folder| tab.folder != Some(folder.id)).map(|folder| {
                named(
                    format!("Move to folder \"{}\"", self.folder_path(folder)),
                    Command::MoveToFolder { ids: vec![id], folder: Some(folder.id) },
                )
            }));
        }
        if has_spaces && !tab.favorite && self.spaces.len() > 1 {
            entries.push(None);
            entries.extend(self.spaces.iter().filter(|space| space.id != tab.space).map(|space| {
                named(format!("Move to \"{}\"", space.name), Command::MoveToSpace { ids: vec![id], space: space.id })
            }));
        }
        entries.push(None);
        entries.push(entry("Move to a new window", self.can_move_to_new(index), Command::MoveToNewWindow(Some(id))));
        if self.can_move_to_main() {
            entries.push(entry("Move to the main window", self.can_move(index), Command::MoveToMain(Some(id))));
        }
        self.factory.host.show_menu(&self.factory.window, entries);
    }
}
