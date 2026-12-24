// Copyright (C) 2026 PierrunoYT
// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission under GPLv3 section 7: see LICENSE-EXCEPTION.md.

//! Ad blocking with the lists that uBlock Origin uses by default. WebKit gets them and blocks by itself.
//! WebView2 cannot do that, so Ferrium checks each request there.

use std::{
    cell::{Cell, RefCell},
    fs, io,
    path::{Path, PathBuf},
    sync::mpsc::{self, Receiver, TryRecvError},
    thread,
    time::{Duration, Instant, SystemTime},
};

use adblock::{
    FilterSet,
    lists::{ParseOptions, RuleTypes},
    request::Request,
    resources::PermissionMask,
};
use serde::{Deserialize, Serialize};
use url::Url;

use crate::{
    directives::translate,
    platform,
    profile::{lock, replace_file},
};

struct List {
    file: &'static str,
    url: &'static str,
    /// Whether its rules may run the scripts that can change anything on a page. As in uBlock Origin, only
    /// its own lists may.
    trusted: bool,
}

const LISTS: [List; 9] = [
    List {
        file: "ublock-filters.txt",
        url: "https://ublockorigin.github.io/uAssets/filters/filters.min.txt",
        trusted: true,
    },
    List {
        file: "ublock-badware.txt",
        url: "https://ublockorigin.github.io/uAssets/filters/badware.min.txt",
        trusted: true,
    },
    List {
        file: "ublock-privacy.txt",
        url: "https://ublockorigin.github.io/uAssets/filters/privacy.min.txt",
        trusted: true,
    },
    List {
        file: "ublock-quick-fixes.txt",
        url: "https://ublockorigin.github.io/uAssets/filters/quick-fixes.min.txt",
        trusted: true,
    },
    List {
        file: "ublock-unbreak.txt",
        url: "https://ublockorigin.github.io/uAssets/filters/unbreak.min.txt",
        trusted: true,
    },
    List {
        file: "easylist.txt",
        url: "https://ublockorigin.github.io/uAssets/thirdparties/easylist.txt",
        trusted: false,
    },
    List {
        file: "easyprivacy.txt",
        url: "https://ublockorigin.github.io/uAssets/thirdparties/easyprivacy.txt",
        trusted: false,
    },
    List {
        file: "urlhaus.txt",
        url: "https://malware-filter.gitlab.io/urlhaus-filter/urlhaus-filter-agh-online.txt",
        trusted: false,
    },
    List {
        file: "peter-lowe.txt",
        url: "https://pgl.yoyo.org/adservers/serverlist.php?hostformat=adblockplus&showintro=1&mimetype=plaintext",
        trusted: false,
    },
];
/// Sites change to get around the rules, and the lists follow within hours. Lists that are still the same
/// are not downloaded again.
const LIST_LIFETIME: Duration = Duration::from_secs(24 * 60 * 60);
const RETRY: Duration = Duration::from_secs(10 * 60);
const CHECK_AGAIN: Duration = Duration::from_secs(60 * 60);
/// How often to look whether the worker has finished.
const WORKER_CHECK: Duration = Duration::from_millis(50);
/// How long the first tab waits for the lists at most. Reading them takes a third of that.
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

/// The rules of a list that apply to Ferrium, and whether it is trusted.
pub type ListText = (String, bool);

/// What the worker has done.
struct Update {
    /// Missing if the lists are the same as before.
    list: Option<platform::PreparedList>,
    /// The other lists can still be used after this.
    error: Option<io::Error>,
}

pub struct Blocker {
    settings_file: PathBuf,
    lists_folder: PathBuf,
    settings: RefCell<Settings>,
    /// Missing until the lists have been loaded.
    pub filter: RefCell<Option<platform::Filter>>,
    /// Reads or downloads the lists, and prepares them.
    worker: RefCell<Option<Receiver<Update>>>,
    list_loaded: Cell<bool>,
    next_check: Cell<Instant>,
}

impl Blocker {
    /// Starts to read the lists, if there are any.
    pub fn open(folder: &Path) -> Self {
        let settings_file = folder.join("adblock.json");
        let blocker = Self {
            settings: RefCell::new(Settings::read(&settings_file)),
            settings_file,
            lists_folder: folder.join("lists"),
            filter: RefCell::new(None),
            worker: RefCell::new(None),
            list_loaded: Cell::new(false),
            next_check: Cell::new(Instant::now()),
        };
        if blocker.has_lists() {
            blocker.update();
        }
        blocker
    }

    fn has_lists(&self) -> bool {
        LISTS.iter().any(|list| self.lists_folder.join(list.file).exists())
    }

    /// Waits for the lists that `open` reads, so that they also cover the first page.
    pub fn first_list(&self) -> Option<platform::PreparedList> {
        let update = self.worker.borrow().as_ref()?.recv_timeout(MAX_WAIT).ok()?;
        *self.worker.borrow_mut() = None;
        self.finish(update)
    }

