// Copyright (C) 2026 PierrunoYT
// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission under GPLv3 section 7: see LICENSE-EXCEPTION.md.

//! Spaces, and what websites keep in them.

use std::time::Instant;

use wry::WebView;

use crate::{
    App, UserEvent, platform,
    session::{self, Folder, FolderId, SessionFile, Space, SpaceId, logins_in},
    start::START,
    tab::{Tab, TabId},
    unix_time,
};

impl App {
    /// Whether the sidebar shows one space at a time. The tabs at the top belong to all of them.
    pub fn has_spaces(&self) -> bool {
        self.settings.get().sidebar && !self.small
    }

    pub fn select_space(&mut self, space: SpaceId) -> wry::Result<()> {
        if self.space == space || !self.spaces.iter().any(|other| other.id == space) {
            return Ok(());
        }
        self.space = space;
        let last = self.last_tabs.get(&space).and_then(|id| self.position(*id));
        let is_here = |index: &usize| self.tabs[*index].favorite || self.tabs[*index].space == space;
        let own = || self.shown_tabs().into_iter().find(|index| !self.tabs[*index].favorite);
        match last.filter(is_here).or_else(own) {
            Some(index) => self.select(index),
            None => {
                self.open_tab(Some(START))?;
                self.focus_address()
            }
        }
    }

    pub fn take_space_number(&mut self) -> SpaceId {
        // The data of a deleted space may still be there, so its number must not come back. The time makes sure of
        // that even if the file with the last number was lost.
        let id = self.next_space.max(unix_time() as SpaceId);
        self.next_space = id + 1;
        id
    }

    pub fn add_space(&mut self) -> wry::Result<()> {
        if !self.require_sidebar()? {
            return Ok(());
        }
        let id = self.take_space_number();
        self.spaces.push(Space::new(id, format!("Space {}", self.spaces.len() + 1)));
        self.ask_for_space(id)
    }

    /// Shows a space and lets the user change it.
    pub fn ask_for_space(&mut self, id: SpaceId) -> wry::Result<()> {
        self.select_space(id)?;
        self.focus_shell()?;
        self.call_shell("editSpace", &id)
    }

    pub fn edit_space(&mut self, mut changed: Space) -> wry::Result<()> {
        let id = changed.id;
        let Some(place) = self.spaces.iter().position(|space| space.id == id) else { return Ok(()) };
        let space = &self.spaces[place];
        if !self.has_own_logins {
            changed.own_logins = space.own_logins;
            changed.shared_profile = space.shared_profile;
        } else if let Some(profile) = changed.shared_profile
            && (changed.own_logins || profile == id || !Space::keeps_profile(&self.spaces, profile))
        {
            // A stale editor must not reopen a deleted profile.
            self.call_shell("editSpace", &id)?;
            return self.notify("Choose an available profile");
        }
        changed.had_logins = space.had_logins || space.own_logins || changed.own_logins;
        // The toolbar may not know it yet.
        changed.key.clone_from(&space.key);
        let previous = std::mem::replace(&mut self.spaces[place], changed);
        if previous.profile() != self.spaces[place].profile() {
            // All pages at once, as some with the old logins and some with the new ones would mix them up.
            let prepare = |index| self.prepare_logins(index).map(|new| Some((index, new?))).transpose();
            let prepared: wry::Result<Vec<_>> = (0..self.tabs.len()).filter_map(prepare).collect();
            match prepared {
                Ok(prepared) => {
                    for (index, new) in prepared {
                        self.change_logins(index, new)?;
                    }
                }
                Err(error) => {
                    eprintln!("alp: cannot change the profile of a space: {error}");
                    self.spaces[place] = previous;
                    self.render()?;
                    // The form still shows what the user wanted.
                    self.call_shell("editSpace", &id)?;
                    return self.notify("Could not change the profile of this space");
                }
            }
            let unused = previous.unused_profiles(&self.spaces);
            self.deleted_spaces.extend(&unused);
            self.release_profiles(unused)?;
        }
        self.render()?;
        self.refresh_settings()
    }

