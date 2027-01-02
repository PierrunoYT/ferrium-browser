<p align="center"><img src="assets/logo.svg" alt="Alp logo: a white edelweiss, a flower of the Alps, on blue" width="144"></p>

<h1 align="center">Alp Browser</h1>

<p align="center"><strong>The web, with a view.</strong></p>

<p align="center">
  A small, free web browser for Windows, macOS and Linux.<br>
  It blocks ads and trackers, and your history stays on your computer.
</p>

<p align="center">
  <a href="https://github.com/PierrunoYT/alp-browser/actions/workflows/ci.yml"><img src="https://github.com/PierrunoYT/alp-browser/actions/workflows/ci.yml/badge.svg?branch=main" alt="CI"></a>
  <img src="https://img.shields.io/badge/platform-Windows%20%7C%20macOS%20%7C%20Linux-2F6BFF" alt="Platforms: Windows, macOS and Linux">
  <img src="https://img.shields.io/badge/made%20with-Rust-dea584?logo=rust" alt="Made with Rust">
  <a href="LICENSE"><img src="https://img.shields.io/badge/license-GPL--3.0-4c1" alt="License: GPL-3.0"></a>
</p>

<p align="center">
  <a href="https://alpbrowser.com"><strong>alpbrowser.com</strong></a> ·
  <a href="#why-alp">Why Alp</a> ·
  <a href="#features">Features</a> ·
  <a href="#get-alp">Get Alp</a> ·
  <a href="#keyboard-shortcuts">Shortcuts</a> ·
  <a href="#your-data">Your data</a> ·
  <a href="CHANGELOG.md">Changelog</a>
</p>

<p align="center"><img src="assets/screenshots/home.webp" alt="Alp on Windows with a blue sidebar for the space Home: favorites, a folder with recipes, and three tabs. The page shows the Wikipedia article about the Alps." width="900"></p>

## Why Alp

On an alp, a mountain pasture, you are above the noise and see far. Alp wants to give you that on the web:

- **Calm.** Ads and trackers are gone from the start. Tabs you no longer need can move to an archive by themselves.
- **Order.** Spaces and folders keep work and private life apart, even with separate logins.
- **Small.** Alp brings no web engine of its own, but uses the one of your system.
- **Open.** The source code is free, and Alp has no accounts and sends nothing about you to its developer.

