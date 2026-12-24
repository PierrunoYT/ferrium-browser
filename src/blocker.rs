// Copyright (C) 2026 PierrunoYT
// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission under GPLv3 section 7: see LICENSE-EXCEPTION.md.

//! Ad blocking with EasyList. WebKit gets the whole list and blocks by itself. WebView2 cannot do that, so
//! Ferrium checks each request there.

use std::{
    cell::{Cell, RefCell},
    fs, io,
    path::{Path, PathBuf},
    sync::mpsc::{self, Receiver, TryRecvError},
    thread,
    time::{Duration, Instant},
};

use adblock::{FilterSet, lists::ParseOptions};
use serde::{Deserialize, Serialize};
use url::Url;

use crate::{
    platform,
    profile::{lock, replace_file},
};

const LIST_URL: &str = "https://easylist.to/easylist/easylist.txt";
/// EasyList asks for this.
const LIST_LIFETIME: Duration = Duration::from_secs(4 * 24 * 60 * 60);
const RETRY: Duration = Duration::from_secs(10 * 60);
const CHECK_AGAIN: Duration = Duration::from_secs(60 * 60);
/// How often to look whether the worker has finished.
const WORKER_CHECK: Duration = Duration::from_millis(50);
/// How long the first tab waits for the list at most. Reading it takes a tenth of that.
const MAX_WAIT: Duration = Duration::from_millis(500);

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
struct Settings {
    enabled: bool,
    /// Where the user allows ads, without `www.`.
    allowed_sites: Vec<String>,
}

impl Settings {
    fn read(file: &Path) -> Self {
        let saved = fs::read(file).ok().and_then(|json| serde_json::from_slice(&json).ok());
        saved.unwrap_or(Self { enabled: true, allowed_sites: Vec::new() })
    }
}

pub struct Blocker {
    settings_file: PathBuf,
    list_file: PathBuf,
    settings: RefCell<Settings>,
    /// Missing until the list has been loaded.
    pub filter: RefCell<Option<platform::Filter>>,
    /// Reads or downloads the list, and prepares it.
    worker: RefCell<Option<Receiver<io::Result<platform::PreparedList>>>>,
    list_loaded: Cell<bool>,
    next_check: Cell<Instant>,
}

impl Blocker {
    /// Starts to read the list, if there is one.
    pub fn open(folder: &Path) -> Self {
        let settings_file = folder.join("adblock.json");
        let blocker = Self {
            settings: RefCell::new(Settings::read(&settings_file)),
            settings_file,
            list_file: folder.join("easylist.txt"),
            filter: RefCell::new(None),
            worker: RefCell::new(None),
            list_loaded: Cell::new(false),
            next_check: Cell::new(Instant::now()),
        };
        if blocker.list_file.exists() {
            blocker.update();
        }
        blocker
    }

    /// Waits for the list that `open` reads, so that it also covers the first page.
    pub fn first_list(&self) -> Option<platform::PreparedList> {
        let list = self.worker.borrow().as_ref()?.recv_timeout(MAX_WAIT).ok()?;
        *self.worker.borrow_mut() = None;
        self.finish(list)
    }

    fn finish(&self, list: io::Result<platform::PreparedList>) -> Option<platform::PreparedList> {
        let now = Instant::now();
        match list {
            Ok(list) => {
                self.list_loaded.set(true);
                self.next_check.set(now);
                Some(list)
            }
            Err(error) => {
                eprintln!("ferrium: cannot load the list of ads: {error}");
                self.next_check.set(now + RETRY);
                None
            }
        }
    }

    /// Loads the list again, because WebKit lost what it had compiled.
    #[cfg(not(windows))]
    pub fn reload_list(&self) {
        self.list_loaded.set(false);
        self.next_check.set(Instant::now());
    }

    pub fn is_enabled(&self) -> bool {
        self.settings.borrow().enabled
    }

    pub fn allowed_sites(&self) -> Vec<String> {
        self.settings.borrow().allowed_sites.clone()
    }

    /// Whether to block ads on the page at this address.
    pub fn is_active_on(&self, page: &str) -> bool {
        let settings = self.settings.borrow();
        settings.enabled
            && site(page)
                .is_some_and(|host| !settings.allowed_sites.iter().any(|site| belongs_to(&host, site)))
    }

    pub fn enable(&self, enabled: bool) -> io::Result<()> {
        // Turning it on may need the list right away.
        self.next_check.set(Instant::now());
        self.change(|settings| settings.enabled = enabled)
    }

    pub fn allow(&self, page: &str) -> io::Result<()> {
        let Some(site) = site(page) else { return Ok(()) };
        self.change(|settings| {
            if !settings.allowed_sites.contains(&site) {
                settings.allowed_sites.push(site);
            }
        })
    }

    /// Blocks ads again on this page, and on every site that allowed them there.
    pub fn disallow(&self, page: &str) -> io::Result<()> {
        let Some(host) = site(page) else { return Ok(()) };
        self.change(|settings| settings.allowed_sites.retain(|site| !belongs_to(&host, site)))
    }

    /// Removes one of the allowed sites.
    pub fn remove_site(&self, name: &str) -> io::Result<()> {
        self.change(|settings| settings.allowed_sites.retain(|site| site != name))
    }