    /// Closes the tabs of a space for the user, except for the last space.
    pub fn remove_space(&mut self, id: SpaceId) -> wry::Result<()> {
        let Some(place) = self.spaces.iter().position(|space| space.id == id) else { return Ok(()) };
        if self.spaces.len() == 1 {
            return Ok(());
        }
        if self.space == id {
            let next = if place == 0 { 1 } else { place - 1 };
            self.select_space(self.spaces[next].id)?;
        }
        // Those that every space shows stay.
        let is_here = |tab: &&Tab| tab.space == id && !tab.favorite;
        let tabs: Vec<TabId> = self.tabs.iter().filter(is_here).map(|tab| tab.id).collect();
        for tab in tabs.into_iter().rev() {
            if let Some(index) = self.position(tab) {
                self.close_for_user(index)?;
            }
        }
        // If something fails, the next start tries again.
        let logins = self.drop_space(id);
        // Other windows have spaces of their own, but the rules are those of the main one.
        if self.session.is_some()
            && let Err(error) = self.routes.keep(|space| space != id)
        {
            eprintln!("alp: cannot change the rules for links: {error}");
        }
        for index in 0..self.tabs.len() {
            // Favorites of that space.
            self.use_logins_of_space(index)?;
        }
        self.render()?;
        self.refresh_settings()?;
        self.release_profiles(logins)
    }

    /// Only delete unreferenced profiles once the new choices are safely on disk.
    fn release_profiles(&mut self, unused: Vec<SpaceId>) -> wry::Result<()> {
        // Other linked windows may still be closing pages with these logins. Retry on the next start.
        if unused.is_empty() || !self.has_own_logins || !self.save_session(false) || self.linked.is_some() {
            return Ok(());
        }
        for profile in unused {
            if self.steps.can_restore_profile(profile) {
                continue;
            }
            // WebKit can empty a store it has used, but only delete it at the next start.
            #[cfg(target_os = "macos")]
            {
                self.histories.remove_profile(profile)?;
                self.clear_unused_logins(Some(profile))?;
            }
            #[cfg(not(target_os = "macos"))]
            self.delete_logins(profile)?;
        }
        Ok(())
    }

    /// A space can leave behind its own profile and the last reference to somebody else's.
    pub fn drop_space(&mut self, id: SpaceId) -> Vec<SpaceId> {
        let Some(index) = self.spaces.iter().position(|space| space.id == id) else { return Vec::new() };
        let removed = self.spaces.remove(index);
        let logins = removed.unused_profiles(&self.spaces);
        self.deleted_spaces.extend(&logins);
        self.folders.retain(|folder| folder.space != id);
        self.last_tabs.remove(&id);
        for tab in self.tabs.iter_mut().filter(|tab| tab.space == id) {
            tab.space = self.space;
        }
        logins
    }

    /// Makes a space of a folder, with its tabs and the folders inside, and shows it.
    pub fn folder_to_space(&mut self, id: FolderId) -> wry::Result<()> {
        let Some(folder) = self.folders.iter().find(|folder| folder.id == id) else { return Ok(()) };
        let (name, is_live) = (folder.name.clone(), folder.github.is_some());
        let inside = self.folders.iter().map(|folder| folder.id).filter(|other| self.is_folder_inside(*other, id));
        let inside: Vec<FolderId> = inside.collect();
        let space = self.take_space_number();
        self.spaces.push(Space::new(space, name.clone()));
        let main = self.position(self.split_base()).expect("the active tab is there");
        let mut first = None;
        for (index, tab) in self.tabs.iter_mut().enumerate() {
            if tab.folder.is_some_and(|folder| inside.contains(&folder)) {
                tab.space = space;
                // A space cannot show pull requests, so a folder with those stays one.
                tab.folder.take_if(|folder| *folder == id && !is_live);
                first.get_or_insert(index);
            }
        }
        for folder in self.folders.iter_mut().filter(|folder| inside.contains(&folder.id)) {
            folder.space = space;
            folder.parent.take_if(|parent| folder.id == id || *parent == id && !is_live);
        }
        self.folders.retain(|folder| folder.id != id || is_live);
        session::arrange_folders(&mut self.folders);
        for index in 0..self.tabs.len() {
            let Tab { id, space, favorite, .. } = self.tabs[index];
            if !favorite && self.has_split_outside(id, space) {
                self.leave_split(id);
            }
        }
        if self.tabs[main].space == space && !self.tabs[main].favorite {
            self.space = space;
        }
        for index in 0..self.tabs.len() {
            self.use_logins_of_space(index)?;
        }
        if self.space == space {
            self.select(main)
        } else if first.is_some() {
            self.select_space(space)
        } else {
            // Showing it would open a tab there.
            self.render()?;
            self.refresh_settings()?;
            self.notify(&format!("Made the space \"{name}\""))
        }
    }

