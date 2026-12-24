// Copyright (C) 2026 PierrunoYT
// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission under GPLv3 section 7: see LICENSE-EXCEPTION.md.

//! The open tabs, kept in the browser profile to restore them at the next start.

use std::{
    fs::{self, File},
    io,
    path::{Path, PathBuf},
};

use serde::{Deserialize, Serialize};

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct SavedTab {
    /// Empty for the start page, whose address changes between versions.
    pub url: String,
    pub title: String,
}

#[derive(Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Session {
    pub tabs: Vec<SavedTab>,
    pub active: usize,
}

impl Session {
    fn same_addresses(&self, other: &Self) -> bool {
        self.active == other.active
            && self.tabs.iter().map(|tab| &tab.url).eq(other.tabs.iter().map(|tab| &tab.url))
    }
}

pub struct SessionFile {
    path: PathBuf,
    saved: Session,
    /// Locked as long as this Ferrium runs.
    _lock: File,
}

impl SessionFile {
    /// Returns `None` if another running Ferrium uses the file. Its tabs must neither be opened twice nor
    /// be overwritten.
    pub fn open(folder: &Path) -> io::Result<Option<Self>> {
        fs::create_dir_all(folder)?;
        let lock = File::create(folder.join("session.lock"))?;
        match lock.try_lock() {
            Ok(()) => {}
            Err(fs::TryLockError::WouldBlock) => return Ok(None),
            Err(fs::TryLockError::Error(error)) => return Err(error),
        }
        let path = folder.join("session.json");
        // A damaged file must not keep Ferrium from starting.
        let saved = fs::read(&path).ok().and_then(|json| serde_json::from_slice(&json).ok());
        Ok(Some(Self { path, saved: saved.unwrap_or_default(), _lock: lock }))
    }

    pub fn saved(&self) -> &Session {
        &self.saved
    }

    /// Titles alone are only worth a write when Ferrium closes, because some pages change them all the time.
    pub fn save(&mut self, session: Session, closing: bool) -> io::Result<()> {
        let unchanged =
            if closing { session == self.saved } else { session.same_addresses(&self.saved) };
        if unchanged {
            return Ok(());
        }
        // Replacing the file leaves the old one intact if Ferrium stops halfway.
        let new = self.path.with_extension("json.new");
        fs::write(&new, serde_json::to_vec(&session)?)?;
        fs::rename(new, &self.path)?;
        self.saved = session;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn session(url: &str, title: &str) -> Session {
        Session { tabs: vec![SavedTab { url: url.into(), title: title.into() }], active: 0 }
    }

    #[test]
    fn restores_what_the_last_run_saved_and_shares_it_with_nobody() {
        let folder = std::env::temp_dir().join(format!("ferrium-session-{}", std::process::id()));
        let mut file = SessionFile::open(&folder).unwrap().unwrap();
        assert_eq!(*file.saved(), Session::default());
        assert!(SessionFile::open(&folder).unwrap().is_none());

        file.save(session("https://example.com/", ""), false).unwrap();
        file.save(session("https://example.com/", "(1) Chat"), false).unwrap();
        drop(file);
        let mut file = SessionFile::open(&folder).unwrap().unwrap();
        assert_eq!(*file.saved(), session("https://example.com/", ""));
        file.save(session("https://example.com/", "Chat"), true).unwrap();
        drop(file);
        let file = SessionFile::open(&folder).unwrap().unwrap();
        assert_eq!(*file.saved(), session("https://example.com/", "Chat"));
        drop(file);

        fs::write(folder.join("session.json"), "{").unwrap();
        assert_eq!(*SessionFile::open(&folder).unwrap().unwrap().saved(), Session::default());
        fs::remove_dir_all(folder).unwrap();
    }
}
