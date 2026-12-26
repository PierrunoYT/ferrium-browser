// Copyright (C) 2026 PierrunoYT
// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission under GPLv3 section 7: see LICENSE-EXCEPTION.md.

//! The visited pages, kept in the browser profile.

use std::{
    collections::HashMap,
    fs::{self, OpenOptions},
    io::{self, Seek, SeekFrom, Write},
    path::{Path, PathBuf},
    time::{SystemTime, UNIX_EPOCH},
};

use serde::{Deserialize, Serialize};

use crate::{
    address::without_password,
    bookmarks::Bookmark,
    profile::{Search, lock, replace_file},
};

const MAX_PAGES: usize = 10_000;
const MAX_SUGGESTIONS: usize = 8;
/// How long after a visit a new title still belongs to it. Some pages keep changing theirs.
const TITLE_SECONDS: u64 = 10;
const WEEK: f64 = 7.0 * 24.0 * 60.0 * 60.0;

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct VisitedPage {
    pub url: String,
    pub title: String,
    /// The last visit, in seconds since 1970.
    pub time: u64,
    visits: u32,
}

/// The file has one page per line. A visit adds a line, which replaces the earlier ones of that page.
pub struct History {
    path: PathBuf,
    /// The last one was visited last.
    pages: Vec<VisitedPage>,
}

impl History {
    pub fn open(folder: &Path) -> Self {
        let path = folder.join("history.jsonl");
        let tidy = || {
            let _lock = lock(&path)?;
            let (pages, untidy) = read(&path)?;
            if untidy {
                write(&path, &pages)?;
            }
            Ok(pages)
        };
        let pages = tidy().unwrap_or_else(|error: io::Error| {
            eprintln!("ferrium: cannot read the history: {error}");
            Vec::new()
        });
        Self { path, pages }
    }

    pub fn contains(&self, url: &str) -> bool {
        self.pages.iter().any(|page| page.url == *without_password(url))
    }

    pub fn visit(&mut self, url: &str, title: &str) -> io::Result<()> {
        let url = without_password(url);
        let index = self.pages.iter().rposition(|page| page.url == *url);
        let visits = index.map_or(0, |index| self.pages.remove(index).visits).saturating_add(1);
        let mut page = VisitedPage { url: url.into(), title: title.to_owned(), time: now(), visits };
        let saved = self.save_visit(&mut page);
        self.pages.push(page);
        saved
    }

    /// Counts on from the file, as another running Ferrium may have visited the page, too.
    fn save_visit(&self, page: &mut VisitedPage) -> io::Result<()> {
        let _lock = lock(&self.path)?;
        let (saved, _) = read(&self.path)?;
        let before = saved.iter().find(|saved| saved.url == page.url).map_or(0, |saved| saved.visits);
        page.visits = before.saturating_add(1);
        append(&self.path, page)
    }

    /// Corrects the title of a page that was visited just now.
    pub fn set_title(&mut self, url: &str, title: &str) -> io::Result<()> {
        let url = without_password(url);
        let recent = now().saturating_sub(TITLE_SECONDS);
        let index = self.pages.iter().rposition(|page| page.url == *url).filter(|index| {
            let page = &self.pages[*index];
            page.time >= recent && page.title != title
        });
        let Some(index) = index else { return Ok(()) };
        let _lock = lock(&self.path)?;
        let page = self.pages.remove(index);
        // Another running Ferrium may have removed the page, which must not come back, or visited it since. The
        // count tells visits in the same second apart.
        let (saved, _) = read(&self.path)?;
        let is_last = |saved: &VisitedPage| {
            (&saved.url, saved.time, saved.visits) == (&page.url, page.time, page.visits)
        };
        if !saved.iter().any(is_last) {
            return Ok(());
        }
        let page = VisitedPage { title: title.to_owned(), ..page };
        let saved = append(&self.path, &page);
        self.pages.push(page);
        saved
    }

    pub fn remove(&mut self, url: &str) -> io::Result<()> {
        let _lock = lock(&self.path)?;
        // Another running Ferrium may have added pages.
        let (mut pages, _) = read(&self.path)?;
        pages.retain(|page| page.url != url);
        write(&self.path, &pages)?;
        self.pages = pages;
        Ok(())
    }

    /// Removes the pages whose last visit was in these last hours.
    pub fn clear_last(&mut self, hours: u32) -> io::Result<()> {
        let since = now().saturating_sub(u64::from(hours) * 60 * 60);
        let _lock = lock(&self.path)?;
        // Another running Ferrium may have added pages.
        let (mut pages, _) = read(&self.path)?;
        pages.retain(|page| page.time < since);
        write(&self.path, &pages)?;
        self.pages = pages;
        Ok(())
    }

    pub fn clear(&mut self) -> io::Result<()> {
        let _lock = lock(&self.path)?;
        write(&self.path, &[])?;
        self.pages.clear();
        Ok(())
    }

    /// The matching pages, starting with the last visit.
    pub fn search(&self, search: &Search) -> impl Iterator<Item = &VisitedPage> {
        self.pages.iter().rev().filter(|page| search.matches(&page.title, &page.url))
    }

