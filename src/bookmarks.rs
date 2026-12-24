// Copyright (C) 2026 PierrunoYT
// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission under GPLv3 section 7: see LICENSE-EXCEPTION.md.

//! The bookmarks, kept in the browser profile.

use std::{
    fs, io,
    path::{Path, PathBuf},
};

use serde::{Deserialize, Serialize};

use crate::profile::{lock, replace_file};

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Bookmark {
    pub title: String,
    pub url: String,
}

pub struct Bookmarks {
    path: PathBuf,
    /// In the order in which they were added.
    list: Vec<Bookmark>,
}

impl Bookmarks {
    pub fn open(folder: &Path) -> Self {
        let path = folder.join("bookmarks.json");
        let list = read(&path).unwrap_or_else(|error| {
            eprintln!("ferrium: cannot read the bookmarks: {error}");
            Vec::new()
        });
        Self { path, list }
    }

    pub fn list(&self) -> &[Bookmark] {
        &self.list
    }

    pub fn contains(&self, url: &str) -> bool {
        self.list.iter().any(|bookmark| bookmark.url == url)
    }

    pub fn add(&mut self, bookmark: Bookmark) -> io::Result<()> {
        self.change(|list| {
            if list.iter().all(|other| other.url != bookmark.url) {
                list.push(bookmark);
            }
        })
    }

    pub fn remove(&mut self, url: &str) -> io::Result<()> {
        self.change(|list| list.retain(|bookmark| bookmark.url != url))
    }

    /// Starts from the file, which another running Ferrium may have changed. Fails if it is damaged, rather
    /// than replacing bookmarks that could still be saved by hand.
    fn change(&mut self, change: impl FnOnce(&mut Vec<Bookmark>)) -> io::Result<()> {
        let _lock = lock(&self.path)?;
        let mut list = read(&self.path)?;
        change(&mut list);
        replace_file(&self.path, &serde_json::to_vec_pretty(&list)?)?;
        self.list = list;
        Ok(())
    }
}

fn read(path: &Path) -> io::Result<Vec<Bookmark>> {
    match fs::read(path) {
        Ok(json) => Ok(serde_json::from_slice(&json)?),
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(Vec::new()),
        Err(error) => Err(error),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn bookmark(name: &str) -> Bookmark {
        Bookmark { title: name.into(), url: format!("https://{name}.test/") }
    }

    #[test]
    fn keeps_changes_of_another_window_and_never_replaces_a_damaged_file() {
        let folder = std::env::temp_dir().join(format!("ferrium-bookmarks-{}", std::process::id()));
        let mut one = Bookmarks::open(&folder);
        let mut two = Bookmarks::open(&folder);
        one.add(bookmark("a")).unwrap();
        two.add(bookmark("b")).unwrap();
        one.add(bookmark("b")).unwrap();
        assert_eq!(one.list(), [bookmark("a"), bookmark("b")]);
        one.remove("https://a.test/").unwrap();
        assert_eq!(Bookmarks::open(&folder).list(), [bookmark("b")]);

        let file = folder.join("bookmarks.json");
        fs::write(&file, "[{").unwrap();
        assert!(one.add(bookmark("c")).is_err());
        assert_eq!(fs::read_to_string(&file).unwrap(), "[{");
        fs::remove_dir_all(folder).unwrap();
    }
}
