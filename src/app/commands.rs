// Copyright (C) 2026 PierrunoYT
// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission under GPLv3 section 7: see LICENSE-EXCEPTION.md.

//! What each `Command` does.

use std::{
    borrow::Cow,
    time::{Duration, Instant, SystemTime, UNIX_EPOCH},
};

use crate::{
    App, address, calculator,
    bookmarks::Bookmark,
    boosts,
    command::{Command, Panel},
    history::{self, History},
    icons::{self, Receiver},
    launch::Kind,
    links, notes, platform,
    session::{self, SavedTab},
    share,
    shell::{EditedTab, Offer, SuggestedPage, Suggestions},
    shortcuts::{self, Choice},
    split::{self, Side},
    start::START,
    tab::{Page, Tab, TabId},
    undo::Step,
    unix_time, zoom,
};

/// How long after the toolbar gets the keyboard it may tell of the press that has done this.
const PRESS: Duration = Duration::from_millis(200);

impl App {
    /// Does what the user wants, and remembers how to undo it. Returns `false` once no tabs are left.
    pub fn run(&mut self, command: Command) -> wry::Result<bool> {
        self.settle_focus()?;
        let is_about_card = matches!(
            command,
            Command::ShowCard(_)
                | Command::MouseOnCard(_)
                | Command::MouseOnTarget(_)
                | Command::ResizeCard { .. }
                | Command::BarReady
        );
        if !is_about_card {
            self.hide_card()?;
        }
        if command.manages_spaces() && self.linked_follower() {
            self.notify("Change spaces and folders in the main window")?;
            return Ok(true);
        }
        let moves = matches!(
            command,
            Command::MoveActiveTab { .. }
                | Command::MoveToSpace { .. }
                | Command::MoveToFolder { .. }
                | Command::TogglePin(_)
                | Command::PinTabs { .. }
                | Command::ToggleFavorite(_)
                | Command::AddFolder(_)
                | Command::AddFolderInside(_)
                | Command::MoveFolder { .. }
                | Command::RemoveFolder(_)
                | Command::FolderToSpace(_)
                | Command::SpaceToFolder { .. }
        );
        let drags = matches!(command, Command::MoveTabs { .. });
        let was_welcome = self.panel == Some(Panel::Welcome);
        // Already now, as a tab gets another ID when it moves to other logins.
        if drags {
            self.steps.start_drag(self.arrangement());
        } else if moves {
            self.steps.start_move(self.arrangement());
        }
        let goes_on = self.execute(command);
        // Whatever the user does to leave it. Addresses from outside and crashes do not come through here.
        if was_welcome && self.panel != Some(Panel::Welcome) {
            self.note_welcome(false);
        }
        if drags || moves {
            self.steps.finish_move(&self.arrangement(), self.next_folder);
        }
        let closed = std::mem::take(&mut self.closed_now);
        if !closed.is_empty() {
            self.steps.add(Step::Close(closed));
        }
        goes_on
    }

