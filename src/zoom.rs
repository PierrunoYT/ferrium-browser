// Copyright (C) 2026 PierrunoYT
// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission under GPLv3 section 7: see LICENSE-EXCEPTION.md.

//! How large the user wants the pages of each site, kept in the browser profile.

use std::{
    collections::BTreeMap,
    io,
    path::{Path, PathBuf},
};

use crate::profile::{lock, read_json, replace_file};

/// What zooming in and out goes through, as in other browsers.
const LEVELS: [f64; 17] =
    [0.25, 0.33, 0.5, 0.67, 0.75, 0.8, 0.9, 1.0, 1.1, 1.25, 1.5, 1.75, 2.0, 2.5, 3.0, 4.0, 5.0];
/// Engines do not return exactly the number that they got.
const TOLERANCE: f64 = 0.005;

/// The next level above this one.
pub fn larger(zoom: f64) -> f64 {
    LEVELS.into_iter().find(|level| *level > zoom + TOLERANCE).unwrap_or(LEVELS[LEVELS.len() - 1])
}

/// The next level below this one.
pub fn smaller(zoom: f64) -> f64 {
    LEVELS.into_iter().rev().find(|level| *level < zoom - TOLERANCE).unwrap_or(LEVELS[0])
}

pub fn is_normal(zoom: f64) -> bool {
    (zoom - 1.0).abs() < TOLERANCE
}

/// What shares a zoom level with this address: the host, or the kind of address if there is none, such as `file:`.
fn site(url: &str) -> Option<String> {
    let url = url::Url::parse(url).ok()?;
    Some(url.host_str().map_or_else(|| format!("{}:", url.scheme()), str::to_owned))
}

pub fn same_site(url: &str, other: &str) -> bool {
    site(url) == site(other)
}

pub struct ZoomLevels {
    path: PathBuf,
    /// Those of the sites that do not have the normal size.
    levels: BTreeMap<String, f64>,
    /// A private window uses the levels, but leaves no trace of the sites it changes.
    private: bool,
}

impl ZoomLevels {
    pub fn open(folder: &Path, private: bool) -> Self {
        let path = folder.join("zoom.json");
        let levels = read_json(&path).unwrap_or_else(|error| {
            eprintln!("ferrium: cannot read the zoom levels: {error}");
            None
        });
        Self { levels: levels.unwrap_or_default(), path, private }
    }

    pub fn get(&self, url: &str) -> f64 {
        let level = site(url).and_then(|site| self.levels.get(&site).copied());
        level.unwrap_or(1.0).clamp(LEVELS[0], LEVELS[LEVELS.len() - 1])
    }

    /// Another running Ferrium may have changed them. Returns whether it has.
    pub fn reload(&mut self) -> bool {
        if self.private {
            return false;
        }
        match read_json(&self.path) {
            Ok(Some(levels)) if levels != self.levels => {
                self.levels = levels;
                true
            }
            _ => false,
        }
    }

    pub fn set(&mut self, url: &str, zoom: f64) -> io::Result<()> {
        let Some(site) = site(url) else { return Ok(()) };
        let zoom = zoom.clamp(LEVELS[0], LEVELS[LEVELS.len() - 1]);
        self.change(|levels| {
            if is_normal(zoom) {
                levels.remove(&site);
            } else {
                levels.insert(site, zoom);
            }
        })
    }

    /// The names of the sites tell where the user has been. A private window deletes them, too, as it does with
    /// the history.
    pub fn clear(&mut self) -> io::Result<()> {
        let _lock = lock(&self.path)?;
        replace_file(&self.path, b"{}")?;
        self.levels.clear();
        Ok(())
    }

    fn change(&mut self, change: impl FnOnce(&mut BTreeMap<String, f64>)) -> io::Result<()> {
        if self.private {
            change(&mut self.levels);
            return Ok(());
        }
        let _lock = lock(&self.path)?;
        let mut levels = read_json(&self.path)?.unwrap_or_default();
        change(&mut levels);
        replace_file(&self.path, &serde_json::to_vec(&levels)?)?;
        self.levels = levels;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn steps_through_the_levels_and_stops_at_the_ends() {
        assert_eq!((larger(1.0), smaller(1.0)), (1.1, 0.9));
        // What an engine makes of 1.1.
        assert_eq!((larger(1.100_000_023), smaller(1.100_000_023)), (1.25, 1.0));
        // Between two levels, after turning the mouse wheel.
        assert_eq!((larger(1.2), smaller(1.2)), (1.25, 1.1));
        assert_eq!((larger(5.0), smaller(0.25)), (5.0, 0.25));
    }

    #[test]
    fn keeps_the_level_of_each_site() {
        let folder = std::env::temp_dir().join(format!("ferrium-zoom-{}", std::process::id()));
        let mut levels = ZoomLevels::open(&folder, false);
        let mut other = ZoomLevels::open(&folder, false);
        levels.set("https://a.test/page", 1.5).unwrap();
        other.set("https://b.test/", 0.5).unwrap();
        // The other window must not have lost the first one.
        let both = ZoomLevels::open(&folder, false);
        assert_eq!((both.get("https://a.test/?other"), both.get("https://b.test/")), (1.5, 0.5));
        assert_eq!(both.get("https://c.test/"), 1.0);
        assert!(levels.reload() && !levels.reload());

        levels.set("https://a.test/", 1.0).unwrap();
        assert!(!std::fs::read_to_string(folder.join("zoom.json")).unwrap().contains("a.test"));

        let mut private = ZoomLevels::open(&folder, true);
        assert_eq!(private.get("https://b.test/"), 0.5);
        private.set("https://secret.test/", 2.0).unwrap();
        assert_eq!(private.get("https://secret.test/"), 2.0);
        assert!(!std::fs::read_to_string(folder.join("zoom.json")).unwrap().contains("secret"));

        private.clear().unwrap();
        assert!(levels.reload());
        assert_eq!(ZoomLevels::open(&folder, false).get("https://b.test/"), 1.0);
        std::fs::remove_dir_all(folder).unwrap();
    }

    #[test]
    fn files_and_the_start_page_have_their_own_level() {
        assert!(same_site("file:///a.html", "file:///b/c.html"));
        assert!(!same_site("file:///a.html", "http://file/"));
        assert!(!same_site("file:///a.html", crate::START));
        assert!(!same_site("https://a.test/", "https://b.test/"));
    }
}
