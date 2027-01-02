// Copyright (C) 2026 PierrunoYT
// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission under GPLv3 section 7: see LICENSE-EXCEPTION.md.

//! The tabs that several windows show together. Each window compares its own with the file that all of them share, and
//! merges what has changed on either side since the last time. Which tab is on screen stays a matter of each window.

use std::{
    collections::{HashMap, HashSet},
    fs, io,
    path::{Path, PathBuf},
    time::{Duration, Instant, SystemTime},
};

use serde::{Deserialize, Serialize};

use crate::{
    profile::{lock, read_json, replace_file},
    session::{FolderId, SavedSplit, SavedTab, Session, SpaceId},
};

/// How long new titles and times of use wait for a write, as some pages change their title all the time.
const REST: Duration = Duration::from_secs(2);
/// Two writes in a row can leave the same time on a file. From this age on, the time tells them apart.
const SETTLED: Duration = Duration::from_secs(3);

/// Everything that the windows share. The file also has the selection of the window that wrote it last, which only
/// means something to a window that opens.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Board {
    pub session: Session,
    /// What all windows know the tabs by, in the order of `session.tabs`.
    pub ids: Vec<String>,
}

impl Board {
    fn check(&self) -> io::Result<()> {
        let mut known = HashSet::new();
        let is_valid = self.ids.len() == self.session.tabs.len()
            && self.ids.iter().all(|id| !id.is_empty() && known.insert(id));
        if is_valid { Ok(()) } else { Err(io::Error::new(io::ErrorKind::InvalidData, "the IDs do not fit the tabs")) }
    }

    fn by_id(&self) -> HashMap<&str, &SavedTab> {
        self.ids.iter().map(String::as_str).zip(&self.session.tabs).collect()
    }

    /// Whether nothing differs but the selection, titles and times of use. The numbers of spaces only matter to the
    /// window that manages these.
    fn is_same(&self, other: &Self, with_numbers: bool) -> bool {
        let same = |(one, two): (&SavedTab, &SavedTab)| {
            let SavedTab { url, title: _, pinned, favorite, home, space, folder, used: _, name, icon } = one;
            (url, pinned, favorite, home, space, folder, name, icon)
                == (&two.url, &two.pinned, &two.favorite, &two.home, &two.space, &two.folder, &two.name, &two.icon)
        };
        let (one, two) = (&self.session, &other.session);
        self.ids == other.ids
            && one.tabs.len() == two.tabs.len()
            && one.tabs.iter().zip(&two.tabs).all(same)
            && one.spaces == two.spaces
            && one.folders == two.folders
            && (!with_numbers || (one.next_space, &one.deleted_spaces) == (two.next_space, &two.deleted_spaces))
    }

    fn has_same_titles(&self, other: &Self) -> bool {
        self.session.tabs.iter().zip(&other.session.tabs).all(|(one, two)| one.title == two.title)
    }

    /// Whether a board with the same tabs lacks titles or times of use from this one.
    fn has_news_for(&self, other: &Self) -> bool {
        let mut tabs = self.session.tabs.iter().zip(&other.session.tabs);
        !self.has_same_titles(other) || tabs.any(|(one, two)| one.used > two.used)
    }
}

/// The time and size of a file, which tell whether it has changed.
type Stamp = (SystemTime, u64);

pub struct Link {
    path: PathBuf,
    board: Board,
    /// What the file has, if `board` is ahead of it.
    base: Option<Board>,
    /// The file that has been read last, unless another write could look the same.
    stamp: Option<Stamp>,
    /// When new titles are worth a write again.
    rests_until: Instant,
}

pub fn path(folder: &Path) -> PathBuf {
    folder.join("linked.json")
}

impl Link {
    /// Starts anew with the tabs of the window that manages the spaces.
    pub fn create(folder: &Path, board: Board) -> io::Result<Self> {
        board.check()?;
        let path = path(folder);
        let _lock = lock(&path)?;
        replace_file(&path, &serde_json::to_vec(&board)?)?;
        Ok(Self::new(path, board))
    }