    /// Makes a folder of a space in another one. Its tabs that are not pinned go there, too, but not into the folder.
    pub fn space_to_folder(&mut self, id: SpaceId, target: SpaceId) -> wry::Result<()> {
        let name = |id: SpaceId| self.spaces.iter().find(|space| space.id == id).map(|space| space.name.clone());
        let (Some(name), Some(_)) = (name(id).filter(|_| id != target), name(target)) else { return Ok(()) };
        let folder = self.take_folder_number();
        for inside in self.folders.iter_mut().filter(|folder| folder.space == id) {
            inside.space = target;
            inside.parent.get_or_insert(folder);
        }
        self.folders.push(Folder::new(folder, target, name, None));
        session::arrange_folders(&mut self.folders);
        for tab in self.tabs.iter_mut().filter(|tab| tab.space == id && !tab.favorite) {
            tab.space = target;
            if tab.pinned {
                tab.folder.get_or_insert(folder);
            }
        }
        if self.space == id {
            self.space = target;
            self.last_tabs.insert(target, self.split_base());
        }
        // Its logins stay until the next start, so that undoing this brings them back. So do the rules for links.
        self.drop_space(id);
        for index in 0..self.tabs.len() {
            self.use_logins_of_space(index)?;
        }
        // A favorite may be in a split view of that space.
        self.show_beside()?;
        self.layout()?;
        self.render()?;
        self.refresh_settings()
    }

