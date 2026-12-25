// Copyright (C) 2026 PierrunoYT
// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission under GPLv3 section 7: see LICENSE-EXCEPTION.md.

//! What the files that Ferrium keeps in the browser profile have in common.

use std::{
    fs::{self, File},
    io,
    path::{Path, PathBuf},
};

use serde::de::DeserializeOwned;

/// Keeps other running Ferriums from changing the file until the result is dropped. Take it before reading
/// what is about to be changed.
pub fn lock(path: &Path) -> io::Result<File> {
    if let Some(folder) = path.parent() {
        fs::create_dir_all(folder)?;
    }
    let lock = File::create(with_suffix(path, ".lock"))?;
    lock.lock()?;
    Ok(lock)
}

/// Reads a file that Ferrium has written, or `None` if there is none. Keeps a copy of a damaged one, so that it
/// can be saved by hand after Ferrium has replaced it.
pub fn read_json<T: DeserializeOwned>(path: &Path) -> io::Result<Option<T>> {
    let json = match fs::read(path) {
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(None),
        json => json?,
    };
    match serde_json::from_slice(&json) {
        Ok(value) => Ok(Some(value)),
        Err(error) => {
            eprintln!("ferrium: {} is damaged: {error}", path.display());
            fs::write(with_suffix(path, ".damaged"), json)?;
            Ok(None)
        }
    }
}

/// Writes the whole file. The old one stays intact if Ferrium stops halfway.
pub fn replace_file(path: &Path, content: &[u8]) -> io::Result<()> {
    if let Some(folder) = path.parent() {
        fs::create_dir_all(folder)?;
    }
    let new = with_suffix(path, ".new");
    fs::write(&new, content)?;
    fs::rename(new, path)
}

fn with_suffix(path: &Path, suffix: &str) -> PathBuf {
    let mut path = path.as_os_str().to_owned();
    path.push(suffix);
    path.into()
}

/// Finds pages by words from their title or address, in any order.
pub struct Search(Vec<String>);

impl Search {
    pub fn new(query: &str) -> Self {
        Self(query.split_whitespace().map(str::to_lowercase).collect())
    }

    pub fn matches(&self, title: &str, url: &str) -> bool {
        if self.0.is_empty() {
            return true;
        }
        let (title, url) = (title.to_lowercase(), url.to_lowercase());
        self.0.iter().all(|word| title.contains(word) || url.contains(word))
    }
}
