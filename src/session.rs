// Copyright (C) 2026 PierrunoYT
// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission under GPLv3 section 7: see LICENSE-EXCEPTION.md.

//! The open tabs, kept in the browser profile to restore them at the next start.

use std::{
    collections::BTreeMap,
    fs::{self, File},
    io,
    path::{Path, PathBuf},
    time::{Duration, Instant},
};

use serde::{Deserialize, Serialize};

use crate::{
    profile::{read_json, replace_file, replace_file_often, with_suffix},
    unix_time,
};

/// How old the copy of the file can get. Writing it holds the window up until it is on the disk.
const COPY_AGE: Duration = Duration::from_secs(5 * 60);

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct SavedTab {
    /// Empty for the start page, whose address changes between versions.
    pub url: String,
    pub title: String,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub pinned: bool,
    /// Favorites are pinned tabs that every space shows.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub favorite: bool,
    /// The page that the user has pinned, while the tab may show another one.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub home: Option<String>,
    #[serde(default)]
    pub space: SpaceId,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub folder: Option<FolderId>,
    /// When the user had it on screen last, in seconds since 1970. Older versions did not save this.
    #[serde(default)]
    pub used: u64,
    /// What the user calls it. If it is empty, the title of the page takes its place.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub name: String,
    /// Usually an emoji.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub icon: String,
}

pub type SpaceId = u32;
pub type FolderId = u32;

/// A group of tabs. The sidebar shows one at a time.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Space {
    /// Also the number of the profile this space can create. It only means something on this device.
    pub id: SpaceId,
    /// What all devices know it by. Empty until it is shared.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub key: String,
    pub name: String,
    /// Usually an emoji. If it is empty, the first letter of the name takes its place.
    #[serde(default)]
    pub icon: String,
    /// The hue of the sidebar in degrees.
    #[serde(default)]
    pub color: Option<u16>,
    /// The hue at the other end of the sidebar.
    #[serde(default)]
    pub second_color: Option<u16>,
    /// How strong the colors are, up to 100.
    #[serde(default = "usual_strength")]
    pub strength: u8,
    /// Whether the sidebar is dark. Without this, the system decides.
    #[serde(default)]
    pub dark: Option<bool>,
    /// Use the profile with this space's number, as in older sessions.
    #[serde(default)]
    pub own_logins: bool,
    /// A profile created by another space. This is a store ID, not a link to that space's current choice.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub shared_profile: Option<SpaceId>,
    /// Keep the space's own profile available even after switching away from it.
    #[serde(default)]
    pub had_logins: bool,
}

/// The non-default profiles, including those kept for later.
pub fn logins_in(spaces: &[Space]) -> Vec<SpaceId> {
    let mut profiles: Vec<_> = spaces.iter().flat_map(Space::profiles).collect();
    profiles.sort_unstable();
    profiles.dedup();
    profiles
}

fn usual_strength() -> u8 {
    50
}

impl Space {
    pub fn new(id: SpaceId, name: String) -> Self {
        Self {
            id,
            key: String::new(),
            name,
            icon: String::new(),
            color: None,
            second_color: None,
            strength: usual_strength(),
            dark: None,
            own_logins: false,
            shared_profile: None,
            had_logins: false,
        }
    }

    pub fn profile(&self) -> Option<SpaceId> {
        if self.own_logins { Some(self.id) } else { self.shared_profile }
    }

    pub fn profiles(&self) -> impl Iterator<Item = SpaceId> {
        let own = (self.own_logins || self.had_logins).then_some(self.id);
        own.into_iter().chain(self.shared_profile)
    }

    /// A profile can outlive the space that created it, until the last space lets it go.
    pub fn unused_profiles(&self, remaining: &[Space]) -> Vec<SpaceId> {
        self.profiles().filter(|id| !Self::keeps_profile(remaining, *id)).collect()
    }

    pub fn keeps_profile(spaces: &[Space], id: SpaceId) -> bool {
        spaces.iter().flat_map(Space::profiles).any(|other| other == id)
    }

    /// Sharing a space never exports a local profile or lets another device choose one here.
    pub fn without_profile(self) -> Self {
        Self { own_logins: false, had_logins: false, shared_profile: None, ..self }
    }
}

/// Tabs that are on screen together, as indices of the saved tabs.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct SavedSplit {
    pub tabs: Vec<usize>,
    /// Whether they are above each other rather than side by side.
    pub stacked: bool,
    /// How much of the room each tab has, compared to the others. Older versions did not save this.
    #[serde(default)]
    pub shares: Vec<f64>,
}