    fn execute(&mut self, command: Command) -> wry::Result<bool> {
        // These act on the page, so show it.
        if matches!(
            command,
            Command::Navigate(_)
                | Command::Translate
                | Command::Back
                | Command::Forward
                | Command::Reload
                | Command::ReloadWithoutCache
                | Command::Print
                | Command::PickElement
                | Command::ToggleFullscreen
        ) {
            self.hide_panel()?;
        }
        if matches!(command, Command::Navigate(_) | Command::Reload | Command::ReloadWithoutCache) {
            self.tabs[self.active].failed = None;
        }
        if command == Command::Ready && self.fullscreen_note.is_some() {
            // The toolbar crashed while it showed the note.
            self.note_fullscreen(Some(self.tabs[self.active].id))?;
        }
        if command == Command::Ready {
            self.icons.restarted(Receiver::Toolbar);
            // The toolbar may have crashed while it waited for keys.
            self.record_shortcut(false);
            self.renew_calendar();
            self.fill_bookmarks_bar()?;
        }
        let shown = self.shown_tabs();
        let main = self.behind_peek().unwrap_or(self.active);
        let place = shown.iter().position(|index| *index == main).unwrap_or_default();
        // The tab next to the active one, where the first one follows the last one.
        let neighbor = |backwards| {
            let count = shown.len().max(1);
            shown.get((place + if backwards { count - 1 } else { 1 }) % count).copied()
        };
        let page = self.tabs[self.active].webview();
        match command {
            Command::Ready => match self.panel {
                // Opened while the toolbar was loading, which may have missed its content.
                Some(panel) => self.show_panel(panel)?,
                None => {
                    self.render()?;
                    if self.shell_focused.get() {
                        self.focus_webview(&self.factory.shell)?;
                        self.call_shell("startTyping", &())?;
                    }
                }
            },
            Command::NewTab if self.has_spaces() => {
                if self.command_bar.is_some() {
                    self.close_command_bar()?;
                    self.focus_page()?;
                } else {
                    self.hide_panel()?;
                    self.open_command_bar()?;
                }
            }
            Command::PressNewTab => {
                // The press takes the keyboard from the command bar, which may have closed it already.
                let left = self.command_bar_left.take();
                self.new_tab_closes = self.command_bar.is_some() || left.is_some_and(|left| left.elapsed() < PRESS);
            }
            Command::ClickNewTab => {
                if !std::mem::take(&mut self.new_tab_closes) {
                    return self.run(Command::NewTab);
                }
                self.close_command_bar()?;
                self.focus_page()?;
            }
            Command::NewTab | Command::OpenStartPage => {
                self.open_tab(Some(START))?;
                self.focus_address()?;
            }
            Command::BarReady => {
                self.icons.restarted(Receiver::CommandBar);
                if let Some(bar) = self.factory.command_bar.get() {
                    if self.command_bar.is_some() {
                        bar.evaluate_script("window.show()")?;
                    } else {
                        self.fill_landing()?;
                    }
                }
                self.fill_card()?;
            }
            Command::ShowCard(rest) => self.show_card(rest)?,
            Command::MouseOnCard(is_there) => self.follow_mouse(None, Some(is_there)),
            Command::MouseOnTarget(is_there) => self.follow_mouse(Some(is_there), None),
            // Every other command has done this already.
            Command::HideCard => {}
            Command::TakeCard(target) => return self.take_card(target),
            Command::ResizeCard { number, height, text } => self.resize_card(number, height, &text)?,
            Command::PreviewTabs(preview) => {
                self.change_settings(|settings| settings.tab_previews = preview)?;
                self.refresh_settings()?;
                self.render()?;
            }
            Command::AskCommandBar(input) if self.command_bar.is_some() => self.fill_command_bar(&input)?,
            Command::ResizeCommandBar(height) if self.command_bar.is_some() => {
                self.command_bar = Some(height);
                self.layout()?;
            }
            Command::HideCommandBar => {
                if self.close_command_bar()? {
                    self.focus_page()?;
                }
            }
            Command::TakeOffer(place) => {
                let offer = (place < self.offers.len()).then(|| self.offers.swap_remove(place));
                let splitting = self.splitting;
                if self.close_command_bar()? {
                    self.focus_page()?;
                }
                let before = self.split_base();
                match (offer, splitting) {
                    // Switching to it would close an empty tab, which stays here.
                    (Some(Offer { command: Command::SwitchToTab(id), .. }), Some(side)) => {
                        self.split(before, id, side)?;
                    }
                    (Some(offer), Some(side)) => {
                        // This opens or selects the tab for the split.
                        let goes_on = self.run(offer.command)?;
                        self.split(before, self.tabs[self.active].id, side)?;
                        return Ok(goes_on);
                    }
                    (Some(offer), None) => return self.run(offer.command),
                    (None, _) => {}
                }
            }
            Command::MoveInSplit { backwards } => {
                self.change_split(|split, place| split.move_tab(place, backwards))?;
            }
            Command::ResizeInSplit { larger } => self.change_split(|split, place| split.resize(place, larger))?,
            Command::EvenSplit => self.change_split(|split, _| split.shares.fill(1.0))?,
            Command::AddToSplit(side) => {
                if self.has_room_to_split()? {
                    self.hide_panel()?;
                    self.open_command_bar()?;
                    self.splitting = Some(side);
                }
            }
            Command::SplitWith(id) => {
                if self.has_room_to_split()? {
                    self.split(self.split_base(), id, Side::Right)?;
                }
            }
            Command::KeepPeek => {
                self.tabs[self.active].peek_of = None;
                self.select(self.active)?;
            }
            Command::SplitPeek => {
                let id = self.tabs[self.active].id;
                if let Some(behind) = self.tabs[self.active].peek_of.take() {
                    let is_full = self.shown_split(behind).is_some_and(|split| split.tabs.len() == split::MAX_TABS);
                    if is_full { self.select(self.active)? } else { self.split(behind, id, Side::Right)? }
                }
            }
            Command::SetBoost { site, boost } => {
                if let Err(error) = self.factory.blocker.boosts.set(site, boost) {
                    eprintln!("alp: cannot save the boost: {error}");
                    self.notify("Could not save the look of this site")?;
                } else {
                    self.apply_filter();
                    self.hide_panel()?;
                    let tab = &self.tabs[self.active];
                    if let Some(Page { webview, hooks, .. }) = &tab.page {
                        platform::reload(webview, hooks, &tab.url)?;
                    }
                }
            }
            Command::ShareBoost { site, boost } => {
                self.copy(&boosts::to_share(&site, &boost), "the boost")?;
            }
            Command::ToolbarFocused => {
                if self.close_command_bar()? {
                    self.shell_focused.set(true);
                    self.command_bar_left = Some(Instant::now());
                }
            }
            Command::OpenArchived(url) => self.open_archived(&url)?,
            Command::ArchiveAfter(hours) => {
                self.change_settings(|settings| settings.archive_after = hours)?;
                self.next_archive_check = Instant::now();
            }
            Command::SleepAfter(minutes) => {
                self.change_settings(|settings| settings.sleep_after = minutes)?;
                self.next_sleep_check = Instant::now();
            }
            Command::UseSmallWindows(small) => {
                self.change_settings(|settings| settings.small_windows = small)?;
                self.refresh_settings()?;
            }
            Command::CloseSmallWindowsAfter(hours) => {
                self.change_settings(|settings| settings.small_windows_after = hours)?;
            }
            Command::OpenSmallAnywhere(true) if let Some(action) = self.shortcuts.collision() => {
                self.refresh_settings()?;
                self.notify(&format!("Alp uses these keys for \"{action}\". Press others first."))?;
            }
            Command::OpenSmallAnywhere(open) => {
                self.change_settings(|settings| settings.small_window_anywhere = open)?;
                self.change_anywhere();
                self.refresh_settings()?;
            }
            Command::ShareWindows(share) => {
                self.change_settings(|settings| settings.share_windows = share)?;
                self.render()?;
            }
            // Other windows have spaces of their own, and the rules are for those of the main one.
            Command::AddRoute { .. } | Command::RemoveRoute(_) if self.session.is_none() => {
                self.notify("Do this in the window that keeps your tabs")?;
            }
            Command::AddRoute { site, space } => {
                match self.routes.add(&site, space) {
                    Ok(true) => {}
                    Ok(false) => self.notify("This is not the address of a website")?,
                    Err(error) => {
                        eprintln!("alp: cannot save the rule for links: {error}");
                        self.notify("Could not save the rule")?;
                    }
                }
                self.show_settings()?;
            }
            Command::RemoveRoute(site) => {
                if let Err(error) = self.routes.remove(&site) {
                    eprintln!("alp: cannot remove the rule for links: {error}");
                    self.notify("Could not remove the rule")?;
                }
                self.show_settings()?;
            }
            Command::AddSearch { name, address } => {
                match self.searches.add(&name, &address) {
                    Ok(true) => {}
                    Ok(false) => self.notify("A search needs a name without spaces, and an address with %s in it")?,
                    Err(error) => {
                        eprintln!("alp: cannot save the search: {error}");
                        self.notify("Could not save the search")?;
                    }
                }
                self.show_settings()?;
            }
            Command::RemoveSearch(name) => {
                if let Err(error) = self.searches.remove(&name) {
                    eprintln!("alp: cannot remove the search: {error}");
                    self.notify("Could not remove the search")?;
                }
                self.show_settings()?;
            }
            Command::RecordShortcut(records) => self.record_shortcut(records && self.panel == Some(Panel::Settings)),
            Command::SetShortcut { id, keys } => {
                let result = self.shortcuts.set(&id, &keys, self.settings.get().small_window_anywhere);
                self.record_shortcut(false);
                self.update_menu_bar();
                self.change_anywhere();
                self.tell_shortcut(&id, result)?;
                self.show_settings()?;
            }
            Command::ResetShortcut(id) => {
                let result = self.shortcuts.reset(&id, self.settings.get().small_window_anywhere);
                self.update_menu_bar();
                self.tell_shortcut(&id, result)?;
                self.show_settings()?;
            }
            Command::PeekFromPinned(peek) => {
                self.change_settings(|settings| settings.peek_from_pinned = peek)?;
                self.render()?;
            }
            Command::LeaveSplit(id) => {
                self.leave_split(id);
                if let Some(index) = self.position(id) {
                    self.select(index)?;
                }
            }
            Command::TurnSplit(id) => {
                if let Some(split) = self.splits.iter_mut().find(|split| split.tabs.contains(&id)) {
                    split.stacked = !split.stacked;
                    self.layout()?;
                }
            }
            Command::AskCommandBar(_) | Command::ResizeCommandBar(_) => {}
            Command::NewWindow => self.open_window(Kind::Another)?,
            Command::NewSmallWindow => self.open_window(Kind::Small)?,
            Command::NewPrivateWindow => self.open_window(Kind::Private)?,
            Command::MoveToNewWindow(id) => {
                if let Some(index) = id.map_or(Some(main), |id| self.position(id)) {
                    self.move_to_new_window(index)?;
                }
            }
            Command::MoveToMain(id) => {
                if let Some(index) = id.map_or(Some(main), |id| self.position(id)) {
                    self.move_to_main(index);
                }
            }
            Command::SelectTab(id) => {
                self.selection.end();
                if let Some(index) = self.position(id) {
                    self.select(index)?;
                }
            }
            Command::ToggleSelected(id) => self.toggle_selected(id)?,
            Command::SelectUpTo(id) => self.select_up_to(id)?,
            Command::EndSelection => {
                self.selection.end();
                self.render()?;
            }
            Command::SwitchToTab(id) => {
                if let Some(index) = self.position(id) {
                    let left = self.tabs[self.active].id;
                    let is_new = self.is_new_tab()?;
                    self.select(index)?;
                    if let Some(index) = self.position(left).filter(|_| is_new && left != id) {
                        self.close(index)?;
                    }
                }
            }
            Command::SelectTabAt(place) => {
                if let Some(index) = shown.get(place) {
                    self.select(*index)?;
                }
            }
            Command::SelectLastTab => {
                if let Some(index) = shown.last() {
                    self.select(*index)?;
                }
            }
            Command::NextRecentTab { backwards } if self.has_spaces() && self.settings.get().recent_tabs => {
                self.select_recent(backwards)?;
            }
            Command::NextRecentTab { backwards } => {
                if let Some(index) = neighbor(backwards) {
                    self.select(index)?;
                }
            }
            #[cfg(target_os = "macos")]
            Command::Quit => return Ok(self.waits_for_note()),
            Command::ShowDeveloperTools => page.open_devtools(),
            #[cfg(windows)]
            Command::ViewSource => {
                if let Some((url, _)) = self.active_site() {
                    self.open_tab(Some(&format!("view-source:{url}")))?;
                }
            }
            Command::ControlMedia { id, action } => self.control_media(id, action)?,
            Command::Capture(kind) => {
                self.hide_panel()?;
                self.close_command_bar()?;
                self.capture(kind)?;
            }
            Command::FloatVideos(float) => {
                self.change_settings(|settings| settings.float_videos = float)?;
            }
            Command::ClosePlayer(id) => {
                self.close_player(id);
                self.render()?;
            }
            Command::SetDeveloperMode(on) => {
                self.change_settings(|settings| settings.developer_mode = on)?;
                self.render()?;
            }
            Command::UseRecentTabs(recent) => {
                self.change_settings(|settings| settings.recent_tabs = recent)?;
            }
            Command::NextTab | Command::PreviousTab => {
                if let Some(index) = neighbor(command == Command::PreviousTab) {
                    self.select(index)?;
                }
            }
            Command::MoveTabs { id, ids, index } => self.move_tabs(id, &ids, index)?,
            Command::DragOver { ids, at } => self.drag_over(&ids, at)?,
            Command::DropTabs { ids, at } => self.drop_tabs(&ids, at)?,
            Command::CancelDrag => self.cancel_drag()?,
            Command::MoveActiveTab { backwards } => {
                let id = self.tabs[main].id;
                self.move_tabs(id, &[], if backwards { place.saturating_sub(1) } else { place + 1 })?;
            }
            Command::SelectSpace(id) => self.select_space(id)?,
            Command::SelectSpaceAt(place) => {
                if let Some(space) = self.spaces.get(place).filter(|_| self.has_spaces()) {
                    self.select_space(space.id)?;
                }
            }
            Command::AddSpace => self.add_space()?,
            Command::AskForSpace(id) => self.ask_for_space(id)?,
            Command::EditSpace(space) => self.edit_space(space)?,
            Command::RemoveSpace(id) => self.remove_space(id)?,
            Command::AskForFolderPlace(id) => self.show_folder_places(id),
            Command::SpaceToFolder { id, target } => self.space_to_folder(id, target)?,
            Command::FolderToSpace(id) => self.folder_to_space(id)?,
            Command::MoveToSpace { ids, space } => self.move_tabs_to_space(&ids, space)?,
            Command::ToggleFavorite(id) => {
                if let Some(index) = self.position(id) {
                    let was_favorite = self.tabs[index].favorite;
                    if was_favorite {
                        self.bring_into(index, self.space)?;
                    }
                    self.pin(index, !was_favorite, None)?;
                }
            }
            Command::BackToPinned(id) => {
                if let Some(index) = self.position(id)
                    && let Some(home) = self.tabs[index].home.clone()
                {
                    self.tabs[index].pending = Some(home.clone());
                    self.tabs[index].failed = None;
                    if let Some(Page { webview, .. }) = &self.tabs[index].page {
                        self.factory.load(id, webview, &home)?;
                    }
                    self.select(index)?;
                }
            }
            Command::ReplacePinned(id) => {
                if let Some(index) = self.position(id)
                    && let Some(url) = self.tabs[index].page_to_pin().map(Cow::into_owned)
                {
                    self.tabs[index].home = Some(url);
                    self.render()?;
                }
            }
            Command::AddFolder(ids) => self.add_folder(&ids)?,
            Command::MoveToFolder { ids, folder } => self.move_tabs_to_folder(&ids, folder)?,
            Command::ToggleFolder(id) => self.change_folder(id, |folder| folder.open = !folder.open)?,
            Command::ShowFolderMenu(id) => self.show_folder_menu(id),
            Command::SelectNextSpace { backwards } => {
                if self.has_spaces() {
                    let count = self.spaces.len();
                    let place = self.spaces.iter().position(|space| space.id == self.space).unwrap_or_default();
                    let next = if backwards { place + count - 1 } else { place + 1 } % count;
                    self.select_space(self.spaces[next].id)?;
                }
            }
            Command::CopyAddress { markdown } => {
                let tab = &self.tabs[self.active];
                if let Some(url) = tab.lasting_url() {
                    let url = self.to_copy(&url);
                    if markdown {
                        self.copy(&links::markdown(&tab.title, &url), "a link as Markdown")?;
                    } else {
                        self.copy(&url, "the address")?;
                    }
                }
            }
            Command::CopyQuote => self.copy_quote()?,
            Command::CopyResult(result) => self.copy(&result, &result)?,
            Command::CopyWithoutTrackers(without) => {
                self.change_settings(|settings| settings.copy_without_trackers = without)?;
            }
            Command::CopyLinks(folder) => {
                let is_wanted = |tab: &Tab| match folder {
                    Some(folder) => tab.folder.is_some_and(|id| self.is_folder_inside(id, folder)),
                    None => !tab.favorite && (tab.space == self.space || !self.has_spaces()),
                };
                self.copy(&self.links(is_wanted), "the links")?;
            }
            Command::CopyTabLinks(ids) => self.copy(&self.links(|tab| ids.contains(&tab.id)), "the links")?,
            Command::CopySpaces => self.copy(&self.links_of_spaces(), "the links")?,
            Command::MuteTabs { ids, muted } => self.mute_tabs(|id| ids.contains(&id), muted)?,
            Command::MuteAll(muted) => self.mute_tabs(|_| true, muted)?,
            Command::AskForTabName(id) => {
                // A page that the user only has a look at has no name.
                if let Some(index) = id.map_or(Some(main), |id| self.position(id))
                    && self.has_spaces()
                {
                    self.focus_shell()?;
                    let Tab { id, name, icon, title, .. } = &self.tabs[index];
                    self.call_shell("editTab", &EditedTab { id: *id, name, icon, title })?;
                }
            }
            Command::RenameTab { id, name, icon } => {
                if let Some(index) = self.position(id) {
                    let tab = &mut self.tabs[index];
                    (tab.name, tab.icon) = (name, icon);
                    self.render()?;
                }
            }
            Command::SetModel { address, name, key } => self.set_model(&address, &name, &key)?,
            Command::AskAboutPage(question) => self.ask_about_page(question)?,
            Command::AskModel(question) => self.ask_model(&question)?,
            Command::TidyTabs => self.tidy_tabs()?,
            Command::NameTab => self.name_tab()?,
            Command::NameDownloads(name) => {
                self.change_settings(|settings| settings.name_downloads = name)?;
                self.show_model()?;
            }
            Command::NamePinned(name) => {
                self.change_settings(|settings| settings.name_pinned = name)?;
                self.show_model()?;
            }
            Command::SummarizeLinks(summarize) => {
                self.change_settings(|settings| settings.link_summaries = summarize)?;
                self.show_model()?;
            }
            Command::ShareSpace => self.share_space()?,
            Command::ShareFolder(id) => self.share_folder(id)?,
            Command::ShareSplit => self.share_split()?,
            Command::AskForFolderName(id) => self.ask_for_folder_name(id)?,
            Command::RenameFolder { id, name } => self.change_folder(id, |folder| folder.name = name)?,
            Command::RemoveFolder(id) => {
                if let Some(index) = self.folders.iter().position(|folder| folder.id == id) {
                    // What it holds goes to the folder around it, if there is one.
                    let parent = self.folders.remove(index).parent;
                    let inside = self.folders.iter_mut().map(|folder| &mut folder.parent);
                    let tabs = self.tabs.iter_mut().map(|tab| &mut tab.folder);
                    inside.chain(tabs).filter(|folder| **folder == Some(id)).for_each(|folder| *folder = parent);
                    session::arrange_folders(&mut self.folders);
                    self.render()?;
                }
            }
            Command::AddFolderInside(id) => self.add_folder_inside(id)?,
            Command::AddLiveFolder(name) => self.add_live_folder(&name)?,
            Command::OpenLive(url) => self.open_live(&url)?,
            Command::SetCalendar(address) => self.set_calendar(address.as_deref())?,
            #[cfg(windows)]
            Command::AddExtension(address) => self.add_extension(&address)?,
            #[cfg(windows)]
            Command::AcceptExtension { id, version } => self.accept_extension(&id, &version)?,
            #[cfg(windows)]
            Command::EnableExtension { id, enabled } => self.enable_extension(&id, enabled)?,
            #[cfg(windows)]
            Command::RemoveExtension(id) => self.remove_extension(&id)?,
            #[cfg(windows)]
            Command::OpenExtension { id, options } => self.open_extension(&id, options)?,
            Command::MoveFolder { id, parent } => self.move_folder(id, parent)?,
            Command::OpenAllFolders(open) => {
                let space = self.space;
                let folders = self.folders.iter_mut().filter(|folder| folder.space == space);
                folders.for_each(|folder| folder.open = open);
                self.render()?;
            }
            Command::CloseUnpinned => self.close_unpinned()?,
            Command::ToggleMute(id) => {
                if let Some(index) = id.map_or(Some(self.active), |id| self.position(id)) {
                    let Tab { id, muted, .. } = self.tabs[index];
                    self.mute_tabs(|tab| tab == id, !muted)?;
                    if self.tabs[index].muted == muted {
                        self.notify("Tabs cannot be muted with this version of the web engine")?;
                    }
                }
            }
            #[cfg(not(windows))]
            Command::ToggleRecording(id) => self.toggle_recording(id),
            Command::CloseTab(id) => {
                if let Some(index) = self.position(id) {
                    return self.close_for_user(index);
                }
            }
            Command::CloseActiveTab => return self.close_for_user(self.active),
            Command::CloseTabs(ids) => self.close_tabs(&ids)?,
            Command::ArchiveTabs(ids) => self.archive_tabs(&ids)?,
            Command::PinTabs { ids, pinned } => self.pin_tabs(&ids, pinned)?,
            Command::SplitTabs(ids) => self.split_tabs(&ids)?,
            Command::ReopenTab => {
                let closed = self.steps.take_closed();
                self.reopen(closed.into_iter().collect())?;
            }
            Command::Undo => self.undo()?,
            Command::DuplicateTab(id) => {
                if let Some(index) = id.map_or(Some(self.active), |id| self.position(id))
                    && let Some(tab) = self.tabs[index].save()
                {
                    // The copy of a pinned tab comes before all others that are not.
                    let copy = if tab.pinned { 0 } else { index + 1 };
                    let mut tab = self.factory.restore(&tab);
                    if tab.favorite && self.has_spaces() {
                        // It was in all spaces, and the copy is in the one where the user sees it.
                        tab.space = self.space;
                    }
                    tab.unpin();
                    self.tabs.insert(copy, tab);
                    if copy <= self.active {
                        self.active += 1;
                    }
                    self.select(copy)?;
                }
            }
            Command::TogglePin(id) => {
                if let Some(index) = self.position(id) {
                    self.toggle_pin(index)?;
                }
            }
            Command::CloseOtherTabs(id) => self.close_others(id, false)?,
            Command::CloseTabsToRight(id) => self.close_others(id, true)?,
            Command::ShowTabMenu(id) if self.selected_tabs().len() > 1 && self.selection.contains(id) => {
                self.show_selection_menu();
            }
            Command::ShowTabMenu(id) => {
                if let Some(index) = self.position(id) {
                    self.show_tab_menu(index);
                }
            }
            Command::Navigate(input) | Command::OpenInNewTab(input) if share::is_shared(&input) => {
                self.open_shared(&input)?;
            }
            Command::Navigate(input) => {
                if let Some(result) = calculator::calculate(&input) {
                    // The suggestion for this text, which may not be there yet.
                    self.focus_page()?;
                    self.render()?;
                    self.copy(&result, &result)?;
                } else if let Some(url) = self.resolve(&input) {
                    self.factory.load(self.tabs[self.active].id, page, &url)?;
                    self.tabs[self.active].pending = Some(url);
                    self.focus_page()?;
                    self.render()?;
                }
            }
            Command::Translate => {
                // In the same tab, going back shows the original.
                let translation = self.tabs[self.active].lasting_url().and_then(|url| address::translation(&url));
                if let Some(url) = translation {
                    self.factory.load(self.tabs[self.active].id, page, &url)?;
                    self.tabs[self.active].pending = Some(url);
                    self.focus_page()?;
                    self.render()?;
                }
            }
            Command::Back => page.go_back()?,
            Command::Forward => page.go_forward()?,
            Command::Reload => {
                let tab = &self.tabs[self.active];
                match &tab.pending {
                    // WebKit does not know the address if the user has stopped it before it has loaded.
                    Some(url) if cfg!(not(windows)) && tab.url.is_empty() => self.factory.load(tab.id, page, url)?,
                    _ => page.reload()?,
                }
            }
            Command::ReloadWithoutCache => {
                let tab = &self.tabs[self.active];
                if let Some(Page { webview, hooks, .. }) = &tab.page {
                    platform::reload_without_cache(webview, hooks, &tab.url)?;
                }
            }
            Command::Stop => {
                platform::stop(page)?;
                #[cfg(not(windows))]
                if self.factory.drop_held(self.tabs[self.active].id) {
                    let tab = &mut self.tabs[self.active];
                    tab.loading = false;
                    // A restored tab without a page keeps its address.
                    tab.pending.take_if(|_| !tab.url.is_empty());
                    self.render()?;
                }
            }
            Command::Print => page.print()?,
            Command::ZoomIn => self.zoom(zoom::larger)?,
            Command::ZoomOut => self.zoom(zoom::smaller)?,
            Command::ZoomReset => self.zoom(|_| 1.0)?,
            Command::FocusAddress => {
                // It covers the address bar.
                if self.panel == Some(Panel::Welcome) {
                    self.hide_panel()?;
                }
                self.focus_address()?;
            }
            Command::ToggleFullscreen => {
                self.fullscreen = !self.is_fullscreen();
                self.page_fullscreen = false;
                self.show_beside()?;
                self.note_fullscreen(None)?;
                self.apply_fullscreen()?;
            }
            Command::ToggleBookmark => {
                let tab = &self.tabs[self.active];
                if let Some(url) = tab.lasting_url().map(Cow::into_owned) {
                    if self.bookmarks.contains(&url) {
                        self.change_bookmarks(|bookmarks| bookmarks.remove(&url))?;
                    } else {
                        let title = if tab.title.is_empty() { &url } else { &tab.title }.clone();
                        self.change_bookmarks(|bookmarks| bookmarks.add(Bookmark { title, url }))?;
                    }
                    self.call_shell("refreshPanel", &())?;
                }
            }
            Command::TogglePanel(Panel::Ask) if self.ai.change_talk(false) => self.show_panel(Panel::Ask)?,
            Command::TogglePanel(panel) if self.panel == Some(panel) => self.hide_panel()?,
            Command::TogglePanel(panel) => self.show_panel(panel)?,
            Command::HidePanel => self.hide_panel()?,
            Command::EndWelcome => {
                self.hide_panel()?;
                if self.tabs[self.active].url == START {
                    self.focus_address()?;
                }
            }
            Command::SearchPanel(query) => self.fill_panel(&query)?,
            Command::RemoveItem(url) => match self.panel {
                Some(Panel::Bookmarks) => self.change_bookmarks(|bookmarks| bookmarks.remove(&url))?,
                Some(Panel::History) => {
                    self.change_history(|history| history.remove(&url))?;
                    self.forget_icon(&url);
                }
                Some(Panel::Archive) => {
                    if let Err(error) = self.archive.remove(&url) {
                        eprintln!("alp: cannot change the archive: {error}");
                        self.call_shell("refreshPanel", &())?;
                        self.notify("Could not change the archive")?;
                    }
                }
                Some(Panel::AdBlocking) => self.change_blocking(self.factory.blocker.remove_site(&url))?,
                Some(Panel::Downloads) => {
                    // It may have got another name just now.
                    let path = &*self.downloads.current(std::path::Path::new(&url));
                    self.downloads.remove(path);
                    #[cfg(windows)]
                    {
                        // Without an answer, the file goes.
                        self.keep_requests.retain(|request| request.path != path);
                        let pages = self.tabs.iter().filter_map(|tab| tab.page.as_ref()).chain(&self.closed_pages);
                        pages.for_each(|page| platform::cancel_download(&page.hooks, path));
                    }
                    #[cfg(not(windows))]
                    platform::cancel_download(path, &self.factory.proxy);
                }
                Some(Panel::Boost | Panel::Ask | Panel::Settings | Panel::Captures | Panel::AllTabs | Panel::Notes)
                | Some(Panel::Welcome)
                | None => {}
            },
            Command::RenameBookmark { url, title } => {
                self.change_bookmarks(|bookmarks| bookmarks.rename(&url, &title))?;
                self.call_shell("refreshPanel", &())?;
            }
            #[cfg(windows)]
            Command::KeepDownload(path) => {
                if let Some(index) = self.keep_requests.iter().position(|request| request.path == path) {
                    self.keep_requests.remove(index).keep()?;
                    self.refresh_downloads()?;
                }
            }
            Command::ShowPreview(path) => self.show_preview(&path)?,
            Command::OpenCapture(path) => self.open_capture(&path)?,
            Command::AddNote => self.add_note(String::new(), None)?,
            Command::AddNoteWithPage => {
                let tab = &self.tabs[self.active];
                let title = tab.title.clone();
                let link = tab.lasting_url().filter(|url| url.starts_with("http"));
                let link = link.map(|url| notes::NewItem::Link { title: title.clone(), url: url.into_owned() });
                self.add_note(title, link.map(|link| (240.0, 80.0, link)))?;
            }
            Command::AddNoteWithCapture(path) => self.add_note_with_capture(&path)?,
            Command::ShowNote(id) => self.show_note(&id)?,
            Command::SaveNote(note) => self.save_note(note)?,
            Command::DiscardNote(id) => self.notes.discard(&id),
            Command::PreparePictures(prepares) => self.prepare_pictures(prepares),
            Command::AddPictureToNote { id, picture, width, height } => {
                self.add_picture_to_note(&id, picture, width, height)?;
            }
            Command::NoteFinished => return self.finish_notes(),
            Command::DeleteNote(id) => self.delete_note(&id)?,
            Command::UndoName(path) => self.undo_name(&path)?,
            Command::ShowDownload(path) => {
                let path = self.downloads.current(&path);
                if !path.exists() {
                    self.notify("This file is not there anymore")?;
                } else if let Err(error) = platform::show_in_folder(&path) {
                    eprintln!("alp: cannot show {}: {error}", path.display());
                    self.notify("Could not show the file")?;
                }
            }
            Command::BecomeDefaultBrowser => match platform::become_default_browser() {
                Ok(message) => self.notify(message)?,
                Err(error) => {
                    eprintln!("alp: cannot become the default browser: {error}");
                    self.notify("Could not make Alp the default browser")?;
                }
            },
            Command::ToggleBlocking => {
                let blocker = &self.factory.blocker;
                if let Some(url) = self.tabs[self.active].lasting_url() {
                    let active = blocker.is_active_on(&url);
                    let url = url.into_owned();
                    self.change_blocking(if active { blocker.allow(&url) } else { blocker.disallow(&url) })?;
                    // The notice in place of a blocked page counts as failed, but the page may load now.
                    self.tabs[self.active].failed = None;
                    // Ads that are in the cache already would stay.
                    if let Some(Page { webview, hooks, .. }) = &self.tabs[self.active].page {
                        platform::reload_without_cache(webview, hooks, &url)?;
                    }
                    self.call_shell("refreshPanel", &())?;
                }
            }
            Command::EnableBlocking(enabled) => {
                self.change_blocking(self.factory.blocker.enable(enabled))?;
            }
            Command::SetRules { known, rules } => {
                let saved = self.factory.blocker.set_rules(&known, rules);
                let done = saved.is_ok();
                self.change_blocking(saved)?;
                if done {
                    self.call_shell("rulesSaved", &())?;
                    self.show_blocker_settings()?;
                    self.notify("Rules saved")?;
                }
            }
            Command::AddList(address) => match self.factory.blocker.add_list(&address) {
                Ok(false) => self.notify("A list needs an address that starts with https://")?,
                saved => {
                    self.change_blocking(saved.map(|_| ()))?;
                    self.show_blocker_settings()?;
                }
            },
            Command::RemoveList(url) => {
                self.change_blocking(self.factory.blocker.remove_list(&url))?;
                self.show_blocker_settings()?;
            }
            Command::ShowSiteMenu => self.show_site_menu(),
            Command::ClearThisSite => self.clear_this_site()?,
            #[cfg(windows)]
            Command::ForgetPermissions => {
                if let Some((url, page)) = self.active_site() {
                    let (id, proxy) = (self.tabs[self.active].id, self.factory.proxy.clone());
                    platform::forget_permissions(page, &url, move |result| {
                        let message = match result {
                            Ok(()) => "This site asks again now",
                            Err(error) => {
                                eprintln!("alp: cannot reset permissions: {error}");
                                "Could not do this"
                            }
                        };
                        let _ = proxy.send_event(crate::UserEvent::Notice(id, message));
                    });
                }
            }
            Command::PickElement => self.toggle_picker()?,
            Command::SetSearchEngine(engine) => {
                self.set_search_engine(engine)?;
                if self.panel == Some(Panel::Welcome) {
                    self.show_welcome()?;
                }
            }
            Command::ImportBookmarks(bookmarks) => self.import_bookmarks(bookmarks)?,
            Command::ImportFrom(id) => self.import_from(&id)?,
            Command::ShareWithDevices { folder, password } => self.share_with_devices(&folder, password)?,
            Command::StopSharing => self.stop_sharing()?,
            Command::ExportBookmarks => self.export_bookmarks()?,
            Command::CheckVersion(check) => {
                self.change_settings(|settings| settings.check_version = check)?;
                self.render()?;
            }
            Command::RestoreTabs(restore) => {
                self.change_settings(|settings| settings.restore_tabs = restore)?;
            }
            Command::ShowBookmarksBar(show) => {
                self.change_settings(|settings| settings.bookmarks_bar = show)?;
                self.fill_bookmarks_bar()?;
            }
            Command::ToggleBookmarksBar => {
                let show = !self.settings.get().bookmarks_bar;
                self.change_settings(|settings| settings.bookmarks_bar = show)?;
                self.fill_bookmarks_bar()?;
                self.refresh_settings()?;
            }
            Command::ShowSidebar(show) => {
                self.sidebar_hidden = false;
                self.change_settings(|settings| settings.sidebar = show)?;
                self.show_right_tabs()?;
                self.apply_fullscreen()?;
                self.render()?;
                self.refresh_settings()?;
            }
            Command::ToggleSidebar if self.small => {}
            Command::ToggleSidebar => {
                if !self.settings.get().sidebar {
                    self.show_sidebar()?;
                } else {
                    self.sidebar_hidden = !self.sidebar_hidden;
                    self.apply_fullscreen()?;
                }
                if self.sidebar_hidden && self.panel.is_none() {
                    self.focus_page()?;
                }
                self.render()?;
                self.refresh_settings()?;
            }
            Command::ResizeSidebar { width, done: false } => {
                self.dragged_width = Some(width);
                self.layout()?;
                self.render()?;
            }
            Command::ResizeSidebar { width, done: true } => {
                self.dragged_width = None;
                self.change_settings(|settings| settings.set_sidebar_width(width.round() as u32))?;
                self.layout()?;
                self.render()?;
            }
            Command::ColorToolbar(color) => {
                self.change_settings(|settings| settings.color_toolbar = color)?;
                self.ask_for_color(self.active)?;
                self.render()?;
                self.refresh_settings()?;
            }
            Command::CheckNow => self.latest.check_now(),
            Command::InstallNewVersion => return self.install_new_version(),
            Command::ClearHistory { hours: Some(hours) } => {
                self.change_history(|history| history.clear_last(hours))?;
                let time = Duration::from_secs(u64::from(hours) * 60 * 60);
                self.clear_archive(unix_time().saturating_sub(time.as_secs()))?;
                self.clear_icons(SystemTime::now().checked_sub(time).unwrap_or(UNIX_EPOCH))?;
                self.call_shell("refreshPanel", &())?;
            }
            Command::ClearHistory { hours: None } => {
                self.change_history(History::clear)?;
                self.clear_archive(0)?;
                self.clear_icons(UNIX_EPOCH)?;
                if let Err(error) = self.zoom_levels.clear() {
                    eprintln!("alp: cannot delete the zoom levels: {error}");
                    self.notify("Could not delete the sizes of sites")?;
                }
                self.tabs.iter().try_for_each(|tab| self.apply_zoom(tab))?;
                self.render()?;
                self.call_shell("refreshPanel", &())?;
            }
            Command::ClearSiteData => match self.clear_site_data() {
                Ok(()) => self.notify("Deleting cookies and site data")?,
                Err(error) => {
                    eprintln!("alp: cannot delete the data of websites: {error}");
                    self.notify("Could not delete the cookies and site data")?;
                }
            },
            Command::Suggest(input) => {
                let others = self.tabs.iter().enumerate().filter(|(index, _)| *index != self.active);
                let (ids, open): (Vec<TabId>, Vec<Bookmark>) = others
                    .filter_map(|(_, tab)| Some((tab.id, tab.save()?)))
                    .filter(|(_, tab)| !tab.url.is_empty())
                    .map(|(id, SavedTab { url, title, .. })| (id, Bookmark { title, url }))
                    .unzip();
                let logins = self.logins_of(self.space);
                let pages = self.histories.of(logins).suggest(&input, self.bookmarks.list().iter().chain(&open));
                let suggested = |page: Bookmark| match history::find_tab(&input, &page.url, &open) {
                    Some(index) => SuggestedPage { page: open[index].clone(), tab: Some(ids[index]), icon: None },
                    None => SuggestedPage { page, tab: None, icon: None },
                };
                let mut pages: Vec<SuggestedPage> = pages.into_iter().map(suggested).collect();
                let icon = |page: &SuggestedPage| self.icons.of(&icons::site(&page.page.url)?);
                let icons = self.send_icons(&pages.iter().map(icon).collect::<Vec<_>>())?;
                pages.iter_mut().zip(icons).for_each(|(page, icon)| page.icon = icon);
                let search = self.searches.named_like(&input);
                let engine = self.settings.get().search;
                let result = calculator::calculate(&input)
                    .map(|result| (result, address::search(input.trim(), engine).into()));
                self.call_shell("suggest", &Suggestions { search, result, pages, input: input.clone() })?;
            }
            Command::ResizeSuggestions(height) => {
                self.suggestions_height = height;
                self.layout()?;
            }
            #[cfg(not(windows))]
            Command::ShowFind => {
                self.close_command_bar()?;
                self.hide_panel()?;
                self.focus_shell()?;
                self.call_shell("showFind", &())?;
            }
            #[cfg(not(windows))]
            Command::Find(query) => {
                let Tab { id, .. } = self.tabs[self.active];
                platform::find(page, id, &self.factory.proxy, &query);
            }
            #[cfg(not(windows))]
            Command::FindAgain { backwards } => self.call_shell("findAgain", &backwards)?,
            #[cfg(not(windows))]
            Command::StopFind => {
                platform::stop_find(page);
                self.focus_page()?;
            }
            Command::OpenInNewTab(input) => {
                if let Some(url) = self.resolve(&input) {
                    self.open_tab(Some(&url))?;
                }
            }
        }
        Ok(true)
    }