    /// Takes over the tabs of the windows that are open.
    pub fn join(folder: &Path) -> io::Result<Self> {
        let path = path(folder);
        let _lock = lock(&path)?;
        let board = read(&path)?.ok_or_else(|| io::Error::new(io::ErrorKind::NotFound, "there are no shared tabs"))?;
        Ok(Self::new(path, board))
    }

    fn new(path: PathBuf, board: Board) -> Self {
        Self { path, board, base: None, stamp: None, rests_until: Instant::now() + REST }
    }

    /// The tabs as of the last exchange, with the selection of this window.
    pub fn board(&self) -> &Board {
        &self.board
    }

    /// Shares what this window has changed since the last time, and takes over what the others have. Returns whether the
    /// window has to take over `board`. It must do so before the next exchange, as a tab that it lacks then counts as
    /// closed. Only the owner can change spaces and folders.
    pub fn exchange(&mut self, local: Board, owner: bool) -> io::Result<bool> {
        let base = self.base.as_ref().unwrap_or(&self.board);
        let is_rested = Instant::now() >= self.rests_until;
        let has_changed = !local.is_same(base, owner) || (is_rested && local.has_news_for(base));
        if !has_changed && self.stamp.is_some() && stamp(&self.path) == self.stamp {
            return Ok(false);
        }
        local.check()?;
        let _lock = lock(&self.path)?;
        let stamp = stamp(&self.path);
        let disk = read(&self.path)?;
        let merged = merge(base, &local, disk.as_ref().unwrap_or(base), owner);
        let is_ahead = |disk: &Board| !merged.is_same(disk, true) || (is_rested && merged.has_news_for(disk));
        if disk.as_ref().is_none_or(is_ahead) {
            replace_file(&self.path, &serde_json::to_vec(&merged)?)?;
            (self.base, self.stamp) = (None, None);
            self.rests_until = Instant::now() + REST;
        } else {
            self.base = disk.filter(|disk| merged.has_news_for(disk));
            self.stamp = stamp;
        }
        let must_follow = !merged.is_same(&local, owner) || !merged.has_same_titles(&local);
        self.board = merged;
        Ok(must_follow)
    }
}

fn read(path: &Path) -> io::Result<Option<Board>> {
    let board: Option<Board> = read_json(path)?;
    board.as_ref().map_or(Ok(()), Board::check)?;
    Ok(board)
}

/// Returns `None` if the file is too new to tell it from the next one, or cannot be seen.
fn stamp(path: &Path) -> Option<Stamp> {
    let file = fs::metadata(path).ok()?;
    let time = file.modified().ok()?;
    (time.elapsed().ok()? >= SETTLED).then_some((time, file.len()))
}

/// Applies what differs between `base` and `local` to `disk`.
fn merge(base: &Board, local: &Board, disk: &Board, owner: bool) -> Board {
    let ids = merge_order(&base.ids, &local.ids, &disk.ids);
    let manager = if owner { &local.session } else { &disk.session };
    let (old, mine, theirs) = (base.by_id(), local.by_id(), disk.by_id());
    let tab = |id: &String| {
        let id = id.as_str();
        let mut tab = match (mine.get(id), theirs.get(id)) {
            (Some(mine), Some(theirs)) => merge_tab(old.get(id).unwrap_or(theirs), mine, theirs),
            (mine, theirs) => SavedTab::clone(mine.or(theirs).expect("the order only has tabs of the two")),
        };
        // Its space or folder may have gone in the meantime.
        if let Some(first) = manager.spaces.first()
            && !manager.spaces.iter().any(|space| space.id == tab.space)
        {
            tab.space = first.id;
        }
        let (pinned, space) = (tab.pinned, tab.space);
        let holds = |id: FolderId| manager.folders.iter().any(|folder| (folder.id, folder.space) == (id, space));
        tab.folder.take_if(|id| !pinned || !holds(*id));
        tab
    };
    let tabs = ids.iter().map(tab).collect();
    let session = Session {
        tabs,
        spaces: manager.spaces.clone(),
        folders: manager.folders.clone(),
        next_space: manager.next_space,
        deleted_spaces: manager.deleted_spaces.clone(),
        ..Session::default()
    };
    let mut merged = Board { session, ids };
    keep_selection(local, &mut merged);
    merged
}

