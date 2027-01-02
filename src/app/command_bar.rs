// Copyright (C) 2026 PierrunoYT
// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission under GPLv3 section 7: see LICENSE-EXCEPTION.md.

//! The command bar, and what it offers.

#[cfg(windows)]
use crate::extensions;
use crate::{
    App, COMMAND_BAR, address,
    bookmarks::Bookmark,
    calculator,
    capture,
    command::{Command, Panel},
    profile::Search,
    session::{Folder, SavedTab, Space},
    settings::SearchEngine,
    share,
    shell::{Offer, Offers},
    split::Side,
    undo::Step,
};

/// How many tabs, pages and commands the command bar offers of each.
const MAX_OFFERS: usize = 6;

impl App {
    pub fn open_command_bar(&mut self) -> wry::Result<()> {
        self.show_shell()?;
        // Its page may show where dragged tabs would go.
        self.landing = None;
        self.command_bar = Some(COMMAND_BAR.1);
        let factory = self.factory.clone();
        let (bar, is_new) = factory.command_bar()?;
        self.layout()?;
        bar.set_visible(true)?;
        self.shell_focused.set(true);
        self.focus_webview(bar)?;
        // A new page asks for this itself, through `Command::BarReady`.
        if is_new { Ok(()) } else { bar.evaluate_script("window.show?.()") }
    }

    /// Hides the command bar. The caller decides what gets the keyboard. Returns whether it was open.
    pub fn close_command_bar(&mut self) -> wry::Result<bool> {
        self.offers.clear();
        self.splitting = None;
        if self.command_bar.take().is_none() {
            return Ok(false);
        }
        if let Some(bar) = self.factory.command_bar.get() {
            // It may still hear that it has lost the keyboard, when it is open again.
            bar.evaluate_script("window.leave?.()")?;
            bar.set_visible(false)?;
        }
        Ok(true)
    }

    /// The address that the user means with this text, or the one to search it.
    pub fn resolve(&self, input: &str) -> Option<String> {
        let engine = self.settings.get().search;
        let search = self.searches.find(input);
        address::resolve(search.as_ref().map_or(input, |(_, _, url)| url), engine)
    }