    /// The best pages for what the user has typed in the address bar so far. `others` are the bookmarks and
    /// the open tabs, which count more than a few visits.
    pub fn suggest<'a>(
        &'a self,
        input: &str,
        others: impl IntoIterator<Item = &'a Bookmark>,
    ) -> Vec<Bookmark> {
        let input = input.trim().to_lowercase();
        if input.is_empty() {
            return Vec::new();
        }
        let input = short(&input);
        let (search, now) = (Search::new(input), now());
        let starts = |url: &str| short(url).starts_with(input);
        let mut found: HashMap<&str, (&str, bool, f64)> = HashMap::new();
        for VisitedPage { url, title, time, visits } in self.search(&search) {
            let weeks = now.saturating_sub(*time) as f64 / WEEK;
            found.insert(url, (title, starts(url), f64::from(*visits) / (1.0 + weeks)));
        }
        for Bookmark { title, url } in others {
            if search.matches(title, url) {
                found.entry(url).or_insert((title, starts(url), 0.0)).2 += 5.0;
            }
        }
        let mut found: Vec<_> = found.into_iter().collect();
        found.sort_by(|(a_url, (_, a_starts, a)), (b_url, (_, b_starts, b))| {
            b_starts.cmp(a_starts).then(b.total_cmp(a)).then(a_url.cmp(b_url))
        });
        let best = found.into_iter().take(MAX_SUGGESTIONS);
        best.map(|(url, (title, ..))| Bookmark { title: title.into(), url: url.into() }).collect()
    }
}

fn append(path: &Path, page: &VisitedPage) -> io::Result<()> {
    let mut line = serde_json::to_vec(page)?;
    line.push(b'\n');
    let mut file = OpenOptions::new().create(true).truncate(false).write(true).open(path)?;
    let end = file.seek(SeekFrom::End(0))?;
    file.write_all(&line).inspect_err(|_| {
        // The next visit must not continue an incomplete line, as on a full disk.
        let _ = file.set_len(end);
    })
}

/// Which of the open tabs to offer for a suggested address. Several can show it with different titles, so the
/// one that fits what the user has typed goes first.
pub fn find_tab(input: &str, url: &str, open: &[Bookmark]) -> Option<usize> {
    let input = input.trim().to_lowercase();
    let search = Search::new(short(&input));
    let same = |tab: &&Bookmark| tab.url == url;
    let fits = |tab: &Bookmark| same(&tab) && search.matches(&tab.title, &tab.url);
    open.iter().position(fits).or_else(|| open.iter().position(|tab| same(&tab)))
}

/// What people type of an address.
fn short(url: &str) -> &str {
    let url = url.strip_prefix("https://").or_else(|| url.strip_prefix("http://")).unwrap_or(url);
    url.strip_prefix("www.").unwrap_or(url)
}

fn now() -> u64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |time| time.as_secs())
}

/// Returns the pages from the first to the last visit, and whether the file should be written anew.
fn read(path: &Path) -> io::Result<(Vec<VisitedPage>, bool)> {
    // Not as text, because an incomplete line may end within a character.
    let bytes = match fs::read(path) {
        Err(error) if error.kind() == io::ErrorKind::NotFound => Vec::new(),
        bytes => bytes?,
    };
    let mut pages = HashMap::new();
    let mut lines = 0;
    // The last line is incomplete if Ferrium was stopped while writing it. The next visit must not go there.
    let incomplete = !bytes.is_empty() && !bytes.ends_with(b"\n");
    let parsed = bytes.split(|byte| *byte == b'\n');
    for page in parsed.filter_map(|line| serde_json::from_slice::<VisitedPage>(line).ok()) {
        lines += 1;
        pages.insert(page.url.clone(), (lines, page));
    }
    let mut pages: Vec<_> = pages.into_values().collect();
    pages.sort_by_key(|(line, _)| *line);
    let excess = pages.len().saturating_sub(MAX_PAGES);
    let untidy = incomplete || lines > 2 * pages.len() || excess > 0;
    pages.drain(..excess);
    Ok((pages.into_iter().map(|(_, page)| page).collect(), untidy))
}

