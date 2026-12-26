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
    Qwant,
    Startpage,
}

impl SearchEngine {
    pub const ALL: [Self; 7] = [
        Self::DuckDuckGo,
        Self::Bing,
        Self::Brave,
        Self::Ecosia,
        Self::Google,
        Self::Qwant,
        Self::Startpage,
    ];

    pub fn name(self) -> &'static str {
        match self {
            Self::DuckDuckGo => "DuckDuckGo",
            Self::Bing => "Bing",
            Self::Brave => "Brave Search",
            Self::Ecosia => "Ecosia",
            Self::Google => "Google",
            Self::Qwant => "Qwant",
            Self::Startpage => "Startpage",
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
            Self::Qwant => ("https://www.qwant.com/", "q"),
            Self::Startpage => ("https://www.startpage.com/do/search", "query"),
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Settings {
    pub search: SearchEngine,
    /// Whether to look for new versions of Ferrium.
    pub check_version: bool,
    /// Whether to open the tabs of the last time at the start.
    pub restore_tabs: bool,
    /// Whether to show the bookmarks below the address bar.
    pub bookmarks_bar: bool,
}

impl Default for Settings {
    fn default() -> Self {
        Self { search: SearchEngine::default(), check_version: true, restore_tabs: true, bookmarks_bar: false }
    }
}

pub struct SettingsFile {
    path: PathBuf,
    settings: Settings,
}

impl SettingsFile {
    pub fn open(folder: &Path) -> Self {
        let path = folder.join("settings.json");
        let settings = read_json(&path).unwrap_or_else(|error| {
            eprintln!("ferrium: cannot read the settings: {error}");
            None
        });
        Self { settings: settings.unwrap_or_default(), path }
    }

    pub fn get(&self) -> Settings {
        self.settings
    }

    /// Another running Ferrium may have changed them.
    pub fn reload(&mut self) {
        if let Ok(Some(settings)) = read_json(&self.path) {
            self.settings = settings;
        }
    }

    pub fn change(&mut self, change: impl FnOnce(&mut Settings)) -> io::Result<()> {
        let _lock = lock(&self.path)?;
        // Another running Ferrium may have changed them.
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
        let folder = std::env::temp_dir().join(format!("ferrium-settings-{}", std::process::id()));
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
