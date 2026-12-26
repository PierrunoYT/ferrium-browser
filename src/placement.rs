// Copyright (C) 2026 PierrunoYT
// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission under GPLv3 section 7: see LICENSE-EXCEPTION.md.

//! The size and place of the window, kept in the browser profile for the next start.

use std::{
    io,
    path::{Path, PathBuf},
    time::{Duration, Instant},
};

use serde::{Deserialize, Serialize};
use tao::dpi::{LogicalSize, PhysicalPosition, PhysicalSize};

use crate::profile::{read_json, replace_file};

pub const MIN_SIZE: LogicalSize<f64> = LogicalSize::new(480.0, 320.0);
/// How much of the top of the window has to be on a screen, in logical pixels, so that the user can move it.
const VISIBLE_WIDTH: f64 = 120.0;
/// While something moves the window, such as an animation, there is less time than this between two events.
const STEP: Duration = Duration::from_millis(150);

/// Where a window is that is neither maximized nor minimized nor in fullscreen.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Place {
    /// In physical pixels.
    pub position: Option<(i32, i32)>,
    /// In logical pixels, without the title bar.
    pub size: (f64, f64),
}

/// Finds where the window was before it got maximized. Some systems report steps in between as normal places, or
/// move the window before they tell that it is maximized.
#[derive(Default)]
pub struct Moves(Option<(Instant, Option<Place>)>);

impl Moves {
    /// Takes the place after each move, if it is a normal one. Returns the one before, if the window has rested
    /// there.
    pub fn add(&mut self, now: Instant, place: Option<Place>) -> Option<Place> {
        let (time, before) = self.0.replace((now, place))?;
        before.filter(|_| now.duration_since(time) >= STEP)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Placement {
    /// In physical pixels. `None` before the window has been anywhere.
    pub position: Option<(i32, i32)>,
    /// In logical pixels, without the title bar.
    pub size: (f64, f64),
    /// The size and position are those that the window goes back to.
    pub maximized: bool,
}

impl Default for Placement {
    fn default() -> Self {
        Self { position: None, size: (1280.0, 800.0), maximized: false }
    }
}

impl Placement {
    pub fn set_place(&mut self, Place { position, size }: Place) {
        self.position = position;
        self.size = size;
    }

    pub fn size(&self) -> LogicalSize<f64> {
        LogicalSize::new(self.size.0.max(MIN_SIZE.width), self.size.1.max(MIN_SIZE.height))
    }

    /// The position, unless the screen that the window was on is gone. Each screen comes with its scale.
    pub fn position_on(
        &self,
        screens: impl IntoIterator<Item = (PhysicalPosition<i32>, PhysicalSize<u32>, f64)>,
    ) -> Option<PhysicalPosition<i32>> {
        let (x, y) = self.position?;
        let (left, top) = (i64::from(x), i64::from(y));
        let is_reachable = |(corner, size, scale): (PhysicalPosition<i32>, PhysicalSize<u32>, f64)| {
            let scaled = |length: f64| (length * scale) as i64;
            let right = left + scaled(self.size().width);
            let (screen_left, screen_top) = (i64::from(corner.x), i64::from(corner.y));
            let shown = right.min(screen_left + i64::from(size.width)) - left.max(screen_left);
            // Windows counts an invisible edge, which is above the screen if the window touches its top.
            let from_top = top - screen_top;
            shown >= scaled(VISIBLE_WIDTH) && (scaled(-16.0)..i64::from(size.height) - scaled(32.0)).contains(&from_top)
        };
        screens.into_iter().any(is_reachable).then_some(PhysicalPosition::new(x, y))
    }
}

pub struct PlacementFile {
    path: PathBuf,
    saved: Placement,
}

impl PlacementFile {
    pub fn open(folder: &Path) -> Self {
        let path = folder.join("window.json");
        let saved = read_json(&path).unwrap_or_else(|error| {
            eprintln!("ferrium: cannot read the size of the window: {error}");
            None
        });
        Self { saved: saved.unwrap_or_default(), path }
    }

    pub fn saved(&self) -> Placement {
        self.saved
    }

    pub fn save(&mut self, placement: Placement) -> io::Result<()> {
        if placement != self.saved {
            replace_file(&self.path, &serde_json::to_vec(&placement)?)?;
            self.saved = placement;
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn stays_away_from_screens_that_are_gone() {
        let screen = |x, y| (PhysicalPosition::new(x, y), PhysicalSize::new(1920, 1080), 1.0);
        let at = |x, y| Placement { position: Some((x, y)), ..Default::default() };
        let found = |x, y, screens: &[_]| at(x, y).position_on(screens.iter().copied()).is_some();
        let (main, left) = (screen(0, 0), screen(-1920, 0));

        assert!(found(100, 100, &[main]));
        assert!(found(-8, -8, &[main]));
        assert!(found(-1500, 100, &[main, left]));
        assert!(!found(-1500, 100, &[main]));
        // Only a corner that nobody could grab would show.
        assert!(!found(1900, 100, &[main]));
        assert!(!found(100, 1070, &[main]));
        assert!(!found(100, -200, &[main]));
        assert!(Placement::default().position_on([main]).is_none());
        // Twice as wide in the pixels of this screen, so that half of it shows.
        assert!(!found(-1280, 100, &[main]));
        assert!(found(-1280, 100, &[(main.0, main.1, 2.0)]));
    }

    #[test]
    fn finds_the_place_before_an_animation() {
        let start = Instant::now();
        let place = |x| Some(Place { position: Some((x, 0)), size: (900.0, 700.0) });
        let mut moves = Moves::default();
        let mut add = |milliseconds, place| moves.add(start + Duration::from_millis(milliseconds), place);
        // The user drags the window and lets go of it.
        assert_eq!(add(0, place(1)), None);
        assert_eq!(add(20, place(2)), None);
        // It grows to fill the screen.
        assert_eq!(add(400, place(3)), place(2));
        assert_eq!(add(420, place(4)), None);
        assert_eq!(add(440, None), None);
        // It goes back later.
        assert_eq!(add(5000, place(2)), None);
    }

    #[test]
    fn never_opens_a_window_too_small_to_use() {
        let placement = Placement { size: (-5.0, 0.0), ..Default::default() };
        assert_eq!(placement.size(), MIN_SIZE);
    }

    #[test]
    fn keeps_the_placement_and_survives_a_damaged_file() {
        let folder = std::env::temp_dir().join(format!("ferrium-placement-{}", std::process::id()));
        let mut file = PlacementFile::open(&folder);
        assert_eq!(file.saved(), Placement::default());
        let placement = Placement { position: Some((-3, 7)), size: (900.5, 700.0), maximized: true };
        file.save(placement).unwrap();
        assert_eq!(PlacementFile::open(&folder).saved(), placement);
        std::fs::write(folder.join("window.json"), "{").unwrap();
        assert_eq!(PlacementFile::open(&folder).saved(), Placement::default());
        std::fs::remove_dir_all(folder).unwrap();
    }
}
