// Copyright (C) 2026 PierrunoYT
// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission under GPLv3 section 7: see LICENSE-EXCEPTION.md.

//! The settings, kept in the browser profile. The ad blocker has its own.

use std::{
    io,
    path::{Path, PathBuf},
};

use serde::{Deserialize, Serialize};

use crate::profile::{lock, read_json, replace_file};

#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum SearchEngine {
    #[default]
    DuckDuckGo,
    Bing,
    Brave,
    Ecosia,
    Google,
    Kagi,
    Mojeek,
    Perplexity,
    Qwant,
    Startpage,
    Swisscows,
    Yahoo,
}

impl SearchEngine {
    pub const ALL: [Self; 12] = [
        Self::DuckDuckGo,
        Self::Bing,
        Self::Brave,
        Self::Ecosia,
        Self::Google,
        Self::Kagi,
        Self::Mojeek,
        Self::Perplexity,
        Self::Qwant,
        Self::Startpage,
        Self::Swisscows,
        Self::Yahoo,
    ];

    pub fn name(self) -> &'static str {
        match self {
            Self::DuckDuckGo => "DuckDuckGo",
            Self::Bing => "Bing",
            Self::Brave => "Brave Search",
            Self::Ecosia => "Ecosia",
            Self::Google => "Google",
            Self::Kagi => "Kagi",
            Self::Mojeek => "Mojeek",
            Self::Perplexity => "Perplexity",
            Self::Qwant => "Qwant",
            Self::Startpage => "Startpage",
            Self::Swisscows => "Swisscows",
            Self::Yahoo => "Yahoo",
        }
    }

    /// Finds the engine that the first word names, such as `@bing`, and the text to search with it.
    pub fn named_in(input: &str) -> Option<(Self, &str)> {
        let (name, query) = input.strip_prefix('@')?.split_once(char::is_whitespace)?;
        let is_named = |engine: &Self| {
            engine.name().split(' ').next().is_some_and(|word| word.eq_ignore_ascii_case(name))
        };
        Some((Self::ALL.into_iter().find(is_named)?, query.trim_start()))
    }

    /// The address of its results, and the name of the parameter for the text to search.
    pub fn address(self) -> (&'static str, &'static str) {
        match self {
            Self::DuckDuckGo => ("https://duckduckgo.com/", "q"),
            Self::Bing => ("https://www.bing.com/search", "q"),
            Self::Brave => ("https://search.brave.com/search", "q"),
            Self::Ecosia => ("https://www.ecosia.org/search", "q"),
            Self::Google => ("https://www.google.com/search", "q"),
            Self::Kagi => ("https://kagi.com/search", "q"),
            Self::Mojeek => ("https://www.mojeek.com/search", "q"),
            Self::Perplexity => ("https://www.perplexity.ai/search", "q"),
            Self::Qwant => ("https://www.qwant.com/", "q"),
            Self::Startpage => ("https://www.startpage.com/do/search", "query"),
            Self::Swisscows => ("https://swisscows.com/en/web", "query"),
            Self::Yahoo => ("https://search.yahoo.com/search", "p"),
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Settings {
    pub search: SearchEngine,
    /// Whether to look for new versions of Alp.
    pub check_version: bool,
    /// Whether to open the tabs of the last time at the start.
    pub restore_tabs: bool,
    /// Whether to show the bookmarks below the address bar.
    pub bookmarks_bar: bool,
    /// Whether the tabs and the address bar are in a sidebar, and its width in logical pixels.
    pub sidebar: bool,
    pub sidebar_width: u32,
    /// Whether the toolbar takes the color that a website names for it.
    pub color_toolbar: bool,
    /// After how many hours Alp archives tabs that the user does not look at.
    pub archive_after: Option<u32>,
    /// After how many minutes tabs sleep that the user does not look at.
    pub sleep_after: Option<u32>,
    /// Whether links of other programs open in a small window of their own.
    pub small_windows: bool,
    /// After how many hours without use such a window closes.
    pub small_windows_after: Option<u32>,
    /// Whether a shortcut opens such a window from any program.
    pub small_window_anywhere: bool,
    /// Whether all windows but private and small ones have the same tabs. Counts from the next start on.
    pub share_windows: bool,
    /// Whether tabs show a card when the mouse rests on them.
    pub tab_previews: bool,
    /// Whether links to other sites open as a preview in pinned tabs of the sidebar.
    pub peek_from_pinned: bool,
    /// Whether to leave out the parts of an address that only track when the user copies it.
    pub copy_without_trackers: bool,
    /// Whether Ctrl+Tab goes to the tab that was used last, with the sidebar.
    pub recent_tabs: bool,
    /// Whether a video goes on in a small window when the user leaves its tab, with the sidebar.
    pub float_videos: bool,
    /// Whether the language model gives downloads better names.
    pub name_downloads: bool,
    /// Whether it gives short names to tabs that the user pins.
    pub name_pinned: bool,
    /// Whether it summarizes the link that the mouse rests on while the user holds Shift.
    pub link_summaries: bool,
    /// Whether all websites have a button for the developer tools, and not only those on this computer.
    pub developer_mode: bool,
    /// Whether to show the welcome at the next start.
    pub welcome: bool,
}

/// How narrow and wide the user can make the sidebar.
const SIDEBAR_WIDTHS: std::ops::RangeInclusive<u32> = 180..=480;

impl Settings {
    pub fn set_sidebar_width(&mut self, width: u32) {
        self.sidebar_width = width.clamp(*SIDEBAR_WIDTHS.start(), *SIDEBAR_WIDTHS.end());
    }
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            search: SearchEngine::default(),
            check_version: true,
            restore_tabs: true,
            bookmarks_bar: false,
            sidebar: false,
            sidebar_width: 250,
            color_toolbar: false,
            archive_after: None,
            // WebView2 only stops the pages. In WebKit, they load again, so only those of the day before sleep.
            sleep_after: Some(if cfg!(windows) { 2 * 60 } else { 12 * 60 }),
            small_windows: false,
            small_windows_after: Some(6),
            small_window_anywhere: false,
            share_windows: false,
            tab_previews: true,
            peek_from_pinned: true,
            copy_without_trackers: true,
            recent_tabs: true,
            float_videos: true,
            name_downloads: false,
            name_pinned: false,
            link_summaries: false,
            developer_mode: false,
            welcome: false,
        }
    }
}

