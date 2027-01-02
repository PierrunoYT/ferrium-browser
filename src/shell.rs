// Copyright (C) 2026 PierrunoYT
// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission under GPLv3 section 7: see LICENSE-EXCEPTION.md.

//! What the toolbar and the command bar get to show.

use std::{borrow::Cow, collections::HashMap};

use serde::Serialize;

#[cfg(not(windows))]
use crate::recording;
use crate::{
    app::OfferIcons,
    bookmarks::Bookmark,
    command::{Command, Panel},
    live, media,
    session::{Folder, FolderId, Space, SpaceId},
    settings::SearchEngine,
    tab::TabId,
    tint::Tint,
};

/// The parts of the toolbar are in files of their own.
pub static SHELL_PAGE: std::sync::LazyLock<String> = std::sync::LazyLock::new(|| {
    include_str!("shell.html")
        .replace("{style.css}", include_str!("shell/style.css"))
        .replace("{settings.html}", include_str!("shell/settings.html"))
        .replace("{tabs.js}", include_str!("shell/tabs.js"))
        .replace("{cards.js}", include_str!("shell/cards.js"))
        .replace("{spaces.js}", include_str!("shell/spaces.js"))
        .replace("{settings.js}", include_str!("shell/settings.js"))
        .replace("{lists.js}", include_str!("shell/lists.js"))
        .replace("{address.js}", include_str!("shell/address.js"))
        .replace("{buttons.js}", include_str!("shell/buttons.js"))
        .replace("{notes}", include_str!("notes.html"))
        .replace("{extensions}", if cfg!(windows) { include_str!("extensions.html") } else { "" })
        .replace("{ai}", include_str!("ai.html"))
        .replace("{calendar}", include_str!("calendar.html"))
        .replace("{calendar.js}", include_str!("calendar.js"))
        .replace("{welcome}", include_str!("welcome.html"))
        .replace("{view}", include_str!("view.svg"))
        .replace("{logo}", include_str!("../assets/logo.svg"))
});

#[derive(Serialize)]
pub struct ShellShortcut {
    pub id: &'static str,
    pub title: &'static str,
    /// Empty if there is none.
    pub keys: String,
    /// Whether the user has chosen this.
    pub own: bool,
}

#[derive(Serialize)]
pub struct Suggestions<'a> {
    /// What the user had typed, which may have changed by now.
    pub input: String,
    /// If the text is a sum, its result, and the address that searches for the text instead.
    pub result: Option<(String, String)>,
    pub pages: Vec<SuggestedPage>,
    /// The search that Tab chooses.
    pub search: Option<&'a str>,
}

#[derive(Serialize)]
pub struct SuggestedPage {
    #[serde(flatten)]
    pub page: Bookmark,
    /// Another tab that shows this page.
    pub tab: Option<TabId>,
    /// The number of the icon of its site.
    pub icon: Option<u32>,
}

/// A line in the command bar.
#[derive(Serialize)]
pub struct Offer {
    pub title: String,
    pub detail: String,
    /// What it is, unless that is clear.
    pub kind: Option<&'static str>,
    #[serde(skip)]
    pub command: Command,
}

#[derive(Serialize)]
pub struct Offers<'a> {
    /// What the user had typed, which may have changed by now.
    pub input: &'a str,
    pub offers: &'a [Offer],
    /// The icon of each offer.
    pub icons: OfferIcons,
    /// The search that Tab chooses.
    pub search: Option<&'a str>,
}

/// The shortcut that opens a small window from any program.
#[derive(Serialize)]
pub struct ShellAnywhere {
    /// Whether Alp can have one on this system.
    pub possible: bool,
    pub on: bool,
    pub keys: String,
    /// Whether another program has these keys.
    pub taken: bool,
}

/// What the panel for the settings shows.
#[derive(Serialize)]
pub struct ShellSettings<'a> {
    pub version: &'static str,
    pub check_version: bool,
    pub restore_tabs: bool,
    pub bookmarks_bar: bool,
    pub sidebar: bool,
    pub color_toolbar: bool,
    pub archive_after: Option<u32>,
    pub sleep_after: Option<u32>,
    /// Whether the pages of sleeping tabs load again.
    pub sleep_reloads: bool,
    pub small_windows: bool,
    pub small_windows_after: Option<u32>,
    pub anywhere: ShellAnywhere,
    pub tab_previews: bool,
    pub peek_from_pinned: bool,
    pub copy_without_trackers: bool,
    pub recent_tabs: bool,
    /// `None` if the web engine cannot do this.
    pub float_videos: Option<bool>,
    pub developer_mode: bool,
    /// The searches that the user has added, by name.
    pub searches: Vec<(&'a str, &'a str)>,
    pub shortcuts: Vec<ShellShortcut>,
    /// Sites whose links open in a space, with the name of that.
    pub routes: Vec<(&'a str, &'a str)>,
    pub search: SearchEngine,
    /// All search engines with their names.
    pub engines: [(SearchEngine, &'static str); SearchEngine::ALL.len()],
}

/// The part of the panel for the ad blocker that is not a list of sites.
#[derive(Serialize)]
pub struct BlockerSettings {
    pub rules: String,
    /// The addresses of the lists that the user added, and whether each has been downloaded.
    pub lists: Vec<(String, bool)>,
}

#[derive(Serialize)]
pub struct PanelItem<'a> {
    pub title: &'a str,
    pub url: &'a str,
    /// The last visit, in seconds since 1970.
    pub time: Option<u64>,
    pub note: Option<&'static str>,
    /// The name of a download before the language model gave it another one.
    pub first_name: Option<&'a str>,
    /// Whether the user has yet to decide about this download.
    pub waiting: bool,
}

