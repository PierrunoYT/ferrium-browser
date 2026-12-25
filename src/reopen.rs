// Copyright (C) 2026 PierrunoYT
// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission under GPLv3 section 7: see LICENSE-EXCEPTION.md.

//! The addresses to open again after WebView2 crashed, as far as they are not in the session file. Each window
//! has its own file, with one address per line. They can be too long for a command line, and in a file they are
//! not lost if Ferrium fails to start again: the next one that the user starts opens them.
//!
//! Next to each file is another one, which is locked as long as somebody takes care of the addresses.

use std::{
    env,
    fs::{self, File},
    io,
    path::{Path, PathBuf},
    process::{self, Child},
    thread,
    time::{Duration, Instant},
};

/// The environment variable with the file of the window that crashed, for the Ferrium that replaces it.
pub const REOPEN: &str = "FERRIUM_REOPEN";
/// How long the window that crashed waits for the one that replaces it.
const PATIENCE: Duration = Duration::from_secs(60);

/// Addresses that a window has left behind.
pub struct Left {
    file: PathBuf,
    pub addresses: String,
    /// Missing in the Ferrium that replaces the window, which holds the lock itself.
    lock: Option<File>,
}

impl Left {
    fn read(file: PathBuf, lock: Option<File>) -> Option<Self> {
        Some(Self { addresses: fs::read_to_string(&file).ok()?, file, lock })
    }

    /// Forgets the addresses, once they are open.
    pub fn delete(self) {
        let _ = fs::remove_file(&self.file);
        if self.lock.is_some() {
            let _ = fs::remove_file(lock_file(&self.file));
        }
    }
}

/// What this Ferrium should open again.
pub fn left(folder: Option<&Path>) -> Vec<Left> {
    match (env::var_os(REOPEN), folder) {
        (Some(own), _) => Left::read(own.into(), None).into_iter().collect(),
        (None, Some(folder)) => abandoned(folder),
        (None, None) => Vec::new(),
    }
}

/// The addresses that nobody else is about to open.
fn abandoned(folder: &Path) -> Vec<Left> {
    let files = fs::read_dir(folder).into_iter().flatten().flatten().map(|file| file.path());
    let is_one = |file: &PathBuf| {
        let name = file.file_name().unwrap_or_default().to_string_lossy();
        name.starts_with("reopen") && name.ends_with(".txt")
    };
    let take = |file: PathBuf| {
        let lock = File::create(lock_file(&file)).ok()?;
        lock.try_lock().ok()?;
        // Another one may have opened and deleted them just now.
        Left::read(file, Some(lock))
    };
    files.filter(is_one).filter_map(take).collect()
}

fn lock_file(file: &Path) -> PathBuf {
    file.with_extension("lock")
}

/// The addresses of this window, from the crash until another Ferrium has opened them.
pub struct Pending {
    file: PathBuf,
    _lock: File,
}

impl Pending {
    pub fn save(folder: &Path, addresses: &[String]) -> io::Result<Self> {
        let file = folder.join(format!("reopen-{}.txt", process::id()));
        let lock = File::create(lock_file(&file))?;
        lock.lock()?;
        let pending = Self { file, _lock: lock };
        if !addresses.is_empty() {
            fs::write(&pending.file, addresses.join("\n"))?;
        }
        Ok(pending)
    }

    pub fn file(&self) -> &Path {
        &self.file
    }

    /// Keeps other Ferriums away from the addresses until the new one has opened them, or has failed to.
    pub fn wait_for(self, new: &mut Child) {
        let end = Instant::now() + PATIENCE;
        while self.file.exists() && Instant::now() < end && matches!(new.try_wait(), Ok(None)) {
            thread::sleep(Duration::from_millis(50));
        }
    }
}

impl Drop for Pending {
    fn drop(&mut self) {
        let _ = fs::remove_file(lock_file(&self.file));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_one_opens_the_addresses_of_a_crashed_window() {
        let folder = env::temp_dir().join(format!("ferrium-reopen-{}", process::id()));
        fs::create_dir_all(&folder).unwrap();
        let addresses = ["https://a.test/".to_owned(), "https://b.test/".to_owned()];
        let pending = Pending::save(&folder, &addresses).unwrap();
        assert!(abandoned(&folder).is_empty(), "the window still asks the user");
        let own = Left::read(pending.file().to_owned(), None).unwrap();
        assert_eq!(own.addresses, "https://a.test/\nhttps://b.test/");

        // The new Ferrium did not start.
        drop(pending);
        let mut first = abandoned(&folder);
        assert_eq!(first.len(), 1);
        assert!(abandoned(&folder).is_empty(), "another one is opening them");
        first.remove(0).delete();
        assert!(abandoned(&folder).is_empty());

        // Files of earlier versions have no lock.
        fs::write(folder.join("reopen.txt"), "https://old.test/").unwrap();
        let old = abandoned(&folder).remove(0);
        assert_eq!(old.addresses, "https://old.test/");
        old.delete();
        drop(Pending::save(&folder, &[]).unwrap());
        assert_eq!(fs::read_dir(&folder).unwrap().count(), 0);
        fs::remove_dir_all(folder).unwrap();
    }
}
