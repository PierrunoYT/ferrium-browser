// Copyright (C) 2026 PierrunoYT
// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission under GPLv3 section 7: see LICENSE-EXCEPTION.md.

//! The downloads of this window. WebView2 has its own list, but some versions leave it empty.

use std::path::{Path, PathBuf};

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum State {
    Running,
    Done,
    Failed,
    /// It has ended, but nobody can tell how.
    Unclear,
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
    /// The addresses of downloads that have ended while others from there were running, and whether they
    /// succeeded.
    ended: Vec<(String, bool)>,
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
    /// unless several from this address were running and nobody can tell which one it was.
    pub fn finish(&mut self, url: &str, path: Option<&Path>, success: bool) -> Option<String> {
        let is_running = |download: &&mut Download| {
            let is_same = path.map_or(download.url == url, |path| download.path == path);
            download.state == State::Running && is_same
        };
        let mut running = self.list.iter_mut().filter(is_running);
        let first = running.next()?;
        if running.next().is_none() && !self.ended.iter().any(|(ended, _)| ended == url) {
            first.state = if success { State::Done } else { State::Failed };
            return Some(first.name());
        }
        self.ended.push((url.to_owned(), success));
        self.settle(url);
        None
    }

    /// Records how the downloads from this address have ended once none of them is running anymore.
    fn settle(&mut self, url: &str) {
        let results: Vec<bool> =
            self.ended.iter().filter(|(ended, _)| ended == url).map(|(_, success)| *success).collect();
        let is_running = |download: &&mut Download| download.state == State::Running && download.url == url;
        let running: Vec<&mut Download> = self.list.iter_mut().filter(is_running).collect();
        if results.len() < running.len() {
            return;
        }
        let state = match (results.contains(&true), results.contains(&false)) {
            (true, false) => State::Done,
            (false, true) => State::Failed,
            _ => State::Unclear,
        };
        for download in running {
            download.state = state;
        }
        self.ended.retain(|(ended, _)| ended != url);
    }

    /// Forgets a download. The file stays.
    pub fn remove(&mut self, path: &Path) {
        let removed: Vec<Download> = self.list.extract_if(.., |download| download.path == path).collect();
        for Download { url, .. } in removed {
            self.settle(&url);
        }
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
        assert_eq!(states(&downloads), [State::Running, State::Failed, State::Running]);
        assert_eq!(downloads.finish("a", None, true), None);
        assert_eq!(downloads.finish("a", None, true), None);
        assert_eq!(states(&downloads), [State::Done, State::Failed, State::Done]);

        downloads.start("c".into(), "/d/1.pdf".into());
        assert_eq!(downloads.list().count(), 3);
        downloads.start("c".into(), "/d/4.pdf".into());
        assert_eq!(downloads.finish("c", Some(Path::new("/d/4.pdf")), true).as_deref(), Some("4.pdf"));
        downloads.remove(Path::new("/d/4.pdf"));
        downloads.remove(Path::new("/d/1.pdf"));
        assert_eq!(downloads.list().count(), 2);
    }

    #[test]
    fn does_not_guess_which_download_failed() {
        let mut downloads = Downloads::default();
        downloads.start("a".into(), "/d/1.pdf".into());
        downloads.start("a".into(), "/d/2.pdf".into());
        assert_eq!(downloads.finish("a", None, true), None);
        assert_eq!(downloads.finish("a", None, false), None);
        assert_eq!(states(&downloads), [State::Unclear, State::Unclear]);

        // The next ones have nothing to do with those.
        downloads.start("a".into(), "/d/3.pdf".into());
        assert_eq!(downloads.finish("a", None, true).as_deref(), Some("3.pdf"));

        // Without the one that the user removes, no other can be running.
        downloads.start("a".into(), "/d/4.pdf".into());
        downloads.start("a".into(), "/d/5.pdf".into());
        assert_eq!(downloads.finish("a", None, true), None);
        downloads.remove(Path::new("/d/4.pdf"));
        assert_eq!(states(&downloads)[0], State::Done);
    }

    fn states(downloads: &Downloads) -> Vec<State> {
        downloads.list().map(|download| download.state).collect()
    }
}