#[derive(Serialize)]
pub struct ShellState<'a> {
    pub tabs: Vec<ShellTab<'a>>,
    pub active: TabId,
    pub spaces: &'a [Space],
    pub space: SpaceId,
    /// The other spaces with a tab that uses the camera or microphone.
    #[cfg(not(windows))]
    pub recording_spaces: Vec<SpaceId>,
    /// Those of the space on screen.
    pub folders: Vec<&'a Folder>,
    /// What those contain that fill themselves.
    pub live: HashMap<FolderId, &'a live::Found>,
    /// Whether tabs show a card when the mouse rests on them.
    pub previews: bool,
    pub loading: bool,
    /// Whether the user only has a look at the page.
    pub peek: bool,
    /// Whether this is a small window for a link of another program.
    pub small: bool,
    /// Whether this is a further window, whose tabs go to the archive when it closes.
    pub another: bool,
    /// Whether this window shows the tabs of the main one, which alone can change spaces and folders.
    pub linked: bool,
    /// Whether windows share their tabs from the next start on.
    pub share_windows: bool,
    /// Whether spaces can have their own logins.
    pub has_own_logins: bool,
    pub url: Cow<'a, str>,
    /// Whether the page came over plain HTTP.
    pub insecure: bool,
    pub can_go_back: bool,
    pub can_go_forward: bool,
    /// `None` if the page cannot be a bookmark.
    pub bookmarked: Option<bool>,
    /// Whether ads are blocked on this page. `None` if that is off everywhere, or if it is no web page.
    pub blocking: Option<bool>,
    pub blocking_enabled: bool,
    /// The controls for other tabs that play something.
    pub players: Vec<media::Player<'a>>,
    /// Whether to show the button for the developer tools.
    pub developer: bool,
    /// How many requests of this page were blocked, if the engine tells.
    pub blocked: Option<u32>,
    pub panel: Option<Panel>,
    /// The width of the sidebar, if the tabs are there.
    pub sidebar: Option<f64>,
    /// The colors of the toolbar if it looks like the website.
    pub tint: Option<Tint>,
    pub private: bool,
    /// The number of a newer version of Alp, and whether Alp is installing it.
    pub new_version: Option<&'a str>,
    pub updating: bool,
    /// In percent. `None` if the page has its normal size.
    pub zoom: Option<u32>,
}

/// What the user can change about a tab.
#[derive(Serialize)]
pub struct EditedTab<'a> {
    pub id: TabId,
    pub name: &'a str,
    pub icon: &'a str,
    pub title: &'a str,
}

#[derive(Serialize)]
pub struct ShellTab<'a> {
    pub id: TabId,
    pub title: &'a str,
    pub icon: &'a str,
    /// The number of the icon of the website, unless the user has chosen another one.
    pub site_icon: Option<u32>,
    pub loading: bool,
    /// Whether the page has stopped to save memory.
    pub sleeping: bool,
    pub playing: bool,
    pub muted: bool,
    /// Whether the page uses the camera or microphone.
    #[cfg(not(windows))]
    pub recording: Option<recording::Sign>,
    pub pinned: bool,
    /// The letter or icon that a small tab shows in place of its title.
    pub letter: Option<Cow<'a, str>>,
    pub folder: Option<FolderId>,
    /// Whether a pinned tab shows another page than the one that the user has pinned.
    pub away: bool,
    /// Whether the tab is on screen next to the active one.
    pub beside: bool,
    /// Whether the user has selected it together with others.
    pub selected: bool,
    /// How many messages a favorite tells in its title.
    pub unread: Option<&'a str>,
    /// Whether this is a calendar, whose card shows the coming events.
    pub calendar: bool,
}

/// The number of new messages in the title of a page, such as `(3) Chat` or `Inbox (3) - Mail`.
pub fn unread(title: &str) -> Option<&str> {
    let (before, rest) = title.split_once('(')?;
    let (number, after) = rest.split_once(')')?;
    let is_number = (1..=5).contains(&number.len()) && number.bytes().all(|byte| byte.is_ascii_digit());
    // The year of a movie is at the same place.
    let is_year = number.len() == 4 && (number.starts_with("19") || number.starts_with("20"));
    let is_message_count = before.trim().is_empty() || after.starts_with(" - ") && !is_year;
    (is_number && is_message_count && number != "0").then_some(number)
}

#[cfg(test)]
mod tests {
    use super::unread;

    #[test]
    fn finds_the_number_of_new_messages() {
        let numbers = ["(3) Chat", "Inbox (12) - me@mail.test - Mail", "(2024) Chat"].map(unread);
        assert_eq!(numbers, [Some("3"), Some("12"), Some("2024")]);
        for title in ["", "(", "Dune (2024) - Movies", "Song (live) - Music", "f(3) = 9", "(0) Chat", "Call me :)"] {
            assert_eq!(unread(title), None, "{title}");
        }
    }
}