/// Holds pinned tabs of a space.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Folder {
    pub id: FolderId,
    pub space: SpaceId,
    pub name: String,
    pub open: bool,
    /// The folder that this one is in.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub parent: Option<FolderId>,
    /// Whose pull requests on GitHub it shows below its tabs.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub github: Option<String>,
}

impl Folder {
    pub fn new(id: FolderId, space: SpaceId, name: String, parent: Option<FolderId>) -> Self {
        Self { id, space, name, open: true, parent, github: None }
    }
}

/// Puts each folder behind the one that it is in, as the sidebar shows them.
pub fn arrange_folders(folders: &mut Vec<Folder>) {
    fn take(parent: Option<FolderId>, left: &mut Vec<Folder>, folders: &mut Vec<Folder>) {
        while let Some(index) = left.iter().position(|folder| folder.parent == parent) {
            let folder = left.remove(index);
            let id = folder.id;
            folders.push(folder);
            take(Some(id), left, folders);
        }
    }

    let known: Vec<(FolderId, SpaceId)> = folders.iter().map(|folder| (folder.id, folder.space)).collect();
    let mut left = std::mem::take(folders);
    for folder in &mut left {
        let space = folder.space;
        folder.parent.take_if(|parent| !known.contains(&(*parent, space)));
    }
    take(None, &mut left, folders);
    // Only a damaged file has folders that are in each other.
    while let Some(folder) = left.first_mut() {
        folder.parent = None;
        take(None, &mut left, folders);
    }
}

/// The index in the file for each tab, as some tabs cannot be saved.
pub fn saved_places(tabs: &[Option<SavedTab>]) -> Vec<Option<usize>> {
    let mut next = 0..;
    tabs.iter().map(|tab| tab.as_ref().and_then(|_| next.next())).collect()
}

