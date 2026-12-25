// Copyright (C) 2026 PierrunoYT
// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission under GPLv3 section 7: see LICENSE-EXCEPTION.md.

//! The start page.

use std::sync::LazyLock;

use crate::{bookmarks::Bookmark, settings::SearchEngine};

/// Stands for the start page wherever Ferrium keeps an address. No website can have it.
pub const START: &str = "ferrium:start";

/// The address contains the whole page, except for what `script` adds. Unlike HTML loaded without an address, it
/// can be reloaded and returned to. Everything special is escaped, so that the engines report the address
/// unchanged.
pub static ADDRESS: LazyLock<String> = LazyLock::new(|| {
    let html = include_str!("start.html").replace("{logo}", include_str!("../assets/logo.svg"));
    let html: String = url::form_urlencoded::byte_serialize(html.as_bytes()).collect();
    // Only forms write a space as a plus.
    format!("data:text/html;charset=utf-8,{}", html.replace('+', "%20"))
});

/// Replaces the address of the start page by `START`.
pub fn recognize(url: String) -> String {
    // WebView2 has no address for `data:` pages. Chromium lets no website open one.
    let is_start = if cfg!(windows) { url.is_empty() } else { url == *ADDRESS };
    if is_start { START.to_owned() } else { url }
}

/// Shows the bookmarks on the start page, makes it use the search engine and tells whether the window is
/// private. They are not in the page itself, whose address would then change with them. Does nothing on any
/// other page, should the tab have moved on.
pub fn script(bookmarks: &[Bookmark], engine: SearchEngine, private: bool) -> String {
    let json = |text: &str| serde_json::to_string(text).expect("text is serializable");
    let (address, items) = (json(&ADDRESS), json(&items(bookmarks)));
    let (action, parameter) = engine.address();
    let (action, parameter) = (json(action), json(parameter));
    format!(
        "if (location.href === {address}) {{
          document.getElementById('bookmarks').innerHTML = {items};
          document.getElementById('query').name = {parameter};
          document.getElementById('private').hidden = {};
          const search = document.getElementById('search');
          search.action = {action};
          const {{ waiting }} = search.dataset;
          search.dataset.ready = '';
          delete search.dataset.waiting;
          if (waiting !== undefined) search.requestSubmit();
        }}",
        !private
    )
}

fn items(bookmarks: &[Bookmark]) -> String {
    let escape = |text: &str| text.replace('&', "&amp;").replace('<', "&lt;").replace('"', "&quot;");
    bookmarks
        .iter()
        // The engines do not let this page open files.
        .filter(|bookmark| bookmark.url.starts_with("http"))
        .map(|Bookmark { title, url }| {
            let (title, url) = (escape(title), escape(url));
            format!("<li><a href=\"{url}\" title=\"{title}&#10;{url}\">{title}</a></li>")
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn address_stays_unchanged() {
        assert_eq!(url::Url::parse(&ADDRESS).unwrap().as_str(), *ADDRESS);
        assert!(ADDRESS.contains("%3Csvg") && !ADDRESS.contains("%7Blogo%7D"));
    }

    #[test]
    fn titles_cannot_add_markup() {
        let bookmark = Bookmark {
            title: "\"><script>alert(1)</script>".into(),
            url: "https://a.test/\"onclick=\"x".into(),
        };
        let items = items(&[bookmark]);
        assert!(!items.contains("<script") && !items.contains("\"onclick"), "{items}");
    }
}