pub struct SettingsFile {
    path: PathBuf,
    is_new: bool,
    settings: Settings,
}

impl SettingsFile {
    pub fn open(folder: &Path) -> Self {
        let path = folder.join("settings.json");
        let settings = read_json(&path).unwrap_or_else(|error| {
            eprintln!("alp: cannot read the settings: {error}");
            None
        });
        Self { settings: settings.unwrap_or_default(), is_new: !path.exists(), path }
    }

    /// Whether there was no file at the start.
    pub fn is_new(&self) -> bool {
        self.is_new
    }

    pub fn get(&self) -> Settings {
        self.settings
    }

    /// Another running Alp may have changed them.
    pub fn reload(&mut self) {
        if let Ok(Some(settings)) = read_json(&self.path) {
            self.settings = settings;
        }
    }

    pub fn change(&mut self, change: impl FnOnce(&mut Settings)) -> io::Result<()> {
        let _lock = lock(&self.path)?;
        // Another running Alp may have changed them.
        let mut settings: Settings = read_json(&self.path)?.unwrap_or_default();
        change(&mut settings);
        replace_file(&self.path, &serde_json::to_vec_pretty(&settings)?)?;
        self.settings = settings;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use std::fs;

    use super::*;

    #[test]
    fn keeps_the_search_engine_and_survives_a_damaged_file() {
        let folder = std::env::temp_dir().join(format!("alp-settings-{}", std::process::id()));
        let mut file = SettingsFile::open(&folder);
        assert_eq!(file.get().search, SearchEngine::DuckDuckGo);
        file.change(|settings| settings.search = SearchEngine::Startpage).unwrap();
        assert_eq!(SettingsFile::open(&folder).get().search, SearchEngine::Startpage);

        for content in ["{", "{}", r#"{"search":"unknown"}"#] {
            fs::write(folder.join("settings.json"), content).unwrap();
            assert_eq!(SettingsFile::open(&folder).get(), Settings::default(), "{content}");
        }
        fs::remove_dir_all(folder).unwrap();
    }
}
