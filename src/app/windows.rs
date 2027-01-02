// Copyright (C) 2026 PierrunoYT
// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission under GPLv3 section 7: see LICENSE-EXCEPTION.md.

//! Other windows, which are processes of their own, and moving tabs to them.

use std::{
    io,
    thread::{self, JoinHandle},
    time::{Duration, Instant},
};

#[cfg(not(target_os = "linux"))]
use crate::platform;
use crate::{
    App, UserEvent, address,
    launch::{self, Kind},
    placement::Place,
    tab::{TabId, is_lasting},
};

/// How often to look whether the other window has opened a page.
const WORKER_CHECK: Duration = Duration::from_millis(100);

/// How long after the window has opened a link can be the one that has started Alp.
#[cfg(target_os = "macos")]
const FIRST_LINK: Duration = Duration::from_secs(2);

/// A tab that stays here until another window has opened its page.
pub struct Moving {
    pub tab: TabId,
    url: String,
    /// Opens the page there. Missing once that is done.
    worker: Option<JoinHandle<io::Result<()>>>,
}

impl App {
    /// Whether this is a further window next to the main one, but not a small one.
    pub fn is_another(&self) -> bool {
        self.kind() == Kind::Another
    }

    pub fn kind(&self) -> Kind {
        if self.private {
            Kind::Private
        } else if self.small {
            Kind::Small
        } else if self.session.is_some() {
            Kind::Main
        } else {
            Kind::Another
        }
    }

    /// Where this window is, or where it goes back to, so that the next one opens there.
    fn place_for_next(&self) -> Option<Place> {
        self.place().or(Some(Place { position: self.placement.position, size: self.placement.size }))
    }

    pub fn open_window(&self, kind: Kind) -> wry::Result<()> {
        #[cfg(windows)]
        platform::allow_others_to_focus();
        if let Err(error) = launch::open_window(kind, self.place_for_next()) {
            eprintln!("alp: cannot open a window: {error}");
            self.notify("Could not open a new window")?;
        }
        Ok(())
    }

    /// Whether a tab can go to another window. It moves by its address, so a pinned one would lose its pin.
    pub fn can_move(&self, index: usize) -> bool {
        self.linked.is_none() && self.address_to_move(index).is_some()
    }

    /// The address that a tab moves with. If the user has asked for another page that is still loading, it is that one.
    fn address_to_move(&self, index: usize) -> Option<String> {
        let tab = &self.tabs[index];
        let saved = tab.save().filter(|saved| !saved.pinned)?;
        let next = tab.pending.as_deref().filter(|url| tab.loading && is_lasting(url));
        let url = next.map_or(saved.url, |url| address::without_password(url).into());
        Some(url).filter(|url| !url.is_empty())
    }

    /// Whether a tab can go to a new window. The only one would just leave an empty window behind.
    pub fn can_move_to_new(&self, index: usize) -> bool {
        self.can_move(index) && self.tabs.iter().filter(|tab| tab.peek_of.is_none()).count() > 1
    }

    /// Whether this window has tabs that can go to the main one. Those of a private window must not.
    pub fn can_move_to_main(&self) -> bool {
        !self.linked_follower() && matches!(self.kind(), Kind::Another | Kind::Small)
    }

    pub fn move_to_new_window(&mut self, index: usize) -> wry::Result<()> {
        if !self.can_move_to_new(index) {
            return Ok(());
        }
        if self.logins_of(self.tabs[index].space).is_some() {
            return self.notify("This space has its own logins, which only this window can use");
        }
        let (kind, beside) = (if self.private { Kind::Private } else { Kind::Another }, self.place_for_next());
        self.start_moving(index, move |url| launch::move_to_window(kind, beside, url));
        Ok(())
    }

    pub fn move_to_main(&mut self, index: usize) {
        if self.can_move_to_main() && self.can_move(index) {
            self.start_moving(index, launch::move_to_main);
        }
    }

    fn start_moving(&mut self, index: usize, open: impl FnOnce(&str) -> io::Result<()> + Send + 'static) {
        let id = self.tabs[index].id;
        let Some(url) = self.address_to_move(index) else { return };
        if self.moving.iter().any(|moving| moving.tab == id) {
            return;
        }
        #[cfg(windows)]
        platform::allow_others_to_focus();
        let address = url.clone();
        self.moving.push(Moving { tab: id, url, worker: Some(thread::spawn(move || open(&address))) });
    }

    /// Keeps a tab here that starts to load another page than the one that it moves with.
    pub fn stop_moving_from(&mut self, id: TabId, url: &str) {
        let url = address::without_password(url);
        self.moving.retain(|moving| moving.tab != id || moving.url == url);
    }

    /// Looks which tabs other windows have opened by now. Returns when to call this again.
    pub fn update_moving(&mut self) -> wry::Result<Option<Instant>> {
        let (proxy, mut has_failed) = (&self.factory.proxy, false);
        self.moving.retain_mut(|moving| {
            let Some(worker) = moving.worker.take_if(|worker| worker.is_finished()) else { return true };
            match worker.join().unwrap_or_else(|_| Err(io::Error::other("the worker has crashed"))) {
                Ok(()) => {
                    // The last tab closes the window, which only an event can do.
                    let _ = proxy.send_event(UserEvent::Moved);
                    true
                }
                Err(error) => {
                    eprintln!("alp: cannot move a tab: {error}");
                    has_failed = true;
                    false
                }
            }
        });
        if has_failed {
            self.notify("Could not open the page in another window, so the tab stays here")?;
        }
        Ok(self.moving.iter().any(|moving| moving.worker.is_some()).then(|| Instant::now() + WORKER_CHECK))
    }

    /// Closes a tab that another window has opened. Returns `false` once none are left.
    pub fn close_moved(&mut self) -> wry::Result<bool> {
        let Some(place) = self.moving.iter().position(|moving| moving.worker.is_none()) else { return Ok(true) };
        let Moving { tab, url, .. } = self.moving.swap_remove(place);
        // The user may have gone on to another page meanwhile, or have pinned the tab.
        let is_same = |index: &usize| {
            let next = self.tabs[*index].pending.as_deref().map(address::without_password);
            next.is_none_or(|next| next == url) && self.address_to_move(*index).as_ref() == Some(&url)
        };
        match self.position(tab).filter(is_same) {
            Some(index) => self.close(index),
            None => Ok(true),
        }
    }

    /// Opens links of other programs. macOS gives them to any window of Alp.
    #[cfg(target_os = "macos")]
    pub fn open_links(&mut self, links: Vec<String>) -> wry::Result<()> {
        // A link that starts Alp arrives right after the window has opened, and belongs there.
        let is_first = self.opened_at.elapsed() < FIRST_LINK;
        let opens_small =
            || platform::profile_dir().is_some_and(|profile| launch::opens_small(&profile, &links));
        if self.session.is_none() || !is_first && opens_small() {
            // The new Alp becomes the small window. Otherwise, it finds the main window, or becomes that.
            match launch::open_links(&links) {
                Ok(()) => return Ok(()),
                Err(error) => eprintln!("alp: cannot open links in another window: {error}"),
            }
        }
        self.open_from_others(&links).map(|_| ())
    }
}