    /// Tells the user why an action does not get a shortcut.
    fn tell_shortcut(&self, id: &str, result: std::io::Result<Choice>) -> wry::Result<()> {
        match result {
            Ok(Choice::Saved) => Ok(()),
            Ok(Choice::Impossible) if id == shortcuts::ANYWHERE => {
                self.notify("This needs a letter, a digit or F1 to F12, and two others such as Ctrl and Alt")
            }
            Ok(Choice::Impossible) => {
                self.notify("These keys are needed for something else. Add Ctrl, Shift or others.")
            }
            Ok(Choice::Taken(action)) if id == shortcuts::ANYWHERE => {
                self.notify(&format!("Alp uses these keys for \"{action}\""))
            }
            Ok(Choice::Taken(action)) => self.notify(&format!(
                "The keys of \"{action}\" would be those that open a small window from any program. Change these first."
            )),
            Err(error) => {
                eprintln!("alp: cannot save the shortcut: {error}");
                self.notify("Could not save the shortcut")
            }
        }
    }

    /// Forgets the archived tabs that were on screen since this time, as they are a part of the history, too.
    fn clear_archive(&self, since: u64) -> wry::Result<()> {
        match self.archive.clear_since(since) {
            Ok(()) => Ok(()),
            Err(error) => {
                eprintln!("alp: cannot clear the archive: {error}");
                self.notify("Could not clear the archived tabs")
            }
        }
    }
}
