// Copyright (C) 2026 PierrunoYT
// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission under GPLv3 section 7: see LICENSE-EXCEPTION.md.

//! Hands the addresses of a new Ferrium over to the one that runs already, such as when the user clicks a link
//! in another program. They go through a folder in the browser profile, which only the user can write to. On
//! macOS, the system does this.

use std::{
    fs, io,
    path::{Path, PathBuf},
    process, thread,
    time::{Duration, Instant},
};

use crate::profile::replace_file;

/// How long the running Ferrium may take, which may be busy or an older version that does not know this.
const PATIENCE: Duration = Duration::from_secs(3);
/// When nobody can be waiting anymore for a file to be taken.
const LIFETIME: Duration = Duration::from_secs(60);

/// Where the running Ferrium has to look.
pub fn folder(profile: &Path) -> PathBuf {
    profile.join("open")
}

/// Returns whether the running Ferrium has taken the addresses.
pub fn send(profile: &Path, addresses: &[String]) -> io::Result<bool> {
    let file = folder(profile).join(format!("{}.txt", process::id()));
    let lines: Vec<String> = addresses.iter().map(|address| address.replace(['\r', '\n'], " ")).collect();
    replace_file(&file, lines.join("\n").as_bytes())?;
    let end = Instant::now() + PATIENCE;
    // Without an answer, the file may still be there.
    while file.try_exists().unwrap_or(true) {
        if Instant::now() > end {
            // Whoever deletes the file opens the addresses.
            return match fs::remove_file(file) {
                Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(true),
                deleted => deleted.map(|()| false),
            };
        }
        thread::sleep(Duration::from_millis(20));
    }
    Ok(true)
}

/// Takes the addresses that others have sent.
pub fn receive(profile: &Path) -> Vec<String> {
    let files = fs::read_dir(folder(profile)).into_iter().flatten().flatten().map(|file| file.path());
    let mut addresses = Vec::new();
    for file in files.filter(|file| file.extension().is_some_and(|extension| extension == "txt")) {
        // One that crashed while it waited may have left an old file.
        let modified = fs::metadata(&file).and_then(|file| file.modified());
        let is_new = modified.is_ok_and(|time| time.elapsed().unwrap_or_default() < LIFETIME);
        if let Ok(text) = fs::read_to_string(&file)
            && fs::remove_file(&file).is_ok()
            && is_new
        {
            addresses.extend(text.lines().map(str::to_owned));
        }
    }
    addresses
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    #[cfg(windows)]
    fn addresses_that_nobody_can_take_are_not_lost() {
        use std::os::windows::fs::OpenOptionsExt;

        let profile = std::env::temp_dir().join(format!("ferrium-handover-kept-{}", process::id()));
        let file = folder(&profile).join(format!("{}.txt", process::id()));
        let sender = thread::spawn({
            let profile = profile.clone();
            move || send(&profile, &["https://a.test/".to_owned()])
        });
        // Another program, such as a virus scanner, lets others only read the file.
        let open = || fs::File::options().read(true).share_mode(1).open(&file).ok();
        let scanner = loop {
            if let Some(scanner) = open() {
                break scanner;
            }
            thread::sleep(Duration::from_millis(1));
        };
        assert!(receive(&profile).is_empty());
        assert!(sender.join().unwrap().is_err());
        drop(scanner);
        fs::remove_dir_all(profile).unwrap();
    }

    #[test]
    fn either_the_sender_or_the_receiver_opens_the_addresses() {
        let profile = std::env::temp_dir().join(format!("ferrium-handover-{}", process::id()));
        let addresses = ["https://a.test/?x=1&y".to_owned(), "two\nlines".to_owned()];
        // Nobody is there.
        assert!(!send(&profile, &addresses).unwrap());
        assert!(receive(&profile).is_empty());

        let sender = thread::spawn({
            let profile = profile.clone();
            move || send(&profile, &addresses).unwrap()
        });
        let received = loop {
            let received = receive(&profile);
            if !received.is_empty() {
                break received;
            }
            thread::sleep(Duration::from_millis(5));
        };
        assert_eq!(received, ["https://a.test/?x=1&y", "two lines"]);
        assert!(sender.join().unwrap());

        let old = folder(&profile).join("1.txt");
        fs::write(&old, "https://old.test/").unwrap();
        let file = fs::File::options().write(true).open(&old).unwrap();
        file.set_modified(std::time::SystemTime::now() - 2 * LIFETIME).unwrap();
        drop(file);
        assert!(receive(&profile).is_empty() && !old.exists());
        fs::remove_dir_all(profile).unwrap();
    }
}