    fn change(&self, change: impl FnOnce(&mut Settings)) -> io::Result<()> {
        let _lock = lock(&self.settings_file)?;
        // Another running Ferrium may have changed them.
        let mut settings = Settings::read(&self.settings_file);
        change(&mut settings);
        replace_file(&self.settings_file, &serde_json::to_vec_pretty(&settings)?)?;
        *self.settings.borrow_mut() = settings;
        Ok(())
    }

    /// Keeps the list up to date. Returns when to call this again, and the list when there is a new one.
    pub fn update(&self) -> (Instant, Option<platform::PreparedList>) {
        let now = Instant::now();
        let finished = match &*self.worker.borrow() {
            None => None,
            Some(worker) => match worker.try_recv() {
                Err(TryRecvError::Empty) => return (now + WORKER_CHECK, None),
                Err(TryRecvError::Disconnected) => Some(Err(io::Error::other("the worker failed"))),
                Ok(result) => Some(result),
            },
        };
        if let Some(result) = finished {
            *self.worker.borrow_mut() = None;
            let list = self.finish(result);
            return (self.next_check.get(), list);
        }
        if now < self.next_check.get() {
            return (self.next_check.get(), None);
        }
        let age = fs::metadata(&self.list_file).and_then(|file| file.modified()).ok();
        // A date in the future counts as new.
        let age = age.map(|modified| modified.elapsed().unwrap_or_default());
        let download = age.is_none_or(|age| age > LIST_LIFETIME);
        // An old list is better than none until the new one has arrived.
        let read = !self.list_loaded.get() && age.is_some();
        if !self.is_enabled() || (!read && !download) {
            self.next_check.set(now + CHECK_AGAIN);
            return (self.next_check.get(), None);
        }
        let (sender, receiver) = mpsc::channel();
        let file = self.list_file.clone();
        thread::spawn(move || {
            let saved = if read { read_list(&file).ok() } else { None };
            // This also replaces a damaged file.
            let list = saved.map_or_else(|| download_list(&file), Ok);
            let _ = sender.send(list.map(platform::prepare_list));
        });
        *self.worker.borrow_mut() = Some(receiver);
        (now + WORKER_CHECK, None)
    }
}

/// The site of a web page, or `None` for other pages.
fn site(page: &str) -> Option<String> {
    let url = Url::parse(page).ok().filter(|url| matches!(url.scheme(), "http" | "https"))?;
    let host = url.host_str()?;
    // The rest of `www.com` would stand for every site that ends with `.com`.
    let short = host.strip_prefix("www.").filter(|rest| rest.trim_end_matches('.').contains('.'));
    Some(short.unwrap_or(host).to_owned())
}

/// Whether the host is that site or a part of it, such as `sport.news.test` of `news.test`.
fn belongs_to(host: &str, site: &str) -> bool {
    host.strip_suffix(site).is_some_and(|rest| rest.is_empty() || rest.ends_with('.'))
}

/// Uses the `curl` of the system, which keeps its encryption up to date.
fn download_list(file: &Path) -> io::Result<String> {
    let _lock = lock(file)?;
    let new = file.with_extension("download");
    let output = platform::curl()
        .args(["--silent", "--show-error", "--fail", "--location", "--proto", "=https"])
        .args(["--compressed", "--max-time", "120", "--output"])
        .arg(&new)
        .arg(LIST_URL)
        .output()?;
    if !output.status.success() {
        return Err(io::Error::other(String::from_utf8_lossy(&output.stderr).trim().to_owned()));
    }
    let list = read_list(&new)?;
    fs::rename(new, file)?;
    Ok(list)
}

fn read_list(file: &Path) -> io::Result<String> {
    let list = fs::read_to_string(file)?;
    // A network that wants a login first may answer a download with its own page.
    if !list.starts_with("[Adblock") {
        return Err(io::Error::other("the file is not a list of ads"));
    }
    Ok(list)
}

pub fn parse_list(list: String, for_webkit: bool) -> FilterSet {
    // Only the debug mode keeps what the conversion for WebKit needs.
    let mut filters = FilterSet::new(for_webkit);
    filters.add_filter_list(list, ParseOptions::default());
    filters
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn allows_ads_on_chosen_sites_and_their_subdomains() {
        let folder = std::env::temp_dir().join(format!("ferrium-adblock-{}", std::process::id()));
        let blocker = Blocker::open(&folder);
        assert!(blocker.is_active_on("https://www.news.test/a"));
        assert!(!blocker.is_active_on("file:///C:/a.html"));

        blocker.allow("https://www.news.test/a").unwrap();
        for (page, active) in [
            ("http://news.test/", false),
            ("https://sport.news.test/", false),
            ("https://fakenews.test/", true),
            ("https://news.test.evil.test/", true),
        ] {
            assert_eq!(Blocker::open(&folder).is_active_on(page), active, "{page}");
        }

        blocker.disallow("https://sport.news.test/").unwrap();
        assert!(blocker.is_active_on("https://news.test/"));

        // Another running Ferrium.
        Blocker::open(&folder).allow("https://sport.news.test/").unwrap();
        blocker.allow("https://news.test/").unwrap();
        blocker.remove_site("sport.news.test").unwrap();
        assert_eq!(blocker.allowed_sites(), ["news.test"]);
        blocker.remove_site("news.test").unwrap();
        blocker.allow("https://www.com/").unwrap();
        assert!(blocker.is_active_on("https://news.com/") && !blocker.is_active_on("https://www.com/"));
        blocker.enable(false).unwrap();
        assert!(!Blocker::open(&folder).is_active_on("https://news.test/"));
        fs::remove_dir_all(folder).unwrap();
    }
}