    fn finish(&self, Update { list, error }: Update) -> Option<platform::PreparedList> {
        let now = Instant::now();
        if list.is_some() {
            self.list_loaded.set(true);
        }
        self.next_check.set(if error.is_some() { now + RETRY } else { now });
        if let Some(error) = error {
            eprintln!("ferrium: cannot update the ad blocker: {error}");
        }
        list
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

    /// Whether to keep the page from opening a popup with this address.
    pub fn blocks_popup(&self, page: &str, url: &str) -> bool {
        self.is_active_on(page)
            && self.filter.borrow().as_ref().is_some_and(|filter| {
                Request::new(url, page, "popup", "").is_ok_and(|request| {
                    platform::engine(filter).check_network_request(&request).should_block()
                })
            })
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
                Err(TryRecvError::Disconnected) => {
                    Some(Update { list: None, error: Some(io::Error::other("the worker failed")) })
                }
                Ok(update) => Some(update),
            },
        };
        if let Some(update) = finished {
            *self.worker.borrow_mut() = None;
            let list = self.finish(update);
            return (self.next_check.get(), list);
        }
        if now < self.next_check.get() {
            return (self.next_check.get(), None);
        }
        // Old lists are better than none until the new ones have arrived.
        let read = !self.list_loaded.get() && self.has_lists();
        if !self.is_enabled() || (!read && !LISTS.iter().any(|list| is_outdated(list, &self.lists_folder))) {
            self.next_check.set(now + CHECK_AGAIN);
            return (self.next_check.get(), None);
        }
        let (sender, receiver) = mpsc::channel();
        let folder = self.lists_folder.clone();
        thread::spawn(move || {
            let (changed, error) = if read { (true, None) } else { download_lists(&folder) };
            let lists = if changed { read_lists(&folder) } else { Vec::new() };
            let list = (!lists.is_empty()).then(|| platform::prepare_list(lists));
            let _ = sender.send(Update { list, error });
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

fn is_outdated(list: &List, folder: &Path) -> bool {
    let modified = fs::metadata(folder.join(list.file)).and_then(|file| file.modified());
    // A date in the future counts as new.
    modified.map_or(true, |modified| modified.elapsed().unwrap_or_default() > LIST_LIFETIME)
}

/// Downloads the outdated lists. Returns whether any has changed, and one of the errors.
fn download_lists(folder: &Path) -> (bool, Option<io::Error>) {
    let results: Vec<io::Result<bool>> = thread::scope(|scope| {
        let outdated = LISTS.iter().filter(|list| is_outdated(list, folder));
        let downloads: Vec<_> =
            outdated.map(|list| scope.spawn(move || download_list(list, folder))).collect();
        let failed = |_| Err(io::Error::other("the download crashed"));
        downloads.into_iter().map(|download| download.join().unwrap_or_else(failed)).collect()
    });
    let changed = results.iter().any(|result| matches!(result, Ok(true)));
    (changed, results.into_iter().find_map(Result::err))
}

/// Uses the `curl` of the system, which keeps its encryption up to date. Returns whether the list is new.
fn download_list(list: &List, folder: &Path) -> io::Result<bool> {
    fs::create_dir_all(folder)?;
    let file = folder.join(list.file);
    let _lock = lock(&file)?;
    let new = file.with_extension("download");
    let _ = fs::remove_file(&new);
    let mut curl = platform::curl();
    curl.args(["--silent", "--show-error", "--fail", "--location", "--proto", "=https"])
        .args(["--compressed", "--max-time", "120", "--output"])
        .arg(&new);
    if file.exists() {
        // The server only sends a list that has changed since.
        curl.arg("--time-cond").arg(&file);
    }
    let output = curl.arg(list.url).output()?;
    let fail = |reason: &str| Err(io::Error::other(format!("{}: {reason}", list.url)));
    if !output.status.success() {
        return fail(String::from_utf8_lossy(&output.stderr).trim());
    }
    // `curl` leaves an empty file or none if the list has not changed.
    if file.exists() && fs::metadata(&new).map_or(true, |new| new.len() == 0) {
        let _ = fs::remove_file(new);
        fs::File::options().write(true).open(file)?.set_modified(SystemTime::now())?;
        return Ok(false);
    }
    if !is_list(&fs::read_to_string(&new)?) {
        return fail("this is not a filter list");
    }
    fs::rename(new, file)?;
    Ok(true)
}

/// A network that wants a login first may answer a download with its own page.
fn is_list(text: &str) -> bool {
    text.starts_with(['[', '!'])
}

/// Removes damaged files, so that they are downloaded again.
fn read_lists(folder: &Path) -> Vec<ListText> {
    let read = |list: &List| {
        let file = folder.join(list.file);
        let text = fs::read(&file).ok()?;
        match String::from_utf8(text) {
            Ok(text) if is_list(&text) => Some((translate(&text), list.trusted)),
            _ => {
                let _ = fs::remove_file(file);
                None
            }
        }
    };
    LISTS.iter().filter_map(read).collect()
}

pub fn parse_lists(lists: &[ListText], rule_types: RuleTypes, for_webkit: bool) -> FilterSet {
    // Only the debug mode keeps what the conversion for WebKit needs.
    let mut filters = FilterSet::new(for_webkit);
    for (text, trusted) in lists {
        // The same bit as in `assets/ublock/convert.mjs`.
        let permissions = PermissionMask::from_bits((*trusted).into());
        let options = ParseOptions { permissions, rule_types, ..Default::default() };
        filters.add_filter_list(text.clone(), options);
    }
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