    /// Fills the command bar with what fits the text: a search or an address, tabs, pages and commands.
    pub fn fill_command_bar(&mut self, input: &str) -> wry::Result<()> {
        let search = Search::new(input);
        let mut offers = Vec::new();
        // Only a tab can go into a split.
        if let Some(result) = calculator::calculate(input).filter(|_| self.splitting.is_none()) {
            let (title, detail) = (format!("= {result}"), "Copy the result".into());
            offers.push(Offer { title, detail, kind: None, command: Command::CopyResult(result) });
        }
        if share::is_shared(input) {
            // Only a single tab can go into a split.
            if self.splitting.is_none() {
                let (title, detail) = ("Add what somebody has shared".into(), String::new());
                offers.push(Offer { title, detail, kind: None, command: Command::OpenInNewTab(input.to_owned()) });
            }
        } else if let Some(url) = self.resolve(input) {
            let trimmed = input.trim();
            let (title, detail) = if let Some((name, text, _)) = self.searches.find(input) {
                (text, format!("Search {name}"))
            } else if let Some((engine, text)) = SearchEngine::named_in(trimmed) {
                (text, format!("Search with {}", engine.name()))
            } else {
                // An address is the same with every search engine.
                let is_address = [SearchEngine::Startpage, SearchEngine::DuckDuckGo]
                    .iter()
                    .all(|engine| address::resolve(input, *engine).as_ref() == Some(&url));
                (trimmed, if is_address { url } else { "Search the web".into() })
            };
            let command = Command::OpenInNewTab(input.to_owned());
            offers.push(Offer { title: title.to_owned(), detail, kind: None, command });
        }
        // Only for texts that could be a question. One that is clearly meant as such goes in front.
        let is_text = !input.trim().is_empty() && !share::is_shared(input) && !address::is_address(input);
        let model = self.ai.model_name().filter(|_| is_text && self.splitting.is_none() && !input.starts_with('@'));
        let mut ask = model.map(|model| Offer {
            title: input.trim().to_owned(),
            detail: format!("Ask {model}"),
            kind: Some("Ask"),
            command: Command::AskModel(input.to_owned()),
        });
        if input.trim_end().ends_with('?') {
            offers.extend(ask.take());
        }
        let mut first_result = None;
        if is_text {
            // DuckDuckGo goes on to the first result of a search that starts like this.
            let query = url::form_urlencoded::byte_serialize(format!("\\{}", input.trim()).as_bytes()).collect::<String>();
            let command = Command::OpenInNewTab(format!("https://duckduckgo.com/?q={query}"));
            let (title, detail) = (input.trim().to_owned(), "Open the first result".to_owned());
            first_result = Some(Offer { title, detail, kind: None, command });
        }
        let active = self.tabs[self.active].id;
        let mut open = Vec::new();
        for tab in self.tabs.iter().filter(|tab| tab.id != active) {
            let saved = tab.save().filter(|tab| !tab.url.is_empty());
            let Some(SavedTab { url, title, name, .. }) = saved else { continue };
            if open.len() < MAX_OFFERS && (search.matches(&title, &url) || search.matches(&name, &url)) {
                let command = Command::SwitchToTab(tab.id);
                let title = [name, title].into_iter().find(|name| !name.is_empty()).unwrap_or_else(|| url.clone());
                offers.push(Offer { title, detail: url.clone(), kind: Some("Switch to tab"), command });
                open.push(url);
            }
        }
        if !input.trim().is_empty() {
            let history = self.histories.of(self.logins_of(self.space));
            let pages = history.suggest(input, self.bookmarks.list().iter());
            for Bookmark { title, url } in pages.into_iter().filter(|page| !open.contains(&page.url)) {
                let title = if title.is_empty() { url.clone() } else { title };
                let command = Command::OpenInNewTab(url.clone());
                offers.push(Offer { title, detail: url, kind: None, command });
            }
        }
        // Only a tab can go into a split.
        let actions = if self.splitting.is_some() { Vec::new() } else { self.actions() };
        let actions = actions.into_iter().filter(|(title, _)| search.matches(title, ""));
        offers.extend(actions.take(MAX_OFFERS).map(|(title, command)| {
            Offer { title, detail: String::new(), kind: Some("Command"), command }
        }));
        offers.extend(ask);
        offers.extend(first_result);
        self.offers = offers;
        let search = self.searches.named_like(input);
        let Some(bar) = self.factory.command_bar.get() else { return Ok(()) };
        let (icons, new_icons) = self.offer_icons(&self.offers);
        if let Some(script) = new_icons {
            bar.evaluate_script(&script)?;
        }
        let offers = serde_json::to_string(&Offers { input, offers: &self.offers, icons, search });
        let offers = offers.expect("offers are serializable");
        bar.evaluate_script(&format!("window.offer?.({offers})"))
    }

