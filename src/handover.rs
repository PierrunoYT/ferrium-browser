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
    while file.exists() {
        if Instant::now() > end {
            // Whoever deletes the file opens the addresses.
            return Ok(fs::remove_file(file).is_err());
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