The window, tabs and controls are built in Rust, with [wry](https://github.com/tauri-apps/wry) and
[tao](https://github.com/tauri-apps/tao). The pages are displayed by:

| System | Engine | Websites behave as in |
| --- | --- | --- |
| Windows | Microsoft Edge WebView2 (Chromium) | Edge and Chrome |
| macOS | WebKit | Safari |
| Linux | WebKitGTK | GNOME Web |

Alp is one of the open-source desktop apps from [Pierruno](https://pierruno.dev/).

## Features

| Split view, in a space of its own | A space for reading |
| --- | --- |
| <img src="assets/screenshots/work.webp" alt="The space Work with a green sidebar. Two pages share the window: the README of Alp on GitHub and the Rust book."> | <img src="assets/screenshots/read.webp" alt="The space Reading with a sidebar in warm colors. The page shows the first chapter of Heidi."> |
| **The command bar** | **Tabs on top, if you prefer** |
| <img src="assets/screenshots/command-bar.webp" alt="The command bar after typing “al”. It offers a web search, three open tabs, a visited page, and commands such as Mute all tabs and Open all folders."> | <picture><source media="(prefers-color-scheme: dark)" srcset="assets/screenshots/start-dark.webp"><img src="assets/screenshots/start-light.webp" alt="Alp with tabs above the page. The start page shows the logo, a search field and mountains."></picture> |

### Tabs in order

- **Sidebar.** Your tabs and the address bar are on the left, or at the top if you prefer that. Favorites are always at
  hand, and pinned tabs can be in folders.
- **Spaces.** Sort your tabs into spaces with their own name, icon and color. A folder can become a space, and a space
  a folder in another one. Swipe two fingers left over the sidebar for the next space, or right for the previous one.
- **Profiles.** Click a space's name in the main window and choose **Profile → Own** to keep its cookies, logins
  and history separate. To share them, choose that profile in another space. New spaces use **Default**.
  Changing the profile reloads the space's pages.
- **Command bar.** With the sidebar, Ctrl+T finds tabs, bookmarks, visited pages and commands.
- **Split view.** Up to four pages share the window. Drag a tab to a side of the page to put it there, and drag the gap
  between them to give one more room.
- **Several tabs at once.** Ctrl+click or Shift+click tabs to select them. Then drag them, or right-click one to close,
  archive, pin, mute or move all, or to put them into a folder or a split view.
- **Previews.** Shift+click a link to look at its page in front of the one you are on. Rest the mouse on a tab to see
  its whole title and when you used it last, and for Gmail, calendars and pull requests also what is new.
- **Archive.** Alp can put away tabs that you have not looked at for a while. This is off at first.
- **Sleeping tabs.** Tabs that you do not use for some hours give back their memory and wake up when you select them. On
  macOS and Linux, their pages load again then.
- **Colors.** The toolbar can take the color that a website names for it. This is off at first.
- **Undo.** Closed or moved a tab by mistake? Bring it back.
- **Several windows.** By default, each window has its own tabs. Move a tab to a new window and back to the main one.
  Other windows archive their tabs when they close. To see the same open and pinned tabs in every regular window,
  turn on **Show the same tabs in all windows** in Settings and restart Alp. Each window can show a different tab
  or space. Open, pin, move or close a tab in either window. Manage spaces, profiles and folders in the main window.
  Private and small windows stay separate.
- **Small windows.** Links of other programs can open in a small window, and a shortcut can open one from any program.
  Both are off at first.

### Pages your way

- **Ad blocking.** Alp uses the filter lists and scripts of [uBlock Origin](https://github.com/gorhill/uBlock), and also
  blocks trackers and known malicious sites. The shield in the address bar allows ads on a site.
- **Hide anything.** Click a part of a page to hide it, now and on later visits.
- **Boosts.** Change the colors, the font or the look of a website for yourself, and share it as a text.
- **One box for everything.** Type an address or a search. `@bing ferrets` uses another search engine once, and
  `@wikipedia ferrets` searches on Wikipedia right away. You can add your own searches.
- **Calculator.** Type a sum such as `12*3.5` or `20% of 50` there, and Enter copies the result. Add `=` if it could also
  be something else, such as `24/7=`.
- **Clean links.** Addresses that you copy or share leave out what only tracks, such as `utm_source`.
- **Links to a quote.** Select some text, and "Copy link to the selected text" makes a link that goes right there.
- **Zoom.** Alp keeps the size that you choose for a site.
- **Camera sign.** On macOS and Linux, a tab shows when its page uses your camera or microphone. Click the sign to pause
  them. On Windows, there is no such sign, as WebView2 does not tell which page uses them.
- **Captures.** Save an area of a page, what you see of it, or the whole page.

### More than pages

- **Private windows** forget their pages, cookies and logins when you close them.
- **Notes** hold texts, pictures and links that you can move as you like, and you can draw on them.
- **Calendar.** The sidebar shows your next event, with a button to join its call.
- **Player.** Control what plays in other tabs. On Windows and macOS, a video goes on in a small window.
- **Live folders** show the pull requests of somebody on GitHub.
- **Your own language model.** Ask about a page, or anything else in the command bar, or let it sort and name your tabs. If
  you turn that on, it also gives short names to tabs that you pin and better names to downloads, and tells what is behind
  a link while you hold Shift and rest the mouse on it. All of this is off until you choose a service, or a model on your
  computer.
- **Extensions, on Windows.** Add them from the Chrome Web Store or Edge Add-ons. Those that need the tabs or buttons of
  Chrome may not work.

### Easy to move in

- **Welcome.** At its first start, Alp asks where you want your tabs and what you search with, and takes over your things
  from other browsers. You can skip it, and find it again at the end of the settings.
- **Import** bookmarks and history from Chrome, Edge, Brave, Vivaldi, Opera, Opera GX, Chromium, Comet, Dia, Helium,
  Thorium, Yandex, Firefox, Zen, LibreWolf, Waterfox, Floorp and Arc, and the spaces and pinned tabs of Arc.
- **Several computers** share bookmarks, spaces, pinned tabs and more through a folder, such as one in OneDrive, iCloud
  Drive or Syncthing. Alp encrypts what it puts there with your password.
- **Share** a space, a folder or a split view as a link. Its page lists the tabs in any browser, and Alp can add them. The
  tabs are in the part of the link that browsers send to nobody, so whoever has the link can see them, but no server.
- **Updates.** Alp tells you about a new version, and installs it when you click "Update". It then closes for a moment. If
  you have built Alp yourself, the button opens the page with the downloads.

## Get Alp

| System | Download | You need |
| --- | --- | --- |
| Windows | [Alp-Setup.exe](https://github.com/PierrunoYT/alp-browser/releases/latest/download/Alp-Setup.exe) | Windows 10 (version 1809 or later) or Windows 11, x64, with the [WebView2 Runtime](https://developer.microsoft.com/microsoft-edge/webview2/) 120 or later. Windows 11 includes it. Before version 150, some ads get through; Windows updates it by itself |
| macOS | [Alp.dmg](https://github.com/PierrunoYT/alp-browser/releases/latest/download/Alp.dmg) | macOS 12 or later, on Apple silicon or Intel. Separate profiles need macOS 14. Websites cannot get your location |
| Debian, Ubuntu and systems based on them | [alp.deb](https://github.com/PierrunoYT/alp-browser/releases/latest/download/alp.deb) | x64, X11 or Wayland |
| Other Linux systems | [Build it yourself](#build-and-run) | WebKitGTK 4.1, `curl` and `xdg-utils`, on X11 or Wayland |

Windows warns about Alp, because it is not signed by a company it knows. Choose **More info → Run anyway**. For macOS,
Alp is signed and checked by Apple.

On Linux, websites run in a sandbox that keeps them away from your files. It needs user namespaces, and Alp does not
start without them. Ubuntu 24.04 and later only allow them for programs with an AppArmor profile, which the package
installs. If you build Alp yourself there, put [that profile](installer/linux/apparmor) with the path of your `alp` in
`/etc/apparmor.d` and load it with `sudo apparmor_parser --replace <file>`.

## Keyboard shortcuts

You can change most of these in the settings.

| Windows and Linux | macOS | Action |
| --- | --- | --- |
| Ctrl+T | ⌘T | New tab, or the command bar if the sidebar is on |
| Shift+click | ⇧+click | Look at the page of a link |
| Ctrl+N | ⌘N | New window, or the main one if that is closed |
| Ctrl+Shift+N | ⇧⌘N | New private window |
| Ctrl+Alt+N | ⌥⌘N | New small window from any program, once you turn it on in the settings. On Linux, only with X11 |
| Ctrl+W, Ctrl+F4 | ⌘W | Close tab |
| Ctrl+Shift+T | ⇧⌘T | Reopen closed tab |
| Ctrl+Shift+K | ⇧⌘K | Duplicate the tab |
| Ctrl+Tab | ⌃Tab | Next tab, or the one used last with the sidebar |
| Ctrl+Shift+Tab | ⌃⇧Tab | Previous tab, or the other way with the sidebar |
| Ctrl+Page Down, Ctrl+Page Up | | Next tab, previous tab |
| Ctrl+Shift+Page Up, Ctrl+Shift+Page Down | ⌃⇧Page Up, ⌃⇧Page Down | Move the tab to the left, to the right |
| Ctrl+1 to Ctrl+8 | ⌘1 to ⌘8 | Go to that tab |
| Ctrl+9 | ⌘9 | Go to the last tab |
| Ctrl+click, or Ctrl+Space on a tab with the keyboard | ⌘+click, or ⌘↩ | Add a tab to the selected ones, or take it out |
| Shift+click, or Shift+Space on a tab | ⇧+click, or ⇧↩ | Select all tabs up to this one |
| Esc | Esc | End the selection, or stop dragging a tab |
| Ctrl+M | ⌃M | Mute the tab, or stop muting it |
| Ctrl+L, Alt+D, F6 | ⌘L | Go to the address bar |
| Alt+Left, Alt+Right | ⌘[, ⌘] | Back, forward |
| Ctrl+R, F5 | ⌘R | Reload |
| Ctrl+Shift+R, Ctrl+F5 | ⇧⌘R | Reload without the cache |
| Ctrl+F | ⌘F | Find text in the page |
| F3, Shift+F3 | ⌘G, ⇧⌘G | Next match, previous match |
| Ctrl+D | ⌘D | Add or remove a bookmark |
| Ctrl+Shift+O | ⌥⌘B | Show bookmarks |
| Ctrl+Shift+B | ⇧⌘B | Show or hide the bookmarks bar |
| Ctrl+Shift+L | ⇧⌘L | Show or hide the sidebar |
| Alt+1 to Alt+8 | ⌃1 to ⌃8 | Go to a space of the sidebar |
| Ctrl+Alt+Left, Ctrl+Alt+Right | ⌥⌘←, ⌥⌘→ | Previous space, next space |
| Ctrl+Shift+C | ⇧⌘C | Copy the address |
| Ctrl+Shift+D | ⇧⌘D | Show another tab next to this one |
| Ctrl+H | ⌘Y | Show history |
| Ctrl+J | ⌥⌘L | Show downloads |
| Ctrl+, | ⌘, | Show settings |
| Ctrl+Plus, Ctrl+Minus, Ctrl+0 | ⌘+, ⌘−, ⌘0 | Zoom in, out, reset |
| Ctrl+P | ⌘P | Print |
| F11 | ⌃⌘F | Fullscreen |
| F12, Ctrl+Shift+I | ⌥⌘I | Developer tools |

## Your data

Cookies, bookmarks, history, open tabs and everything else that Alp keeps are on your computer. Uninstalling Alp does not
delete them. To erase them, close Alp and delete these folders:

| System | Location |
| --- | --- |
| Windows | `%LOCALAPPDATA%\Alp` |
| macOS | `Application Support/dev.pierruno.alp`, `WebKit/dev.pierruno.alp`, `Caches/dev.pierruno.alp` and `HTTPStorages/dev.pierruno.alp.binarycookies` in `~/Library` |
| Linux | `$XDG_DATA_HOME/alp`, or `~/.local/share/alp` if `XDG_DATA_HOME` is not set |

Alp does not encrypt these folders. They also contain the password with which you share with your other computers, the
key for your language model and the address of your calendar, all as plain text. Whoever can read the folders or a
backup of them has these, too.

Profiles stay on this device. Switching away from a space's own profile keeps it for later. Deleting the space
removes that profile only when no other space uses it. Visits from before Alp kept separate histories stay in
**Default**. Clearing history removes visits from the current profile, but clears archived tabs across all spaces.
Bookmarks and the list of open tabs are shared. A favorite keeps the profile of the space it belongs to.

What websites save in a private window does not go into these folders. On Linux, it is in memory, in a folder in
`/dev/shm` that Alp deletes when the window closes, or at the next start if the window could not close properly. If
memory runs low, Linux may move parts of it to the swap space on the disk. Without such a folder, private windows do not
open.

Websites and your network still see your visits, also those of private windows.

### Whom Alp contacts

Besides the websites that you open:

| Who | When | Turn it off |
| --- | --- | --- |
| Your search engine, at first DuckDuckGo | You search | |
| duckduckgo.com | You choose "Open the first result", also with another search engine | |
| The server that a website names for its icon, often its own | You open the website | |
| Microsoft SmartScreen, on Windows | It checks sites and downloads for known threats | |
| Microsoft, on Windows | WebView2 sends diagnostic data, and reports when it crashes. The installer of Alp downloads WebView2 if it is missing | The optional part, in the settings of Windows |
| ublockorigin.github.io, malware-filter.gitlab.io, pgl.yoyo.org and the lists you add | Once a day, for new filter lists | Turn off ad blocking |
| github.com | Once a day, for the number of the latest version | "Updates" in the settings |
| api.github.com and github.com | You click for an update, which Alp then downloads | |
| The store of your extensions, at Google or Microsoft | Once a day, for new versions | Remove the extensions |
| api.github.com | Every ten minutes, for each live folder. Also when you rest on a pull request in one, for its checks and reviews | Remove the folder, or turn off previews of tabs |
| Your calendar | Every ten minutes with the sidebar, and otherwise when you rest on the tab of a calendar | Remove the calendar |
| mail.google.com, with the login of the page | You rest on a pinned tab with Gmail, for its unread messages | Turn off previews of tabs |
| Your language model | You ask about a page, or let it sort or name tabs. It gets the title, site and text of the page, or titles and sites of the tabs | Remove the model |
| Your language model, if you turn on short names for pinned tabs | You pin a tab with a long title. It gets the title and the site | "Give tabs a short name when you pin them" in the settings |
| The website of a link and your language model, if you turn on summaries of links | You hold Shift and rest the mouse on a link. Alp loads that page without your logins, and the model gets its text. Not in private windows | "Summarize a link while you hold Shift" in the settings |
| Your language model, if you turn on better names for downloads | A download has ended. It gets the name of the file, and the title and site of the page that it comes from, but nothing of the content | "Give downloads better names" in the settings |
| Google Translate | You translate a page. It gets the address | |

## Build and run

You need [Rust](https://rustup.rs/) 1.92 or later, and:

- **Windows:** Visual Studio Build Tools with **Desktop development with C++**
- **macOS:** the Xcode Command Line Tools (`xcode-select --install`)
- **Debian and Ubuntu:**
  `sudo apt install build-essential pkg-config libwebkit2gtk-4.1-dev libgtk-3-dev libdbus-1-dev`

```sh
cargo run --release
```

Addresses after `--` open at the start. `--window` opens another window, `--small` a small one, and `--private` a
private one:

```sh
cargo run --release -- example.com https://www.rust-lang.org
```

### Packages

Each package is built on its own system and written to `target/installer`.

| System | Command | Result |
| --- | --- | --- |
| Windows, with [Inno Setup](https://jrsoftware.org/isinfo.php) 6.3 or later | `powershell -ExecutionPolicy Bypass -File installer\build.ps1` | `Alp-Setup.exe` |
| macOS | `installer/macos/build.sh` | `Alp.dmg` |
| Debian and Ubuntu | `installer/linux/build.sh` | `alp.deb`, for the release it was built on and later ones |

The installer for Windows is not signed, so Windows warns about downloaded copies. Choose **More info → Run anyway**.
`installer/macos/sign.sh` signs the app for macOS and lets Apple check it, which needs a certificate of Apple. Without
that, macOS warns about downloaded copies of `Alp.dmg`. Allow them in **System Settings → Privacy & Security → Open
Anyway**.

## Development

Run the checks before pushing:

```sh
cargo clippy --all-targets -- -D warnings
cargo test
```

`tests/app.py` uses the running app with real clicks and key presses. [AGENTS.md](AGENTS.md) explains what is in each
file, and has the rules for changing the code, for people and coding agents alike.

## License

Copyright (C) 2026 PierrunoYT

Alp is free software, licensed under the [GNU General Public License v3.0 or later](LICENSE), with an
[additional permission](LICENSE-EXCEPTION.md) to combine it with Microsoft Edge WebView2, which is not free software. It
comes with no warranty; see [LICENSE](LICENSE) for details.

The licenses of the open-source software included in Alp are in [THIRD-PARTY-LICENSES.txt](THIRD-PARTY-LICENSES.txt).

The screenshots show works of others: the article [Alps](https://en.wikipedia.org/wiki/Alps) by the authors of Wikipedia
([CC BY-SA 4.0](https://creativecommons.org/licenses/by-sa/4.0/)) with a satellite picture by NASA,
[The Rust Programming Language](https://doc.rust-lang.org/book/) by Steve Klabnik, Carol Nichols, Chris Krycho and others
([MIT or Apache 2.0](https://github.com/rust-lang/book/blob/main/COPYRIGHT)), and Heidi by Johanna Spyri, translated by
Marion Edwards, from [Project Gutenberg](https://www.gutenberg.org/ebooks/1448).