    /// What the command bar can do now, by name.
    fn actions(&self) -> Vec<(String, Command)> {
        let tab = &self.tabs[self.active];
        let id = tab.id;
        let mut actions: Vec<(&str, Command)> = vec![("New tab", Command::OpenStartPage)];
        let mut add = |possible: bool, name, command| {
            if possible {
                actions.push((name, command));
            }
        };
        let can_pin = self.keeps_tabs() && (tab.pinned || tab.save().is_some());
        add(self.steps.has_closed(), "Reopen closed tab", Command::ReopenTab);
        match self.steps.last() {
            Some(Step::Close(_)) => add(true, "Undo closing", Command::Undo),
            Some(Step::Move(_)) => add(true, "Undo moving", Command::Undo),
            None => {}
        }
        add(can_pin, if tab.pinned { "Unpin tab" } else { "Pin tab" }, Command::TogglePin(id));
        let favorite = if tab.favorite { "Remove tab from favorites" } else { "Add tab to favorites" };
        add(can_pin, favorite, Command::ToggleFavorite(id));
        add(tab.is_away(), "Back to pinned page", Command::BackToPinned(id));
        add(can_pin && !self.linked_follower(), "New folder with this tab", Command::AddFolder(vec![id]));
        add(can_pin, "Change name and icon of this tab", Command::AskForTabName(None));
        add(tab.save().is_some(), "Duplicate tab", Command::DuplicateTab(None));
        let base = self.split_base();
        let split = self.shown_split(base);
        add(true, "Add a tab on the right (split view)", Command::AddToSplit(Side::Right));
        add(true, "Add a tab on the left (split view)", Command::AddToSplit(Side::Left));
        add(true, "Add a tab below (split view)", Command::AddToSplit(Side::Below));
        add(true, "Add a tab above (split view)", Command::AddToSplit(Side::Above));
        add(split.is_some(), "Move this page forward in the split view", Command::MoveInSplit { backwards: false });
        add(split.is_some(), "Move this page back in the split view", Command::MoveInSplit { backwards: true });
        add(split.is_some(), "Give this page more room", Command::ResizeInSplit { larger: true });
        add(split.is_some(), "Give this page less room", Command::ResizeInSplit { larger: false });
        add(split.is_some(), "Give all pages the same room", Command::EvenSplit);
        add(split.is_some(), "Leave split view", Command::LeaveSplit(base));
        add(split.is_some_and(|split| split.stacked), "Put split view side by side", Command::TurnSplit(base));
        add(split.is_some_and(|split| !split.stacked), "Stack split view", Command::TurnSplit(base));
        add(true, if tab.muted { "Unmute tab" } else { "Mute tab" }, Command::ToggleMute(None));
        #[cfg(not(windows))]
        if let Some(sign) = tab.look.recording.sign() {
            let pause = "Pause the camera and microphone of this tab";
            let go_on = "Let this tab use the camera and microphone again";
            add(true, if sign.paused { go_on } else { pause }, Command::ToggleRecording(None));
        }
        add(true, "Mute all tabs", Command::MuteAll(true));
        add(self.tabs.iter().any(|tab| tab.muted), "Unmute all tabs", Command::MuteAll(false));
        let has_address = tab.lasting_url().is_some();
        add(has_address, "Copy address", Command::CopyAddress { markdown: false });
        add(has_address, "Copy address as Markdown", Command::CopyAddress { markdown: true });
        let is_site = tab.lasting_url().is_some_and(|url| url.starts_with("http"));
        add(is_site, "Copy link to the selected text", Command::CopyQuote);
        add(true, "Copy links to the tabs of this space", Command::CopyLinks(None));
        add(true, "Copy links to all tabs, by space", Command::CopySpaces);
        add(self.has_spaces(), "Copy this space to share", Command::ShareSpace);
        add(split.is_some(), "Copy this split view to share", Command::ShareSplit);
        add(true, "Close tab", Command::CloseActiveTab);
        let others = if self.can_archive() { "Archive other tabs" } else { "Close other tabs" };
        add(true, others, Command::CloseOtherTabs(base));
        add(!self.folders.is_empty(), "Open all folders", Command::OpenAllFolders(true));
        add(!self.folders.is_empty(), "Close all folders", Command::OpenAllFolders(false));
        add(true, "Close all tabs that are not pinned", Command::CloseUnpinned);
        add(true, "New space", Command::AddSpace);
        add(true, "Show or hide sidebar", Command::ToggleSidebar);
        add(true, "New window", Command::NewWindow);
        add(true, "New small window", Command::NewSmallWindow);
        let is_colored = self.settings.get().color_toolbar;
        add(!is_colored, "Color the toolbar like the website", Command::ColorToolbar(true));
        add(is_colored, "Stop coloring the toolbar like the website", Command::ColorToolbar(false));
        add(true, "New private window", Command::NewPrivateWindow);
        let main = self.behind_peek().unwrap_or(self.active);
        add(self.can_move_to_new(main), "Move tab to a new window", Command::MoveToNewWindow(None));
        let to_main = self.can_move_to_main() && self.can_move(main);
        add(to_main, "Move tab to the main window", Command::MoveToMain(None));
        add(tab.lasting_url().is_some(), "Bookmark this page, or remove its bookmark", Command::ToggleBookmark);
        add(true, "Show or hide bookmarks bar", Command::ToggleBookmarksBar);
        let previews = self.settings.get().tab_previews;
        let name = if previews { "Turn off previews of tabs" } else { "Turn on previews of tabs" };
        add(true, name, Command::PreviewTabs(!previews));
        add(true, "Bookmarks", Command::TogglePanel(Panel::Bookmarks));
        add(true, "History", Command::TogglePanel(Panel::History));
        add(true, "Downloads", Command::TogglePanel(Panel::Downloads));
        add(true, "Archived tabs", Command::TogglePanel(Panel::Archive));
        add(true, "Captures", Command::TogglePanel(Panel::Captures));
        add(true, "Notes", Command::TogglePanel(Panel::Notes));
        add(true, "New note", Command::AddNote);
        add(tab.save().is_some(), "New note with this page", Command::AddNoteWithPage);
        add(self.has_spaces(), "Tabs of all spaces", Command::TogglePanel(Panel::AllTabs));
        add(is_site, "Boost: change the look of this site", Command::TogglePanel(Panel::Boost));
        let has_ai = self.ai.is_ready();
        add(is_site, "Ask about this page", Command::TogglePanel(Panel::Ask));
        add(has_ai, "Ask the language model something else", Command::AskModel(String::new()));
        add(has_ai && self.has_spaces(), "Sort open tabs into folders", Command::TidyTabs);
        add(has_ai && is_site, "Find a short name for this tab", Command::NameTab);
        let names = self.settings.get().name_downloads;
        let name = if names { "Stop giving downloads better names" } else { "Give downloads better names" };
        add(has_ai, name, Command::NameDownloads(!names));
        let names = self.settings.get().name_pinned;
        let name = if names { "Stop giving pinned tabs short names" } else { "Give pinned tabs short names" };
        add(has_ai, name, Command::NamePinned(!names));
        let summaries = self.settings.get().link_summaries;
        let name = if summaries { "Turn off summaries of links" } else { "Turn on summaries of links (hold Shift)" };
        add(has_ai, name, Command::SummarizeLinks(!summaries));
        if let Some(download) = self.downloads.last_renamed() {
            add(true, "Give the last download its old name back", Command::UndoName(download.path.clone()));
        }
        let can_translate = tab.lasting_url().is_some_and(|url| address::translation(&url).is_some());
        add(can_translate, "Translate this page with Google", Command::Translate);
        add(is_site, "Hide an element of this page", Command::PickElement);
        add(is_site, "Delete cookies and data of this site", Command::ClearThisSite);
        add(true, "Capture an area of the page", Command::Capture(capture::Kind::Area));
        add(true, "Capture what is visible of the page", Command::Capture(capture::Kind::Visible));
        add(true, "Capture the whole page", Command::Capture(capture::Kind::Whole));
        add(true, "Developer tools", Command::ShowDeveloperTools);
        #[cfg(windows)]
        add(is_site, "Source of this page", Command::ViewSource);
        #[cfg(windows)]
        add(is_site, "Let this site ask again for camera, location and others", Command::ForgetPermissions);
        add(true, "Ad blocking", Command::TogglePanel(Panel::AdBlocking));
        add(true, "Settings", Command::TogglePanel(Panel::Settings));
        add(true, "Set up Alp again", Command::TogglePanel(Panel::Welcome));
        add(true, "Reload page", Command::Reload);
        add(true, "Reload page without cache", Command::ReloadWithoutCache);
        add(true, "Print page", Command::Print);
        add(true, "Zoom in", Command::ZoomIn);
        add(true, "Zoom out", Command::ZoomOut);
        add(true, "Normal size", Command::ZoomReset);
        // The menu bar has it on macOS, where the toolbar stays.
        add(!cfg!(target_os = "macos"), "Fullscreen", Command::ToggleFullscreen);
        let mut actions: Vec<(String, Command)> =
            actions.into_iter().map(|(name, command)| (name.to_owned(), command)).collect();
        #[cfg(windows)]
        {
            if let Some(url) = tab.lasting_url().filter(|url| extensions::in_store(url).is_some()) {
                actions.insert(0, ("Add this extension to Alp".into(), Command::AddExtension(url.into())));
            }
            for (name, id) in self.extension_windows() {
                actions.push((format!("Open extension \"{name}\""), Command::OpenExtension { id, options: false }));
            }
        }
        actions.extend(self.selection_actions().into_iter().flatten());
        for space in self.spaces.iter().filter(|space| space.id != self.space) {
            actions.push((format!("Go to space \"{}\"", space.name), Command::SelectSpace(space.id)));
            if !tab.favorite {
                let command = Command::MoveToSpace { ids: vec![id], space: space.id };
                actions.push((format!("Move tab to space \"{}\"", space.name), command));
            }
        }
        if self.has_spaces() {
            for Folder { id, name, .. } in self.folders.iter().filter(|folder| folder.space == self.space) {
                let warning = self.logins_warning(self.space, None);
                actions.push((format!("Turn folder \"{name}\" into a space{warning}"), Command::FolderToSpace(*id)));
            }
            for Space { id, name, .. } in self.spaces.iter().filter(|space| space.id != self.space) {
                let warning = self.logins_warning(self.space, Some(*id));
                let command = Command::SpaceToFolder { id: self.space, target: *id };
                actions.push((format!("Turn this space into a folder in \"{name}\"{warning}"), command));
            }
        }
        actions
    }
}
