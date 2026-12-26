// Copyright (C) 2026 PierrunoYT
// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission under GPLv3 section 7: see LICENSE-EXCEPTION.md.

//! The bookmarks, kept in the browser profile.

use std::{
    collections::HashSet,
    fs, io,
    path::{Path, PathBuf},
};

use serde::{Deserialize, Serialize};
use url::Url;

use crate::{
    address::without_password,
    profile::{lock, replace_file},
};

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Bookmark {
    pub title: String,
    pub url: String,
}

pub struct Bookmarks {
    path: PathBuf,
    /// In the order in which they were added.
    list: Vec<Bookmark>,
}

impl Bookmarks {
    pub fn open(folder: &Path) -> Self {
        let path = folder.join("bookmarks.json");
        let list = read(&path).unwrap_or_else(|error| {
            eprintln!("ferrium: cannot read the bookmarks: {error}");
            Vec::new()
        });
        Self { path, list }
    }

    pub fn list(&self) -> &[Bookmark] {
        &self.list
    }

    pub fn contains(&self, url: &str) -> bool {
        self.list.iter().any(|bookmark| bookmark.url == url)
    }

    pub fn add(&mut self, bookmark: Bookmark) -> io::Result<()> {
        self.change(|list| {
            if list.iter().all(|other| other.url != bookmark.url) {
                list.push(bookmark);
            }
        })
    }

    /// Takes over what another running Ferrium has changed. Returns whether it has.
    pub fn reload(&mut self) -> io::Result<bool> {
        let list = read(&self.path)?;
        let changed = list != self.list;
        self.list = list;
        Ok(changed)
    }

    /// Adds bookmarks from a file of another browser. Returns how many Ferrium can open, and how many of these
    /// were new.
    pub fn import(&mut self, bookmarks: Vec<Bookmark>) -> io::Result<(usize, usize)> {
        let (mut usable, mut added) = (0, 0);
        self.change(|list| {
            let before = list.len();
            let mut known: HashSet<String> = list.iter().map(|bookmark| bookmark.url.clone()).collect();
            for Bookmark { title, url } in bookmarks {
                // Other browsers also keep scripts and pages of their own as bookmarks. Windows would log in to
                // the server of a file.
                let is_usable = |url: &Url| match url.scheme() {
                    "http" | "https" => true,
                    "file" => url.host().is_none(),
                    _ => false,
                };
                let url = Url::parse(&url).ok().filter(is_usable);
                let Some(url) = url.map(|url| without_password(url.as_str()).into_owned()) else { continue };
                usable += 1;
                if known.insert(url.clone()) {
                    let title = one_line(&title);
                    list.push(Bookmark { title: if title.is_empty() { url.clone() } else { title }, url });
                }
            }
            added = list.len() - before;
        })?;
        Ok((usable, added))
    }

    /// The file with bookmarks that all browsers can import.
    pub fn to_html(&self) -> String {
        let mut html = "<!DOCTYPE NETSCAPE-Bookmark-file-1>\n\
                        <META HTTP-EQUIV=\"Content-Type\" CONTENT=\"text/html; charset=UTF-8\">\n\
                        <TITLE>Bookmarks</TITLE>\n<H1>Bookmarks</H1>\n<DL><p>\n"
            .to_owned();
        for Bookmark { title, url } in &self.list {
            html += &format!("    <DT><A HREF=\"{}\">{}</A>\n", escape(url), escape(title));
        }
        html + "</DL><p>\n"
    }

    /// Gives a bookmark another title, or its address if there is none.
    pub fn rename(&mut self, url: &str, title: &str) -> io::Result<()> {
        let title = one_line(title);
        self.change(|list| {
            if let Some(bookmark) = list.iter_mut().find(|bookmark| bookmark.url == url) {
                bookmark.title = if title.is_empty() { url.to_owned() } else { title };
            }
        })
    }

    pub fn remove(&mut self, url: &str) -> io::Result<()> {
        self.change(|list| list.retain(|bookmark| bookmark.url != url))
    }

