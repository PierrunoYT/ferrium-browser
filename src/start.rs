// Copyright (C) 2026 PierrunoYT
// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission under GPLv3 section 7: see LICENSE-EXCEPTION.md.

//! The start page. Its address contains the whole page. Unlike HTML loaded without an address, it can be
//! reloaded and returned to.

use crate::bookmarks::Bookmark;

/// Stands for the start page wherever Ferrium keeps an address. No website can have it.
pub const START: &str = "ferrium:start";
/// The rest is only in the list of bookmarks, because WebView2 limits the length of addresses.
const MAX_BOOKMARKS: usize = 200;

pub struct StartPage {
    /// Every address since Ferrium started, because tabs can go back to an old one. The last is current.
    addresses: Vec<String>,
}

impl StartPage {
    pub fn new(bookmarks: &[Bookmark]) -> Self {
        Self { addresses: vec![address(bookmarks)] }
    }

    pub fn update(&mut self, bookmarks: &[Bookmark]) {
        self.addresses.push(address(bookmarks));
    }

    pub fn address(&self) -> &str {
        self.addresses.last().expect("the first address is never removed")
    }

    /// Replaces the address of the start page by `START`.
    pub fn recognize(&self, url: String) -> String {
        // WebView2 has no address for `data:` pages. Chromium lets no website open one.
        let is_start = if cfg!(windows) { url.is_empty() } else { self.addresses.contains(&url) };
        if is_start { START.to_owned() } else { url }
    }
}

/// Everything special is escaped, so that the engines report the address unchanged.
fn address(bookmarks: &[Bookmark]) -> String {
    let html = include_str!("start.html")
        .replace("{logo}", include_str!("../assets/logo.svg"))
        // Last, as titles come from websites and may contain anything.
        .replace("{bookmarks}", &list(bookmarks));
    let html: String = url::form_urlencoded::byte_serialize(html.as_bytes()).collect();
    // Only forms write a space as a plus.
    format!("data:text/html;charset=utf-8,{}", html.replace('+', "%20"))
}

fn list(bookmarks: &[Bookmark]) -> String {
    let escape = |text: &str| text.replace('&', "&amp;").replace('<', "&lt;").replace('"', "&quot;");
    let items: String = bookmarks
        .iter()
        // The engines do not let this page open files.
        .filter(|bookmark| bookmark.url.starts_with("http"))
        .take(MAX_BOOKMARKS)
        .map(|Bookmark { title, url }| {
            let (title, url) = (escape(title), escape(url));
            format!("<li><a href=\"{url}\" title=\"{title}&#10;{url}\">{title}</a></li>")
        })
        .collect();
    if items.is_empty() { items } else { format!("<ul aria-label=\"Bookmarks\">{items}</ul>") }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn address_stays_unchanged() {
        let bookmark = Bookmark { title: "Käse + {logo}".into(), url: "https://a.test/?b&c".into() };
        let page = StartPage::new(&[bookmark]);
        assert_eq!(url::Url::parse(page.address()).unwrap().as_str(), page.address());
        assert!(page.address().contains("%3Csvg") && !page.address().contains("%7Bbookmarks%7D"));
    }

    #[test]
    fn titles_cannot_add_markup() {
        let bookmark = Bookmark {
            title: "\"><script>alert(1)</script>".into(),
            url: "https://a.test/\"onclick=\"x".into(),
        };
        let list = list(&[bookmark]);
        assert!(!list.contains("<script") && !list.contains("\"onclick"), "{list}");
    }
}
