# Changelog

Notable changes to Ferrium are listed here. The format follows
[Keep a Changelog](https://keepachangelog.com/en/1.1.0/), and versions follow
[Semantic Versioning](https://semver.org/).

## [Unreleased]

## [1.1.0] - 2026-12-26

### Added

- A bar with your bookmarks below the address bar. Turn it on in the settings, or with Ctrl+Shift+B, or ⇧⌘B on macOS.
- "Clear history" asks whether to clear the last hour, the last day or everything.
- Ctrl+Shift+R, or ⇧⌘R on macOS, reloads a page without the cache, so that it shows the latest version of everything.

## [1.0.1] - 2026-12-26

### Fixed

- On Windows, Ctrl+clicking a link opens its page again if the ad blocker cleans the address. The tab stayed empty.
- On Windows, a site no longer sees the parts of an address that only serve tracking when a link opens a new tab.
  It learns which page the visit comes from, as in other browsers.
- On Windows, the list of downloads shows your downloads, also those of tabs that have closed since. The one of
  WebView2, which Ferrium showed before, can stay empty.
- On Windows, no empty tab stays when a link opens a new tab for a file.
- On Windows, the ad blocker also uses rules that replace the first page of a new tab.
- A note tells when a download starts.
- On Windows, the list of downloads asks before it keeps a program or another type of file that can harm the
  computer. Before, such a download could wait forever.
- The Windows installer only runs the setup of WebView2 that it downloads if Microsoft has signed it.
- Bookmarks that you change in one window also change in the others, as soon as you go there.
- Ferrium remembers where its window was if you maximize it right after moving it.
- On Windows, a window that is partly off the left or top edge of the screen opens there again.
- Leaving fullscreen with F11 right after a site went fullscreen also hides the note about it.
- The address bar, bookmarks and history leave out the user name and password of `view-source:` addresses, too.
- Clicking "Rename" again saves the new title of a bookmark.

## [1.0.0] - 2026-12-26

The first stable version.

### Added

- Ferrium opens its window where it was, with the same size.
- Right-clicking a tab opens a menu. It can also close all other tabs, or those to the right.
- Tabs can be pinned in this menu. They get small, stay in front of the others and come back at every start.
- Ferrium keeps the size that you choose for a site by zooming, for all its pages. The address bar shows it, and
  clicking it goes back to the normal size. Clearing the history forgets the sizes.
- Bookmarks can be renamed in their list.

### Fixed

- On Linux, a page that crashes shows an error, and reloading brings it back. Before, it stayed empty.
- On Linux, a page that cannot be opened shows the name of its site and the reason, and so does its tab.
- On macOS and Linux, the toolbar comes back after it crashed.
- On macOS, ⌘= zooms in without Shift, as in other browsers.
- On Windows, pages no longer stop until the next key press after you press Alt, or go back and forward quickly with
  Alt and the arrow keys.
- On Windows, a page keeps its size when you follow a link.
- On Windows, the ad blocker also checks the first page of a tab that a link or popup opens. Before, blocked pages
  opened there, and the parts of an address that only serve tracking stayed. The site of a link that opens a new
  tab still sees these parts once.
- On Windows, the notice in place of a blocked page no longer asks the blocked site for its icon.
- Addresses with a user name, such as `http://localhost:x@example.com`, can no longer hide the "Not secure" label or
  the site they belong to. The address bar leaves the user name out.
- When a page goes fullscreen on Windows and Linux, Ferrium tells which site it is for a moment, so that it cannot
  pose as another one.
- An empty page that a website opens shows `about:blank` in the address bar, so that it does not look like a new tab.
- On Linux, other users of the computer cannot read your history, bookmarks and open tabs.
- A page that changes its title all the time no longer slows Ferrium down.
- Importing bookmarks leaves out files on servers, to which Windows could send your login.
- With wide fonts, as on many Linux systems, the button that closes the bookmarks and settings no longer moves to a
  line of its own.

## [0.5.1] - 2026-12-25

### Fixed

- Changed settings, rules and filter lists reach the other open windows when you go back to them. A filter list
  that you removed in one window no longer comes back from another, and open start pages use the new search engine.
- Private windows, and windows that do not look for new versions, no longer read the settings all the time.
- On Windows, tabs that come back after WebView2 crashed no longer open in another Ferrium that you start in the
  meantime, or twice.
- Exported bookmarks include those that you added in another window.
- Importing a file without usable bookmarks no longer says that you already have them.
- In a private window, the button that deletes cookies and site data says that it only does so for this window.
- On macOS, the list of downloads no longer mixes up which of several files from the same address has failed.
- Suggestions in the address bar count the visits of all windows, and a page keeps the title of its last visit.
- On Windows and Linux, a link from another program is no longer lost if Ferrium is busy and its request cannot be
  deleted.
- On macOS and Linux, the ad blocker keeps its rules if new filter lists have more exceptions than WebKit accepts.

## [0.5.0] - 2026-12-25

### Added

- The address bar can use another search engine for a single search: type its name first, such as
  `@bing ferrets`.
- Ctrl+Shift+K (⇧⌘K on macOS) opens the page of the tab once more in a new tab next to it.
- The settings have a switch for whether Ferrium reopens your tabs when it starts.
- A button in the settings deletes the cookies and everything else that websites keep on your computer. Your
  bookmarks, history and downloads stay.

## [0.4.0] - 2026-12-25

### Added

- Ferrium tells you when there is a new version. The button next to the menu leads to its page. Once a day, it
  asks GitHub for the number of the latest version; you can turn that off in the settings.
- Bookmarks can be imported from other browsers, and exported for them, in the settings. Folders are not kept.
- A list of the downloads of the window, which shows each file in its folder. Ctrl+J (⌥⌘L on macOS) opens it. On
  Windows, it is the list of WebView2.
- Ferrium can be the default browser. The settings have a button for that.

### Changed

- On Windows and Linux, an address that another program or a command opens becomes a new tab in the Ferrium that
  runs already, rather than a new window.

## [0.3.1] - 2026-12-25

### Changed

- A new logo and app icon.

### Fixed

- On macOS and Linux, exceptions in the filter lists no longer hide harmless parts of other websites. Rules
  that are only for some kinds of requests, such as sent forms, no longer block others.
- On Linux, new filter lists work as soon as they are there, rather than when you next use Ferrium.
- A page that you open with the shield after it was blocked appears in the history.
- When another window downloads new filter lists, all windows use them.
- The ad blocker notices more changes on pages that hide or show ads later.
- Pages that you remove from the history in one window no longer come back from another.
- If the settings or the open tabs cannot be read, Ferrium no longer replaces them. It keeps a copy of damaged
  ones.
- After a full disk, the history no longer loses the next page, too.
- When something cannot be saved, your new rules stay in the field, and lists show what is really there.
- What you type before the toolbar is ready stays in the address bar.
- On macOS and Linux, opening the bookmarks, history or settings closes the search in the page.
- On Windows, a private window opens right after another one crashed.
- On Windows, Ferrium tries again when WebView2 refuses to open a tab or window for a moment, which happened
  when several started at once.
- On Windows, no tabs get lost when WebView2 stops working while several windows are open. Some may come back in
  another window.
- On macOS and Linux, several open windows no longer mix up their filter rules.
- Allowing ads on a site such as `www.co.uk` no longer allows them on all sites that end with `.co.uk`.
- On macOS, the search in the page no longer shows the result for what you typed before.

## [0.3.0] - 2026-12-25

### Added

- Tabs can be moved: drag them, or press Ctrl+Shift+Page Up and Ctrl+Shift+Page Down (⌃⇧Page Up and
  ⌃⇧Page Down on macOS).
- A choice of search engines for the address bar and the start page: DuckDuckGo, Bing, Brave Search, Ecosia,
  Google, Qwant and Startpage. It is in the new "Settings" next to the bookmarks and history, which Ctrl+,
  (⌘, on macOS) opens, too.
- The address bar suggests open tabs. Choosing one switches to it, rather than opening the page again.
- Tabs that play sound show a speaker. Clicking it mutes the tab, as does Ctrl+M (⌃M on macOS) for the tab you
  are on.
- Private windows. Ctrl+Shift+N (⇧⌘N on macOS) or a button in the settings opens one. When you close it,
  Ferrium forgets its pages, cookies and logins. Bookmarks, downloads and changed settings stay.

### Fixed

- Bookmarks, history and the settings of the ad blocker keep the keyboard and are never empty by mistake when
  they are opened while Ferrium is still starting.
- The message that there are no bookmarks or visited pages is at the top of the window, not at the bottom.
- Tabs keep their width when the title of the page is short.
- When you start to type just as the toolbar appears, the first letter no longer gets lost.
- On macOS and Linux, the ad blocker hides the empty places of ads on the first page of a new tab, too, and no
  longer hides them on a site where you allow ads because the page before was on another site. Right after
  Ferrium starts, a page can still load before the filter lists are ready.

## [0.2.0] - 2026-12-24

### Added

- A start page with a search box, shown at startup and in new tabs. It is part of Ferrium, so it opens
  without a connection. Before, new tabs loaded the DuckDuckGo website.
- Ferrium reopens your tabs when it starts. Each page loads when you go to its tab.
- Bookmarks. The star in the address bar or Ctrl+D (⌘D on macOS) adds a page. The start page shows your
  bookmarks, and Ctrl+Shift+O (⌥⌘B on macOS) opens a list of them to search and remove them.
- History. Ctrl+H (⌘Y on macOS) shows the pages you visited, to search, remove or clear them. It stays on
  your computer.
- The address bar suggests visited pages and bookmarks while you type. The arrow keys choose one.
- Finding text in a page on macOS (⌘F) and Linux (Ctrl+F). Windows had it already.
- Ad blocking with the filter lists and scripts of uBlock Origin. It also blocks trackers and known malicious
  sites, and gets around many sites that object to ad blockers. The shield in the address bar allows ads on a
  site, and "Ad blocking" next to the bookmarks and history turns it off everywhere. Ferrium checks for new
  lists every day; the README says where they come from.
- The target in the address bar hides an element of a page that you click, now and on later visits. "Ad
  blocking" lists the rules this makes, and takes your own rules and more filter lists.
- On Windows and macOS, the shield shows how many requests of the page were blocked.
- Ferrium stops popups that the filter lists name, even if you clicked. It shows a notice in place of a page
  that they name, and removes the parts of an address that only serve tracking.
- Ctrl+Shift+T (⇧⌘T on macOS) reopens the tab you closed last, and then the ones before it.

### Changed

- A new logo and app icon: a ferret in the rust-orange hexagon.

### Fixed

- On Linux, websites run in a sandbox that keeps them away from your files. Before, a website that took over
  the browser through a security hole could read everything you can. Ferrium does not start where the system
  forbids the sandbox; the README explains how to allow it.
- On macOS, a page can no longer stay on screen under the address of another site. Before, the address bar
  changed as soon as a page started to load, so a page could open a site that never answers and pose as it.
- On Linux, the question whether a website may use the camera, microphone or location names the page on
  screen. Before, a page could open another site that never answers and ask in its name.
- On macOS, the message about a finished download no longer names the wrong file when two downloads from
  the same address run at once.
- On Linux, the address you typed leaves the address bar when the previous page stays and does something
  else. Before, that page could remain under the typed address until the site answered.
- Addresses with port 80, such as `nas:80`, open instead of being searched or changed to HTTPS.
- On older versions of macOS, Ferrium no longer crashes on addresses with a stray `%` or brackets.
- On Windows, the address you typed stays in the address bar while the page loads. Before, the address of
  the previous page came back until the new site answered.
- On Windows and Linux, leaving a fullscreen video no longer ends the fullscreen of the browser (F11).
- Screen readers can switch tabs. With the keyboard, the arrow keys move between the tabs and Enter opens
  one.
- Right-clicking the toolbar no longer opens the menu for web pages. The address bar keeps its menu.
- Ferrium no longer crashes at startup when it is given a file name with invalid characters.
- On Windows, Ferrium recovers when WebView2 crashes. It restores the toolbar, or starts again and reopens
  your tabs, however many they are. Before, the window stayed empty.
- On Windows, uninstalling asks you to close Ferrium first. Before, it could leave the program behind.
- The Windows installer refuses the folder with your browsing data, and updates a WebView2 Runtime that is
  too old for Ferrium.

## [0.1.0] - 2026-12-23

First version, for Windows, macOS and Linux.

### Added

- Tabs, with back, forward, reload and stop.
- An address bar that opens addresses and local files, and searches DuckDuckGo for everything else.
- A "Not secure" label on pages loaded over plain HTTP.
- Sign-in and other popups open as tabs and stay connected to the page that opened them. Popups you
  did not click for are blocked.
- Fullscreen for videos and for the whole browser.
- Keyboard shortcuts for tabs, navigation, the address bar, zoom, printing and fullscreen. On macOS they
  are also in the menu bar.
- Websites have to ask before they use the camera, microphone or location. On macOS, they cannot get the
  location yet.
- On macOS and Linux, downloads are saved to the Downloads folder and shown in the toolbar.
- Cookies and site data are kept between restarts.
- Light and dark appearance, following the system.
- Addresses passed on the command line open in tabs at startup.
- For Windows, an installer in English and German that needs no administrator rights and adds the WebView2 Runtime
  if it is missing.
- For macOS, a disk image with an app for Apple silicon and Intel.
- For Debian, Ubuntu and systems based on them, a `.deb` package.
- A logo and app icon.

[1.1.0]: https://github.com/PierrunoYT/ferrium-browser/releases/tag/v1.1.0
[1.0.1]: https://github.com/PierrunoYT/ferrium-browser/releases/tag/v1.0.1
[1.0.0]: https://github.com/PierrunoYT/ferrium-browser/releases/tag/v1.0.0
[0.5.1]: https://github.com/PierrunoYT/ferrium-browser/releases/tag/v0.5.1
[0.5.0]: https://github.com/PierrunoYT/ferrium-browser/releases/tag/v0.5.0
[0.4.0]: https://github.com/PierrunoYT/ferrium-browser/releases/tag/v0.4.0
[0.3.1]: https://github.com/PierrunoYT/ferrium-browser/releases/tag/v0.3.1
[0.3.0]: https://github.com/PierrunoYT/ferrium-browser/releases/tag/v0.3.0
[0.2.0]: https://github.com/PierrunoYT/ferrium-browser/releases/tag/v0.2.0
[0.1.0]: https://github.com/PierrunoYT/ferrium-browser/releases/tag/v0.1.0
