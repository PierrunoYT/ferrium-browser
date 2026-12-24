// Copyright (C) 2026 PierrunoYT
// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission under GPLv3 section 7: see LICENSE-EXCEPTION.md.

//! The settings, kept in the browser profile. The ad blocker has its own.

use std::{
    fs, io,
    path::{Path, PathBuf},
};

use serde::{Deserialize, Serialize};

use crate::profile::{lock, replace_file};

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

#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Settings {
    #[serde(default)]
    pub search: SearchEngine,
}

pub struct SettingsFile {
    path: PathBuf,
    settings: Settings,
}

impl SettingsFile {
    pub fn open(folder: &Path) -> Self {
        let path = folder.join("settings.json");
        Self { settings: read(&path), path }
    }

    pub fn get(&self) -> Settings {
        self.settings
    }

    pub fn change(&mut self, change: impl FnOnce(&mut Settings)) -> io::Result<()> {
        let _lock = lock(&self.path)?;
        // Another running Ferrium may have changed them.
        let mut settings = read(&self.path);
        change(&mut settings);
        replace_file(&self.path, &serde_json::to_vec_pretty(&settings)?)?;
        self.settings = settings;
        Ok(())
    }
}

fn read(path: &Path) -> Settings {
    fs::read(path).ok().and_then(|json| serde_json::from_slice(&json).ok()).unwrap_or_default()
}

#[cfg(test)]
mod tests {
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