fn write(path: &Path, pages: &[VisitedPage]) -> io::Result<()> {
    let mut lines = Vec::new();
    for page in pages {
        serde_json::to_writer(&mut lines, page)?;
        lines.push(b'\n');
    }
    replace_file(path, &lines)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn new_titles_do_not_bring_removed_pages_back() {
        let folder = Folder::new("history-removed");
        let mut history = History::open(&folder.0);
        history.visit("https://mail.test/", "Mail").unwrap();
        history.set_title("https://mail.test/", "Mail (1)").unwrap();
        assert_eq!(History::open(&folder.0).pages[0].title, "Mail (1)");
        // Another running Ferrium.
        History::open(&folder.0).clear().unwrap();
        history.set_title("https://mail.test/", "Mail (2)").unwrap();
        assert!(History::open(&folder.0).pages.is_empty());
    }

    #[test]
    fn clears_only_the_last_hours() {
        let folder = Folder::new("history-hours");
        let page = |name: &str, age: u64| VisitedPage {
            url: format!("https://{name}.test/"),
            title: name.into(),
            time: now() - age,
            visits: 1,
        };
        let mut history = History::open(&folder.0);
        write(&history.path, &[page("old", 25 * 3600), page("today", 2 * 3600)]).unwrap();
        // Another running Ferrium.
        History::open(&folder.0).visit("https://new.test/", "new").unwrap();
        history.clear_last(1).unwrap();
        assert_eq!(found(&history, ""), ["today", "old"]);
        history.clear_last(24).unwrap();
        assert_eq!(found(&History::open(&folder.0), ""), ["old"]);
    }

    #[test]
    fn counts_the_visits_of_all_windows() {
        let folder = Folder::new("history-windows");
        let mut one = History::open(&folder.0);
        let mut two = History::open(&folder.0);
        one.visit("https://a.test/", "One").unwrap();
        two.visit("https://a.test/", "Two").unwrap();
        // Belongs to the first visit, even within the same second.
        one.set_title("https://a.test/", "Late").unwrap();
        let saved = &History::open(&folder.0).pages[0];
        assert_eq!((&*saved.title, saved.visits), ("Two", 2));
        one.visit("https://a.test/", "One").unwrap();
        assert_eq!(History::open(&folder.0).pages[0].visits, 3);
    }

    #[test]
    fn finds_the_tab_with_the_title_that_was_typed() {
        let tab = |title: &str, url: &str| Bookmark { title: title.into(), url: url.into() };
        let mail = "https://mail.test/";
        let open = [tab("Rust", "https://rust.test/"), tab("Inbox", mail), tab("Drafts", mail)];
        assert_eq!(find_tab("Drafts", mail, &open), Some(2));
        assert_eq!(find_tab("inbox", mail, &open), Some(1));
        assert_eq!(find_tab("https://mail", mail, &open), Some(1));
        // Only the history knows this title.
        assert_eq!(find_tab("Sent", mail, &open), Some(1));
        assert_eq!(find_tab("Rust", "https://other.test/", &open), None);
    }

    struct Folder(PathBuf);

    impl Folder {
        fn new(name: &str) -> Self {
            let folder = std::env::temp_dir().join(format!("ferrium-{name}-{}", std::process::id()));
            fs::create_dir_all(&folder).unwrap();
            Self(folder)
        }
    }

    impl Drop for Folder {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    fn found(history: &History, query: &str) -> Vec<String> {
        history.search(&Search::new(query)).map(|page| page.title.clone()).collect()
    }

    #[test]
    fn keeps_each_page_once_across_restarts() {
        let folder = Folder::new("history");
        let mut history = History::open(&folder.0);
        history.visit("https://a.test/", "").unwrap();
        history.set_title("https://a.test/", "First").unwrap();
        history.visit("https://me:secret@b.test/", "Second").unwrap();
        history.visit("https://a.test/", "First").unwrap();
        // As if Ferrium stopped while it wrote.
        let file = folder.0.join("history.jsonl");
        OpenOptions::new().append(true).open(&file).unwrap().write_all(b"{\"url\":\"ht").unwrap();

        let mut history = History::open(&folder.0);
        assert_eq!(found(&history, ""), ["First", "Second"]);
        assert_eq!(found(&history, "SECOND b.test"), ["Second"]);
        assert_eq!(history.pages[1].visits, 2);
        assert!(!fs::read_to_string(&file).unwrap().contains("secret"));

        history.remove("https://a.test/").unwrap();
        assert_eq!(found(&History::open(&folder.0), ""), ["Second"]);
        history.clear().unwrap();
        assert!(found(&History::open(&folder.0), "").is_empty());
    }

    #[test]
    fn a_visit_after_an_incomplete_line_is_not_lost() {
        let folder = Folder::new("history-line");
        // Stops within the two bytes of an "ä".
        fs::write(folder.0.join("history.jsonl"), b"{\"url\":\"ht\",\"title\":\"\xc3").unwrap();
        History::open(&folder.0).visit("https://a.test/", "First").unwrap();
        History::open(&folder.0).visit("https://b.test/", "Second").unwrap();
        assert_eq!(found(&History::open(&folder.0), ""), ["Second", "First"]);
    }

    #[test]
    fn suggests_addresses_that_start_like_the_input_first() {
        let folder = Folder::new("suggestions");
        let mut history = History::open(&folder.0);
        for _ in 0..9 {
            history.visit("https://news.test/rust", "News about Rust").unwrap();
        }
        history.visit("https://www.rust.test/", "The language").unwrap();
        history.visit("https://rust.test/book", "The book").unwrap();
        history.visit("https://rust.test/book", "The book").unwrap();
        let bookmark = Bookmark { title: "Rust game".into(), url: "https://game.test/".into() };
        let suggest = |input: &str| -> Vec<String> {
            let found = history.suggest(input, [&bookmark]);
            found.into_iter().map(|page| page.title).collect()
        };
        assert_eq!(suggest("Rust"), ["The book", "The language", "News about Rust", "Rust game"]);
        assert_eq!(suggest("https://www.rust.test/b"), ["The book"]);
        assert!(suggest(" ").is_empty());
    }
}