/// The index in the file of the tab that takes the place of one that is not there: the next one on screen, or else
/// the one before.
pub fn place_near(index: usize, shown: &[usize], places: &[Option<usize>]) -> Option<usize> {
    let at = shown.iter().position(|other| *other == index).unwrap_or_default();
    let (before, behind) = shown.split_at(at);
    behind.iter().chain(before.iter().rev()).find_map(|index| places[*index])
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Session {
    pub tabs: Vec<SavedTab>,
    /// The index of the tab to show. Without such a tab, the next start opens a new one.
    pub active: usize,
    /// Never empty once `repair` has run.
    #[serde(default)]
    pub spaces: Vec<Space>,
    /// The space on screen.
    #[serde(default)]
    pub space: SpaceId,
    #[serde(default)]
    pub folders: Vec<Folder>,
    /// The tab that was active last in each space, as an index of `tabs`.
    #[serde(default)]
    pub last: BTreeMap<SpaceId, usize>,
    #[serde(default)]
    pub splits: Vec<SavedSplit>,
    /// The number of the next space. Those of deleted spaces do not come back.
    #[serde(default)]
    pub next_space: SpaceId,
    /// Deleted spaces whose logins may still be there.
    #[serde(default)]
    pub deleted_spaces: Vec<SpaceId>,
}

impl Session {
    /// Whether nothing but titles differs.
    fn same_tabs(&self, other: &Self) -> bool {
        let same = |(one, two): (&SavedTab, &SavedTab)| {
            let SavedTab { url, title: _, pinned, favorite, home, space, folder, used: _, name, icon } = one;
            (url, pinned, favorite, home, space, folder, name, icon)
                == (&two.url, &two.pinned, &two.favorite, &two.home, &two.space, &two.folder, &two.name, &two.icon)
        };
        (self.active, self.space, self.tabs.len()) == (other.active, other.space, other.tabs.len())
            && self.spaces == other.spaces
            && self.folders == other.folders
            && self.last == other.last
            && self.splits == other.splits
            && self.next_space == other.next_space
            && self.deleted_spaces == other.deleted_spaces
            && self.tabs.iter().zip(&other.tabs).all(same)
    }

    /// Makes sure that every tab is in a space that exists. Files of older versions have none.
    fn repair(&mut self) {
        if self.spaces.is_empty() {
            self.spaces.push(Space::new(0, "Main".into()));
        }
        let profiles = logins_in(&self.spaces);
        self.deleted_spaces.retain(|id| !profiles.contains(id));
        let numbers = self.spaces.iter().map(|space| space.id).chain(profiles);
        let next = numbers.chain(self.deleted_spaces.iter().copied()).max().map_or(0, |id| id + 1);
        self.next_space = self.next_space.max(next);
        let first = self.spaces[0].id;
        let Self { tabs, spaces, space, folders, .. } = self;
        let exists = |id: SpaceId| spaces.iter().any(|space| space.id == id);
        if !exists(*space) {
            *space = first;
        }
        folders.retain(|folder| exists(folder.space));
        arrange_folders(folders);
        for tab in tabs {
            if !exists(tab.space) {
                tab.space = first;
            }
            let holds = |folder: &Folder| Some(folder.id) == tab.folder && folder.space == tab.space;
            if !tab.pinned || !folders.iter().any(holds) {
                tab.folder = None;
            }
        }
    }
}

pub struct SessionFile {
    path: PathBuf,
    /// Takes the place of a file that is damaged because the computer has lost its power.
    copy: PathBuf,
    copied: Option<Instant>,
    saved: Session,
    lost: bool,
    /// Locked as long as this Alp runs.
    _lock: File,
}

impl SessionFile {
    /// Returns `None` if another running Alp uses the file. Its tabs must neither be opened twice nor
    /// be overwritten.
    pub fn open(folder: &Path) -> io::Result<Option<Self>> {
        fs::create_dir_all(folder)?;
        let (path, lock_file) = (folder.join("session.json"), folder.join("session.lock"));
        // Alp never deletes the second one, so it tells whether there have been spaces before.
        let is_new = !path.exists() && !lock_file.exists();
        let lock = File::create(lock_file)?;
        match lock.try_lock() {
            Ok(()) => {}
            Err(fs::TryLockError::WouldBlock) => return Ok(None),
            Err(fs::TryLockError::Error(error)) => return Err(error),
        }
        let copy = with_suffix(&path, ".copy");
        // Without knowing the tabs of the last time, do not replace them.
        let mut saved: Option<Session> = read_json(&path)?;
        let lost = saved.is_none();
        // Somebody who has deleted the file wants to start anew.
        if lost && path.exists() {
            saved = read_json(&copy)?;
        }
        let mut saved = saved.unwrap_or_else(|| {
            // The logins of the lost spaces may still be there, so their numbers must not come back.
            let id = if is_new { 0 } else { unix_time() as SpaceId };
            Session { spaces: vec![Space::new(id, "Main".into())], space: id, ..Session::default() }
        });
        saved.repair();
        Ok(Some(Self { path, copy, copied: None, saved, lost, _lock: lock }))
    }

    /// Whether the file was damaged or missing, so that the tabs and spaces do not tell what the user has deleted. Its
    /// copy may be older.
    pub fn is_lost(&self) -> bool {
        self.lost
    }

    /// Whether another Alp with these tabs is running.
    pub fn is_in_use(folder: &Path) -> bool {
        let lock = File::options().write(true).open(folder.join("session.lock"));
        lock.is_ok_and(|lock| matches!(lock.try_lock(), Err(fs::TryLockError::WouldBlock)))
    }

    /// The logins of the window that keeps its tabs, for the others. Undoing something there can bring those of deleted
    /// spaces back.
    pub fn logins(folder: &Path) -> io::Result<Vec<SpaceId>> {
        let session: Session = read_json(&folder.join("session.json"))?.unwrap_or_default();
        Ok([logins_in(&session.spaces), session.deleted_spaces].concat())
    }

    pub fn saved(&self) -> &Session {
        &self.saved
    }

    /// Titles alone are only worth a write when Alp closes, because some pages change them all the time.
    pub fn save(&mut self, session: Session, closing: bool) -> io::Result<()> {
        if !closing && session.same_tabs(&self.saved) {
            return Ok(());
        }
        let content = serde_json::to_vec(&session)?;
        if closing {
            // Even without a change, as the last one may not be on the disk yet.
            replace_file(&self.path, &content)?;
            // Now it would only keep tabs that the user has closed.
            let _ = fs::remove_file(&self.copy);
        } else {
            if self.copied.is_none_or(|copied| copied.elapsed() >= COPY_AGE) {
                replace_file(&self.copy, &content)?;
                self.copied = Some(Instant::now());
            }
            replace_file_often(&self.path, &content)?;
        }
        self.saved = session;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn session(url: &str, title: &str) -> Session {
        let tab = SavedTab {
            url: url.into(),
            title: title.into(),
            pinned: false,
            favorite: false,
            home: None,
            space: 0,
            folder: None,
            used: 0,
            name: String::new(),
            icon: String::new(),
        };
        let mut session = Session { tabs: vec![tab], ..Session::default() };
        session.repair();
        session
    }

    #[test]
    fn puts_tabs_of_missing_spaces_and_folders_somewhere_else() {
        let mut lost = session("https://example.com/", "");
        lost.space = 7;
        lost.folders = vec![Folder::new(1, 7, "Gone".into(), None)];
        lost.tabs[0] = SavedTab { pinned: true, space: 7, folder: Some(1), ..lost.tabs[0].clone() };
        lost.repair();
        assert_eq!((lost.space, lost.tabs[0].space, lost.tabs[0].folder), (0, 0, None));
        assert!(lost.folders.is_empty());

        // A folder only holds pinned tabs of its own space.
        lost.spaces.push(Space::new(1, "Work".into()));
        lost.folders = vec![Folder::new(1, 1, "News".into(), None)];
        for (pinned, space, kept) in [(true, 1, Some(1)), (true, 0, None), (false, 1, None)] {
            lost.tabs[0] = SavedTab { pinned, space, folder: Some(1), ..lost.tabs[0].clone() };
            lost.repair();
            assert_eq!(lost.tabs[0].folder, kept);
        }
    }

    #[test]
    fn finds_a_place_for_tabs_that_cannot_be_saved() {
        let tab = || Some(session("https://example.com/", "").tabs.remove(0));
        let places = saved_places(&[tab(), None, tab(), None, tab()]);
        assert_eq!(places, [Some(0), None, Some(1), None, Some(2)]);
        // The third is in another space. The last one is pinned, and thus in front.
        assert_eq!(place_near(1, &[4, 0, 1, 3], &places), Some(0));
        assert_eq!(place_near(1, &[1, 3, 4], &places), Some(2));
        assert_eq!(place_near(1, &[1, 3], &places), None);
        assert_eq!(place_near(0, &[], &[]), None);
    }

    #[test]
    fn puts_folders_behind_the_ones_that_they_are_in() {
        let arranged = |list: &[(FolderId, SpaceId, Option<FolderId>)]| {
            let folder = |&(id, space, parent)| Folder::new(id, space, String::new(), parent);
            let mut folders: Vec<Folder> = list.iter().map(folder).collect();
            arrange_folders(&mut folders);
            folders.iter().map(|folder| (folder.id, folder.parent)).collect::<Vec<_>>()
        };
        let nested = [(3, 0, Some(2)), (1, 0, None), (2, 0, Some(1)), (4, 0, None), (5, 0, Some(1))];
        assert_eq!(arranged(&nested), [(1, None), (2, Some(1)), (3, Some(2)), (5, Some(1)), (4, None)]);
        // One that is gone, one in another space, and two that are in each other.
        assert_eq!(arranged(&[(1, 0, Some(9)), (2, 1, Some(1))]), [(1, None), (2, None)]);
        assert_eq!(arranged(&[(1, 0, Some(2)), (2, 0, Some(1))]), [(1, None), (2, Some(1))]);
    }

    #[test]
    fn saves_pinned_tabs_at_once_and_reads_files_without_them() {
        let folder = std::env::temp_dir().join(format!("alp-pinned-{}", std::process::id()));
        fs::create_dir_all(&folder).unwrap();
        let old = r#"{"tabs":[{"url":"https://example.com/","title":""}],"active":0}"#;
        fs::write(folder.join("session.json"), old).unwrap();
        let mut file = SessionFile::open(&folder).unwrap().unwrap();
        let mut pinned = session("https://example.com/", "");
        assert_eq!(*file.saved(), pinned);
        pinned.tabs[0].pinned = true;
        file.save(pinned, false).unwrap();
        drop(file);
        assert!(SessionFile::open(&folder).unwrap().unwrap().saved().tabs[0].pinned);
        fs::remove_dir_all(folder).unwrap();
    }

    #[test]
    fn profiles_survive_their_creator_and_are_not_redirected_by_it() {
        let mut main = Space { own_logins: true, ..Space::new(0, "Main".into()) };
        let work = Space { shared_profile: Some(0), had_logins: true, ..Space::new(5, "Work".into()) };
        assert_eq!(main.profile(), work.profile());
        main.own_logins = false;
        main.had_logins = true;
        main.shared_profile = Some(5);
        assert_eq!(main.profile(), Some(5));
        assert_eq!(work.profile(), Some(0));
        assert!(main.unused_profiles(std::slice::from_ref(&work)).is_empty());
        let mut session = Session { spaces: vec![work], deleted_spaces: vec![0], ..Session::default() };
        session.repair();
        assert!(session.deleted_spaces.is_empty());
        let kept: Session = serde_json::from_str(&serde_json::to_string(&session).unwrap()).unwrap();
        assert_eq!(kept.spaces[0].profile(), Some(0));
        assert_eq!(logins_in(&kept.spaces), [0, 5]);
        assert_eq!(kept.spaces[0].unused_profiles(&[]), [5, 0]);
    }

    #[test]
    fn tells_other_windows_all_logins() {
        let folder = std::env::temp_dir().join(format!("alp-session-logins-{}", std::process::id()));
        assert!(SessionFile::logins(&folder).unwrap().is_empty());
        let mut file = SessionFile::open(&folder).unwrap().unwrap();
        let mut kept = session("https://example.com/", "");
        kept.spaces.push(Space { own_logins: true, ..Space::new(1, "Work".into()) });
        kept.spaces.push(Space { had_logins: true, ..Space::new(2, "Trip".into()) });
        // The third has become a folder.
        kept.deleted_spaces = vec![3];
        file.save(kept, false).unwrap();
        assert_eq!(SessionFile::logins(&folder).unwrap(), [1, 2, 3]);
        drop(file);
        fs::remove_dir_all(folder).unwrap();
    }

    #[test]
    fn restores_the_copy_of_a_damaged_file() {
        let folder = std::env::temp_dir().join(format!("alp-session-copy-{}", std::process::id()));
        let (path, copy) = (folder.join("session.json"), folder.join("session.json.copy"));
        let mut file = SessionFile::open(&folder).unwrap().unwrap();
        file.save(session("https://one.test/", ""), false).unwrap();
        file.save(session("https://two.test/", ""), false).unwrap();
        drop(file);
        // The file itself is newer.
        let file = SessionFile::open(&folder).unwrap().unwrap();
        assert_eq!((file.saved(), file.is_lost()), (&session("https://two.test/", ""), false));
        drop(file);
        // What is left after a power failure.
        for damaged in [&b""[..], &[0; 100]] {
            fs::write(&path, damaged).unwrap();
            let mut file = SessionFile::open(&folder).unwrap().unwrap();
            // The user may have deleted more since, and other devices must not take the difference for a change.
            assert_eq!((file.saved(), file.is_lost()), (&session("https://one.test/", ""), true));
            // Nothing has changed.
            file.save(session("https://one.test/", ""), false).unwrap();
        }
        let mut file = SessionFile::open(&folder).unwrap().unwrap();
        file.save(session("https://one.test/", ""), true).unwrap();
        drop(file);
        assert!(!copy.exists());
        let file = SessionFile::open(&folder).unwrap().unwrap();
        assert_eq!((file.saved(), file.is_lost()), (&session("https://one.test/", ""), false));
        drop(file);
        // The user wants to start anew.
        fs::rename(&path, &copy).unwrap();
        assert!(SessionFile::open(&folder).unwrap().unwrap().saved().tabs.is_empty());
        fs::remove_dir_all(folder).unwrap();
    }

    #[test]
    fn restores_what_the_last_run_saved_and_shares_it_with_nobody() {
        let folder = std::env::temp_dir().join(format!("alp-session-{}", std::process::id()));
        let mut file = SessionFile::open(&folder).unwrap().unwrap();
        let empty = || Session { spaces: vec![Space::new(0, "Main".into())], next_space: 1, ..Session::default() };
        assert_eq!(*file.saved(), empty());
        assert!(SessionFile::open(&folder).unwrap().is_none());
        assert!(SessionFile::is_in_use(&folder));

        file.save(session("https://example.com/", ""), false).unwrap();
        file.save(session("https://example.com/", "(1) Chat"), false).unwrap();
        drop(file);
        let mut file = SessionFile::open(&folder).unwrap().unwrap();
        assert_eq!(*file.saved(), session("https://example.com/", ""));
        file.save(session("https://example.com/", "Chat"), true).unwrap();
        drop(file);
        let file = SessionFile::open(&folder).unwrap().unwrap();
        assert_eq!(*file.saved(), session("https://example.com/", "Chat"));
        assert!(!file.is_lost());
        drop(file);

        fs::write(folder.join("session.json"), "{").unwrap();
        let file = SessionFile::open(&folder).unwrap().unwrap();
        assert!(file.is_lost() && file.saved().tabs.is_empty());
        // The first space may have been deleted, with its logins still there.
        let [space] = &*file.saved().spaces else { panic!("there is not one space") };
        assert!(space.id > 0 && file.saved().space == space.id && file.saved().next_space > space.id);
        drop(file);
        assert_eq!(fs::read_to_string(folder.join("session.json.damaged")).unwrap(), "{");

        // A folder in its place cannot be read either.
        fs::remove_file(folder.join("session.json")).unwrap();
        fs::create_dir(folder.join("session.json")).unwrap();
        assert!(SessionFile::open(&folder).is_err());
        fs::remove_dir_all(folder).unwrap();
    }
}