/// Changes of the window go before those of others, but only where it has changed something.
fn merge_tab(base: &SavedTab, local: &SavedTab, disk: &SavedTab) -> SavedTab {
    let mut tab = disk.clone();
    // A title belongs to its page.
    if local.url != base.url && local.url != disk.url {
        tab.url.clone_from(&local.url);
        tab.title.clone_from(&local.title);
    } else if local.title != base.title && local.url == disk.url {
        tab.title.clone_from(&local.title);
    }
    let place = |tab: &SavedTab| (tab.pinned, tab.favorite, tab.space, tab.folder);
    let has_moved = place(local) != place(base);
    if has_moved {
        (tab.pinned, tab.favorite, tab.space, tab.folder) = place(local);
    }
    if local.home != base.home || (has_moved && local.pinned != disk.pinned) {
        tab.home.clone_from(&local.home);
    }
    if !tab.pinned {
        tab.home = None;
    }
    if local.name != base.name {
        tab.name.clone_from(&local.name);
    }
    if local.icon != base.icon {
        tab.icon.clone_from(&local.icon);
    }
    tab.used = local.used.max(disk.used);
    tab
}

/// The tabs that are left, in the order of `disk`, except for those that are new or have moved in `local`. These go
/// behind the same tab as there.
fn merge_order(base: &[String], local: &[String], disk: &[String]) -> Vec<String> {
    let places: HashMap<&String, usize> = base.iter().enumerate().map(|(place, id)| (id, place)).collect();
    let (here, there): (HashSet<&String>, HashSet<&String>) = (local.iter().collect(), disk.iter().collect());
    // One that either side has closed since does not come back.
    let left: Vec<&String> = local.iter().filter(|id| there.contains(id) || !places.contains_key(id)).collect();
    let known: Vec<(&String, usize)> = left.iter().filter_map(|id| Some((*id, *places.get(id)?))).collect();
    let numbers: Vec<usize> = known.iter().map(|(_, place)| *place).collect();
    let unmoved: HashSet<&String> = longest_rise(&numbers).into_iter().map(|index| known[index].0).collect();

    let stays = |id: &&String| if here.contains(id) { unmoved.contains(id) } else { !places.contains_key(id) };
    let mut order: Vec<&String> = disk.iter().filter(stays).collect();
    let mut before: Option<&String> = None;
    for id in left {
        if !unmoved.contains(id) {
            let place = before.and_then(|before| order.iter().position(|other| *other == before));
            order.insert(place.map_or(0, |place| place + 1), id);
        }
        before = Some(id);
    }
    order.into_iter().cloned().collect()
}

/// The indices of the most numbers that are in order already, the last one first. The others are those that have moved.
fn longest_rise(numbers: &[usize]) -> Vec<usize> {
    // The index of the least number that a rise of each length can end with.
    let mut ends: Vec<usize> = Vec::new();
    let mut before = Vec::with_capacity(numbers.len());
    for (index, number) in numbers.iter().enumerate() {
        let length = ends.partition_point(|end| numbers[*end] < *number);
        before.push(length.checked_sub(1).map(|shorter| ends[shorter]));
        if length == ends.len() {
            ends.push(index);
        } else {
            ends[length] = index;
        }
    }
    std::iter::successors(ends.last().copied(), |index| before[*index]).collect()
}