    /// Warns before tabs move from one space to another, or a new one, where websites know the user differently.
    pub fn logins_warning(&self, from: SpaceId, to: Option<SpaceId>) -> &'static str {
        let is_other = self.logins_of(from) != to.and_then(|to| self.logins_of(to));
        if is_other { ", with other cookies and logins" } else { "" }
    }

    /// Deletes the data of the websites in a space that has no page now, or in all those without their own logins.
    fn clear_unused_logins(&mut self, space: Option<SpaceId>) -> wry::Result<()> {
        self.open_hidden_page(space)?;
        let (.., page) = self.clearing.last().expect("the page is there now");
        platform::clear_site_data(&page.webview)
    }

    /// Adds an empty page with these logins to `clearing`, for what the web engine only does through a page.
    pub fn open_hidden_page(&mut self, space: Option<SpaceId>) -> wry::Result<()> {
        let page = self.factory.build_page(self.factory.new_id(), None, None, space)?;
        // Nobody should see it or type there.
        page.webview.set_visible(false)?;
        let focused =
            if self.shell_focused.get() { &self.factory.shell } else { self.tabs[self.active].webview() };
        self.focus_webview(focused)?;
        self.clearing.push((Instant::now(), space, page));
        Ok(())
    }

    /// The logins that websites have kept apart for spaces, also if the user has turned that off again.
    fn used_logins(&self) -> Vec<SpaceId> {
        if self.has_own_logins { logins_in(&self.spaces) } else { Vec::new() }
    }

    /// The same for all windows, as only the main one knows the spaces of the user. Includes those of deleted spaces
    /// that undoing something could still bring back.
    fn all_used_logins(&self) -> wry::Result<Vec<SpaceId>> {
        if self.session.is_some() {
            let mut spaces = self.used_logins();
            spaces.extend(self.deleted_spaces.iter().filter(|id| self.steps.can_restore_profile(**id)));
            return Ok(spaces);
        }
        match platform::profile_dir().filter(|_| platform::has_own_logins(&self.factory.shell)) {
            Some(folder) => Ok(SessionFile::logins(&folder)?),
            None => Ok(Vec::new()),
        }
    }

    /// Deletes what websites have kept in a space with its own logins. Its pages must be gone.
    pub fn delete_logins(&mut self, space: SpaceId) -> wry::Result<()> {
        self.histories.remove_profile(space)?;
        // Deleting the profile would end the downloads of closed pages. Wait for the next start.
        #[cfg(windows)]
        if !self.closed_pages.is_empty() {
            return Ok(());
        }
        #[cfg(not(target_os = "macos"))]
        self.clearing.retain(|(_, profile, _)| *profile != Some(space));
        #[cfg(windows)]
        {
            // WebView2 only deletes a profile through one of its pages.
            self.open_hidden_page(Some(space))?;
            let (.., page) = self.clearing.pop().expect("the page is there now");
            platform::delete_logins(&page.webview)?;
            self.deleted_spaces.retain(|deleted| *deleted != space);
        }
        #[cfg(target_os = "linux")]
        self.factory.own_contexts.borrow_mut().remove(&space);
        #[cfg(not(windows))]
        {
            self.deleting += 1;
            platform::delete_logins(space, self.deletions.0.clone());
        }
        Ok(())
    }

    /// Takes note of the logins that are gone, and tries again with those that were still in use.
    #[cfg(not(windows))]
    pub fn finish_deletions(&mut self) -> wry::Result<()> {
        while let Ok((space, is_gone)) = self.deletions.1.try_recv() {
            self.deleting -= 1;
            if is_gone {
                self.deleted_spaces.retain(|deleted| *deleted != space);
                self.save_session(false);
            } else if self.deletion_tries > 0 {
                self.deletion_tries -= 1;
                self.delete_logins(space)?;
            }
        }
        Ok(())
    }

    /// The address and page of the active tab, if it shows a website.
    pub fn active_site(&self) -> Option<(url::Url, &WebView)> {
        let tab = &self.tabs[self.active];
        let url = url::Url::parse(&tab.lasting_url()?).ok()?;
        matches!(url.scheme(), "http" | "https").then_some((url, tab.webview()))
    }

    pub fn clear_this_site(&self) -> wry::Result<()> {
        let Some((url, page)) = self.active_site() else { return Ok(()) };
        let proxy = self.factory.proxy.clone();
        let tell = move |result| {
            let _ = proxy.send_event(UserEvent::SiteDataDeleted(result));
        };
        if let Err(error) = platform::clear_data_of_site(page, &url, tell) {
            let _ = self.factory.proxy.send_event(UserEvent::SiteDataDeleted(Err(error.to_string())));
        }
        Ok(())
    }

    /// Deletes the cookies and other data of all websites, in every space.
    pub fn clear_site_data(&mut self) -> wry::Result<()> {
        if self.private {
            return platform::clear_site_data(self.tabs[self.active].webview());
        }
        self.forget_mail(None)?;
        // All pages without own logins share their data. On Windows, the toolbar has a profile of its own.
        let spaces = self.all_used_logins()?.into_iter().map(Some);
        for space in std::iter::once(None).chain(spaces) {
            let open = self.tabs.iter().filter(|tab| tab.logins == space).find_map(|tab| tab.page.as_ref());
            match open {
                Some(page) => platform::clear_site_data(&page.webview)?,
                None => self.clear_unused_logins(space)?,
            }
        }
        Ok(())
    }

    /// Puts a favorite, which was in all spaces, into the one where the user sees it.
    pub fn bring_into(&mut self, index: usize, space: SpaceId) -> wry::Result<()> {
        self.tabs[index].space = space;
        let id = self.tabs[index].id;
        if self.has_split_outside(id, space) {
            self.leave_split(id);
        }
        self.use_logins_of_space(index)
    }

    pub fn move_to_space(&mut self, index: usize, space: SpaceId) -> wry::Result<()> {
        let tab = &self.tabs[index];
        if tab.favorite || tab.space == space || !self.spaces.iter().any(|other| other.id == space) {
            return Ok(());
        }
        let id = tab.id;
        if self.behind_peek() == Some(index) {
            // This closes the page in front.
            self.select(index)?;
        }
        let Some(index) = self.position(id) else { return Ok(()) };
        if index == self.active {
            let behind = self.behind_peek();
            // A page that the user only had a look at becomes a tab.
            self.tabs[index].peek_of = None;
            match behind {
                Some(behind) => self.select(behind)?,
                // This space goes on with another tab.
                None => {
                    self.leave(index)?;
                }
            }
        }
        let index = self.position(id).expect("leaving a tab does not close it");
        let was_beside = self.on_screen().contains(&index);
        self.leave_split(id);
        self.tabs[index].space = space;
        self.tabs[index].folder = None;
        self.use_logins_of_space(index)?;
        if was_beside {
            self.show_pages()?;
            self.layout()?;
        }
        self.render()
    }
}