    /// Starts from the file, which another running Ferrium may have changed. Fails if it is damaged, rather
    /// than replacing bookmarks that could still be saved by hand.
    fn change(&mut self, change: impl FnOnce(&mut Vec<Bookmark>)) -> io::Result<()> {
        let _lock = lock(&self.path)?;
        let mut list = read(&self.path)?;
        change(&mut list);
        replace_file(&self.path, &serde_json::to_vec_pretty(&list)?)?;
        self.list = list;
        Ok(())
    }
}

fn one_line(title: &str) -> String {
    title.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// Makes text safe to use in HTML.
pub fn escape(text: &str) -> String {
    text.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;").replace('"', "&quot;")
}

fn read(path: &Path) -> io::Result<Vec<Bookmark>> {
    match fs::read(path) {
        Ok(json) => Ok(serde_json::from_slice(&json)?),
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(Vec::new()),
        Err(error) => Err(error),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn bookmark(name: &str) -> Bookmark {
        Bookmark { title: name.into(), url: format!("https://{name}.test/") }
    }

    #[test]
    fn imports_each_page_once_and_exports_safe_html() {
        let folder = std::env::temp_dir().join(format!("ferrium-import-{}", std::process::id()));
        let mut bookmarks = Bookmarks::open(&folder);
        bookmarks.add(bookmark("a")).unwrap();
        let new = |title: &str, url: &str| Bookmark { title: title.into(), url: url.into() };
        let file = vec![
            new("Again", "https://a.test"),
            new(" B <b>\n &  c ", "https://b.test/?x=\"1\"&y=2"),
            new("", "http://c.test/"),
            new("C", "http://c.test/"),
            new("Login", "https://user:secret@a.test/"),
            new("Script", "javascript:alert(1)"),
            new("Settings", "chrome://settings"),
            new("Server", "file://server/share/page.html"),
            new("Broken", "no address"),
        ];
        assert_eq!(bookmarks.import(file).unwrap(), (5, 2));
        assert_eq!(bookmarks.import(vec![new("Settings", "chrome://settings")]).unwrap(), (0, 0));
        let titles: Vec<&str> = bookmarks.list().iter().map(|bookmark| &*bookmark.title).collect();
        assert_eq!(titles, ["a", "B <b> & c", "http://c.test/"]);
        let html = bookmarks.to_html();
        assert!(html.contains("<A HREF=\"https://b.test/?x=%221%22&amp;y=2\">B &lt;b&gt; &amp; c</A>"), "{html}");
        fs::remove_dir_all(folder).unwrap();
    }

    #[test]
    fn keeps_changes_of_another_window_and_never_replaces_a_damaged_file() {
        let folder = std::env::temp_dir().join(format!("ferrium-bookmarks-{}", std::process::id()));
        let mut one = Bookmarks::open(&folder);
        let mut two = Bookmarks::open(&folder);
        one.add(bookmark("a")).unwrap();
        two.add(bookmark("b")).unwrap();
        one.add(bookmark("b")).unwrap();
        assert_eq!(one.list(), [bookmark("a"), bookmark("b")]);
        one.remove("https://a.test/").unwrap();
        assert_eq!(Bookmarks::open(&folder).list(), [bookmark("b")]);
        assert!(two.reload().unwrap());
        assert_eq!(two.list(), [bookmark("b")]);
        assert!(!two.reload().unwrap());

        two.rename("https://b.test/", " My\n page ").unwrap();
        // The other window has removed this one.
        two.rename("https://a.test/", "Gone").unwrap();
        let renamed = Bookmark { title: "My page".into(), ..bookmark("b") };
        assert_eq!(Bookmarks::open(&folder).list(), [renamed]);
        two.rename("https://b.test/", " ").unwrap();
        assert_eq!(two.list()[0].title, "https://b.test/");

        let file = folder.join("bookmarks.json");
        fs::write(&file, "[{").unwrap();
        assert!(one.add(bookmark("c")).is_err());
        assert!(one.reload().is_err());
        assert_eq!(fs::read_to_string(&file).unwrap(), "[{");
        fs::remove_dir_all(folder).unwrap();
    }
}