/// Brings over what the window has on screen, where its tabs are still there.
fn keep_selection(local: &Board, merged: &mut Board) {
    let places: HashMap<&String, usize> = merged.ids.iter().enumerate().map(|(place, id)| (id, place)).collect();
    let place = |index: usize| places.get(local.ids.get(index)?).copied();
    let (from, to) = (&local.session, &mut merged.session);
    let exists = |id: SpaceId| to.spaces.iter().any(|space| space.id == id);
    let first = to.spaces.first().map_or(from.space, |space| space.id);
    let space = if exists(from.space) { from.space } else { first };
    let is_in = |space: SpaceId| {
        let tabs = &to.tabs;
        move |place: &usize| tabs[*place].favorite || tabs[*place].space == space
    };

    // Without the tab, the next one in the space takes its place, or else the one before.
    let count = local.ids.len();
    let near = || {
        let mut others = (from.active + 1..count).chain((0..from.active).rev());
        others.find_map(|index| place(index).filter(is_in(space)))
    };
    let active = if from.active < count { place(from.active).or_else(near) } else { None };
    let last = from.last.iter().filter(|(space, _)| exists(**space));
    let last = last.filter_map(|(space, index)| Some((*space, place(*index).filter(is_in(*space))?))).collect();
    let split = |split: &SavedSplit| {
        let has_shares = split.shares.len() == split.tabs.len();
        let (mut tabs, mut shares) = (Vec::new(), Vec::new());
        for (number, index) in split.tabs.iter().enumerate() {
            let Some(place) = place(*index) else { continue };
            tabs.push(place);
            if has_shares {
                shares.push(split.shares[number]);
            }
        }
        (tabs.len() > 1).then_some(SavedSplit { tabs, stacked: split.stacked, shares })
    };
    let splits = from.splits.iter().filter_map(split).collect();
    let active = active.unwrap_or(to.tabs.len());
    (to.active, to.space, to.last, to.splits) = (active, space, last, splits);
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::session::{Folder, Space};

    const PAGE: &str = "https://example.com/";

    fn tab(url: &str) -> SavedTab {
        SavedTab {
            url: url.into(),
            title: String::new(),
            pinned: false,
            favorite: false,
            home: None,
            space: 0,
            folder: None,
            used: 0,
            name: String::new(),
            icon: String::new(),
        }
    }

    /// A tab for each letter, all with the same page.
    fn board(ids: &str) -> Board {
        let session = Session {
            tabs: ids.chars().map(|_| tab(PAGE)).collect(),
            spaces: vec![Space::new(0, "Main".into())],
            next_space: 1,
            ..Session::default()
        };
        Board { session, ids: list(ids) }
    }

    fn list(ids: &str) -> Vec<String> {
        ids.chars().map(String::from).collect()
    }

    fn close(board: &mut Board, id: &str) {
        let index = board.ids.iter().position(|other| other == id).unwrap();
        board.ids.remove(index);
        board.session.tabs.remove(index);
    }

    fn open(board: &mut Board, index: usize, id: &str) {
        board.ids.insert(index, id.into());
        board.session.tabs.insert(index, tab(PAGE));
    }

    fn change<'a>(board: &'a mut Board, id: &str) -> &'a mut SavedTab {
        let index = board.ids.iter().position(|other| other == id).unwrap();
        &mut board.session.tabs[index]
    }

    /// A folder that goes again, with the links of two windows.
    struct Windows {
        folder: PathBuf,
        owner: Link,
        other: Link,
    }

    impl Windows {
        fn new(name: &str, board: Board) -> Self {
            let folder = std::env::temp_dir().join(format!("alp-linked-{name}-{}", std::process::id()));
            let owner = Link::create(&folder, board).unwrap();
            let other = Link::join(&folder).unwrap();
            Self { folder, owner, other }
        }

        /// Both windows change their tabs at once. Returns what they have after that.
        fn change(&mut self, owner: impl FnOnce(&mut Board), other: impl FnOnce(&mut Board)) -> Board {
            let (mut first, mut second) = (self.owner.board().clone(), self.other.board().clone());
            owner(&mut first);
            other(&mut second);
            self.owner.exchange(first, true).unwrap();
            self.other.exchange(second, false).unwrap();
            let first = self.owner.board().clone();
            self.owner.exchange(first, true).unwrap();
            assert!(self.owner.board().is_same(self.other.board(), true));
            self.owner.board().clone()
        }
    }

    impl Drop for Windows {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.folder);
        }
    }

    #[test]
    fn merges_orders() {
        for (base, local, disk, merged) in [
            // Only one side has changed something.
            ("abcd", "dxbca", "abcd", "dxbca"),
            ("abcd", "abcd", "dxbca", "dxbca"),
            // Each has moved a tab.
            ("abcdef", "bcadef", "abcfde", "bcafde"),
            // A tab follows the one that it was put behind.
            ("abcd", "acdb", "dabc", "dbac"),
            // Each has opened one, and closed one.
            ("abcd", "bcdx", "yabc", "ybcx"),
            // What one side closes stays closed if the other moves it.
            ("abc", "cab", "ab", "ab"),
            ("abc", "ab", "cab", "ab"),
            ("abc", "", "abc", ""),
            ("", "ab", "", "ab"),
            // Both have brought back the same tab.
            ("a", "ab", "ba", "ab"),
        ] {
            let order = merge_order(&list(base), &list(local), &list(disk));
            assert_eq!(order.concat(), merged, "{base} {local} {disk}");
        }
    }

    #[test]
    fn closes_the_right_one_of_equal_tabs() {
        let mut windows = Windows::new("equal", board("abc"));
        let merged = windows.change(|board| close(board, "b"), |board| open(board, 3, "d"));
        assert_eq!(merged.ids, list("acd"));
        // The other window must not open again what is gone, even if its user does something with it.
        let merged = windows.change(|board| close(board, "a"), |board| change(board, "a").pinned = true);
        assert_eq!(merged.ids, list("cd"));
        // Undoing the closing does bring it back.
        let merged = windows.change(|board| open(board, 0, "a"), |_| {});
        assert_eq!(merged.ids, list("acd"));
    }

    #[test]
    fn keeps_changes_of_both_windows_to_a_tab() {
        let mut windows = Windows::new("tab", board("ab"));
        let merged = windows.change(
            |board| change(board, "a").url = "https://one.test/".into(),
            |board| {
                let tab = change(board, "a");
                (tab.name, tab.title) = ("News".into(), "The page before".into());
                (tab.pinned, tab.home) = (true, Some(PAGE.into()));
                board.ids.swap(0, 1);
                board.session.tabs.swap(0, 1);
            },
        );
        let expected = SavedTab {
            name: "News".into(),
            pinned: true,
            home: Some(PAGE.into()),
            ..tab("https://one.test/")
        };
        assert_eq!((merged.ids, &merged.session.tabs[1]), (list("ba"), &expected));
        // Unpinning also takes the page to come back to, whatever the other one does with that.
        let merged = windows.change(
            |board| {
                let tab = change(board, "a");
                (tab.pinned, tab.home) = (false, None);
            },
            |board| change(board, "a").home = Some("https://one.test/".into()),
        );
        assert_eq!((merged.session.tabs[1].pinned, &merged.session.tabs[1].home), (false, &None));
    }

    #[test]
    fn only_the_owner_changes_spaces_and_folders() {
        let mut start = board("ab");
        start.session.spaces.push(Space::new(1, "Work".into()));
        start.session.folders = vec![Folder::new(1, 0, "News".into(), None)];
        let mut windows = Windows::new("spaces", start);
        let mut local = windows.other.board().clone();
        local.session.spaces.pop();
        local.session.folders[0].name = "Mine".into();
        assert!(windows.other.exchange(local, false).unwrap());
        assert_eq!(windows.other.board().session.spaces.len(), 2);
        assert_eq!(windows.other.board().session.folders[0].name, "News");

        // The other window uses what goes right then.
        let merged = windows.change(
            |board| {
                board.session.spaces.pop();
                board.session.folders.clear();
                board.session.deleted_spaces = vec![1];
            },
            |board| {
                open(board, 2, "c");
                (change(board, "c").space, board.session.space) = (1, 1);
                let tab = change(board, "a");
                (tab.pinned, tab.folder) = (true, Some(1));
            },
        );
        let places = merged.session.tabs.iter().map(|tab| (tab.pinned, tab.space, tab.folder));
        assert_eq!(places.collect::<Vec<_>>(), [(true, 0, None), (false, 0, None), (false, 0, None)]);
        assert_eq!(merged.session.deleted_spaces, [1]);
        assert_eq!(windows.other.board().session.space, 0);
    }

    #[test]
    fn leaves_the_selection_to_each_window() {
        let mut windows = Windows::new("selection", board("abcd"));
        let file = path(&windows.folder);
        let before = fs::read(&file).unwrap();
        let mut local = windows.owner.board().clone();
        local.session.active = 2;
        local.session.last = [(0, 2)].into();
        let split = |tabs: &[usize], shares: &[f64]| SavedSplit {
            tabs: tabs.into(),
            stacked: false,
            shares: shares.into(),
        };
        local.session.splits = vec![split(&[1, 2, 3], &[1.0, 2.0, 3.0]), split(&[0, 9], &[])];
        assert!(!windows.owner.exchange(local.clone(), true).unwrap());
        assert_eq!(fs::read(&file).unwrap(), before);

        // The tab before goes, and so does the one on screen.
        for (id, active, last, kept) in [
            ("a", 1, Some(1), split(&[0, 1, 2], &[1.0, 2.0, 3.0])),
            ("c", 1, None, split(&[0, 1], &[1.0, 3.0])),
        ] {
            let mut other = windows.other.board().clone();
            close(&mut other, id);
            windows.other.exchange(other, false).unwrap();
            assert_eq!(windows.other.board().session.active, 0);
            assert!(windows.owner.exchange(local, true).unwrap());
            let session = &windows.owner.board().session;
            assert_eq!((session.active, session.last.get(&0).copied()), (active, last));
            assert_eq!(session.splits, [kept]);
            local = windows.owner.board().clone();
        }
        // Without a tab to show, there is none afterwards either.
        local.session.active = 7;
        open(&mut local, 0, "e");
        windows.owner.exchange(local, true).unwrap();
        assert_eq!(windows.owner.board().session.active, 3);
    }

    #[test]
    fn titles_wait_but_do_not_get_lost() {
        let mut windows = Windows::new("titles", board("ab"));
        windows.owner.rests_until += 100 * REST;
        let mut local = windows.owner.board().clone();
        (change(&mut local, "a").title, change(&mut local, "a").used) = ("Mail".into(), 5);
        assert!(!windows.owner.exchange(local.clone(), true).unwrap());
        let other = windows.other.board().clone();
        assert!(!windows.other.exchange(other.clone(), false).unwrap());
        // The same again does not make the title of the file count as newer.
        assert!(!windows.owner.exchange(local.clone(), true).unwrap());
        assert_eq!(windows.owner.board().session.tabs[0].title, "Mail");

        windows.owner.rests_until = Instant::now();
        assert!(!windows.owner.exchange(local, true).unwrap());
        assert!(windows.other.exchange(other, false).unwrap());
        let tab = &windows.other.board().session.tabs[0];
        assert_eq!((&*tab.title, tab.used), ("Mail", 5));
    }

    #[test]
    fn notices_changes_after_a_quiet_time() {
        let mut windows = Windows::new("quiet", board("ab"));
        let file = fs::File::options().write(true).open(path(&windows.folder)).unwrap();
        file.set_modified(SystemTime::now() - 2 * SETTLED).unwrap();
        drop(file);
        let local = windows.other.board().clone();
        assert!(!windows.other.exchange(local.clone(), false).unwrap());
        assert!(windows.other.stamp.is_some());
        assert!(!windows.other.exchange(local.clone(), false).unwrap());
        // Two writes of the same size, one right after the other.
        for icon in ["1", "2"] {
            let mut changed = windows.owner.board().clone();
            change(&mut changed, "a").icon = icon.into();
            windows.owner.exchange(changed, true).unwrap();
            let local = windows.other.board().clone();
            assert!(windows.other.exchange(local, false).unwrap());
            assert_eq!(windows.other.board().session.tabs[0].icon, icon);
        }
    }

    #[test]
    fn refuses_ids_that_do_not_fit() {
        let mut windows = Windows::new("ids", board("ab"));
        for ids in [list("a"), list("aa"), vec!["a".into(), String::new()]] {
            let wrong = Board { ids, ..board("ab") };
            assert!(windows.owner.exchange(wrong.clone(), true).is_err());
            fs::write(path(&windows.folder), serde_json::to_vec(&wrong).unwrap()).unwrap();
            assert!(Link::join(&windows.folder).is_err());
        }
        // A new start of the owner makes up for it, and there is nothing to join without one.
        assert!(Link::create(&windows.folder, board("ab")).is_ok());
        fs::remove_file(path(&windows.folder)).unwrap();
        assert_eq!(Link::join(&windows.folder).err().unwrap().kind(), io::ErrorKind::NotFound);
    }
}
