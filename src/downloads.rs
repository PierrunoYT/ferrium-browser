// Copyright (C) 2026 PierrunoYT
// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission under GPLv3 section 7: see LICENSE-EXCEPTION.md.

//! The downloads of this window, for macOS and Linux. WebView2 has its own list.

use std::path::{Path, PathBuf};

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum State {
    Running,
    Done,
    Failed,
}

#[derive(Debug)]
pub struct Download {
    url: String,
    pub path: PathBuf,
    pub state: State,
}

impl Download {
    pub fn name(&self) -> String {
        self.path.file_name().unwrap_or_default().to_string_lossy().into_owned()
    }
}

#[derive(Default)]
pub struct Downloads {
    /// The last one started last.
    list: Vec<Download>,
}

impl Downloads {
    /// Starts with the last one.
    pub fn list(&self) -> impl Iterator<Item = &Download> {
        self.list.iter().rev()
    }

    pub fn start(&mut self, url: String, path: PathBuf) {
        // The new one replaces the file, as after the user has deleted the first one.
        self.list.retain(|download| download.path != path);
        self.list.push(Download { url, path, state: State::Running });
    }

    /// Records the end of a download. WebKit often only names it by its address. Returns the name of the file,
    /// unless several from this address are running and nobody can tell which one it was.
    pub fn finish(&mut self, url: &str, path: Option<&Path>, success: bool) -> Option<String> {
        let is_running = |download: &&mut Download| {
            let is_same = path.map_or(download.url == url, |path| download.path == path);
            download.state == State::Running && is_same
        };
        let mut running = self.list.iter_mut().filter(is_running);
        let first = running.next()?;
        let is_only_one = running.next().is_none();
        first.state = if success { State::Done } else { State::Failed };
        is_only_one.then(|| first.name())
    }

    /// Forgets a download. The file stays.
    pub fn remove(&mut self, path: &Path) {
        self.list.retain(|download| download.path != path);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_only_downloads_it_can_tell_apart() {
        let mut downloads = Downloads::default();
        for (url, path) in [("a", "/d/1.pdf"), ("b", "/d/2.pdf"), ("a", "/d/3.pdf")] {
            downloads.start(url.into(), path.into());
        }
        assert_eq!(downloads.finish("b", None, false).as_deref(), Some("2.pdf"));
        assert_eq!(downloads.finish("a", None, true), None);
        assert_eq!(downloads.finish("a", None, true).as_deref(), Some("3.pdf"));
        assert_eq!(downloads.finish("a", None, true), None);
        let list: Vec<_> = downloads.list().map(|download| (download.name(), download.state)).collect();
        let expected = [("3.pdf", State::Done), ("2.pdf", State::Failed), ("1.pdf", State::Done)];
        assert_eq!(list, expected.map(|(name, state)| (name.to_owned(), state)));

        downloads.start("c".into(), "/d/1.pdf".into());
        assert_eq!(downloads.list().count(), 3);
        downloads.start("c".into(), "/d/4.pdf".into());
        assert_eq!(downloads.finish("c", Some(Path::new("/d/4.pdf")), true).as_deref(), Some("4.pdf"));
        downloads.remove(Path::new("/d/4.pdf"));
        downloads.remove(Path::new("/d/1.pdf"));
        assert_eq!(downloads.list().count(), 2);
    }
}
