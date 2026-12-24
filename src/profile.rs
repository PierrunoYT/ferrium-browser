// Copyright (C) 2026 PierrunoYT
// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission under GPLv3 section 7: see LICENSE-EXCEPTION.md.

//! What the files that Ferrium keeps in the browser profile have in common.

use std::{fs, io, path::Path};

/// Writes the whole file. The old one stays intact if Ferrium stops halfway.
pub fn replace_file(path: &Path, content: &[u8]) -> io::Result<()> {
    if let Some(folder) = path.parent() {
        fs::create_dir_all(folder)?;
    }
    let mut new = path.as_os_str().to_owned();
    new.push(".new");
    fs::write(&new, content)?;
    fs::rename(new, path)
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
