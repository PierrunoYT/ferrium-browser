<p align="center"><img src="assets/logo.svg" alt="Ferrium logo: a ferret in a rust-orange hexagon" width="160"></p>

<h1 align="center">Ferrium Browser</h1>

<p align="center"><strong>A small, simple web browser for Windows, macOS and Linux.</strong></p>

<p align="center">
  <a href="https://github.com/PierrunoYT/ferrium-browser/releases/latest"><img src="https://img.shields.io/github/v/release/PierrunoYT/ferrium-browser" alt="Latest release"></a>
  <a href="https://github.com/PierrunoYT/ferrium-browser/actions/workflows/ci.yml"><img src="https://github.com/PierrunoYT/ferrium-browser/actions/workflows/ci.yml/badge.svg?branch=main" alt="CI"></a>
  <img src="https://img.shields.io/badge/platform-Windows%20%7C%20macOS%20%7C%20Linux-0078D4" alt="Platforms: Windows, macOS and Linux">
  <img src="https://img.shields.io/badge/made%20with-Rust-dea584?logo=rust" alt="Made with Rust">
  <a href="LICENSE"><img src="https://img.shields.io/badge/license-GPL--3.0-4c1" alt="License: GPL-3.0"></a>
</p>

<p align="center">
  <a href="#install">Download</a> ·
  <a href="#features">Features</a> ·
  <a href="#keyboard-shortcuts">Shortcuts</a> ·
  <a href="CHANGELOG.md">Changelog</a>
</p>

Ferrium Browser, or Ferrium for short, is a free, open-source web browser built in Rust for Windows,
macOS and Linux. Its window, tabs and controls use [wry](https://github.com/tauri-apps/wry) and
[tao](https://github.com/tauri-apps/tao). It has no web engine of its own: pages are displayed by
Microsoft Edge WebView2, which is based on Chromium, on Windows, and by WebKit on macOS and Linux.

| System | Engine | Websites behave as in |
| --- | --- | --- |
| Windows | Microsoft Edge WebView2 (Chromium) | Edge and Chrome |
| macOS | WebKit | Safari |
| Linux | WebKitGTK | GNOME Web |

Ferrium is one of the open-source desktop apps from [Pierruno](https://pierruno.dev/).

## Features

- **Tabs.** Open, close, move and switch tabs with the mouse or the keyboard, or duplicate one. Ferrium
  reopens your tabs when it starts, unless you turn that off in the settings, and brings back a tab you
  closed. The address bar finds open tabs and switches to them.
  A speaker marks the tabs that play sound, and mutes them when you click it. Right-click a tab for more, such as
  closing all others, or pinning it: it then stays small and in front, and comes back at every start. If several
  windows are open, only the first one keeps its tabs, so only that one can pin them.
- **One box for addresses and searches.** Type an address to open it, or anything else to search the web
  with DuckDuckGo, or with Bing, Brave Search, Ecosia, Google, Qwant or Startpage if you choose one in the
  settings. `@bing ferrets` searches with Bing just once, and the other names work the same way.
  Local servers such as `localhost:3000` and files such as `C:\page.html` or
  `/home/me/page.html` work too.
- **Bookmarks.** The star in the address bar keeps a page. Your bookmarks are in a list to search and rename them,
  and those of websites are on the start page too. The settings can also show them in a bar below the address bar.
- **Moving in.** Import the bookmarks of your last browser, or export yours, and make Ferrium the default browser
  in the settings. Links in other programs then open as tabs.
- **Downloads.** A list shows the downloads of the window and opens their folder. On Windows, it asks before it
  keeps programs.
- **History.** Ferrium keeps the pages you visit, on your computer only, and suggests them while you type an
  address. You can search the history, remove single pages, or clear the last hour, the last day or everything.
  Clearing everything also forgets the sizes of sites.
- **Cookies.** The settings have a button that deletes the cookies and everything else that websites keep.
- **Private windows.** When you close one, Ferrium forgets its pages, cookies and logins. Bookmarks, downloads
  and changed settings stay. Websites and your network still see your visits.
- **Ad blocking.** Ferrium blocks ads, trackers and known malicious sites with the filter lists and scripts of
  [uBlock Origin](https://github.com/gorhill/uBlock). The shield in the address bar allows them on a site, and
  the target next to it hides whatever you click. You can add your own rules and more lists.
- **A start page of its own.** New tabs open a simple page with a search box, without loading a website.
- **Sign-in popups that work.** Popups open as tabs and stay connected to the page that opened them.
  Popups you did not click for are blocked.
- **Zoom.** Make a site larger or smaller, and Ferrium keeps its size, except in private windows. The address bar
  shows it.
- **Fullscreen.** For videos and for the whole browser.
- **Security.** Pages loaded over plain HTTP are marked "Not secure". Websites have to ask before they
  use the camera, microphone or location. On Windows, Microsoft Defender SmartScreen stays on.
- **Light or dark.** The toolbar follows the system setting.
- **Small.** The download is under 6 MB, because Ferrium uses the web engine of the system.

Websites cannot get your location on macOS yet.

## Requirements

- **Windows:** Windows 10 (version 1809 or later) or Windows 11, x64, with the
  [WebView2 Runtime](https://developer.microsoft.com/microsoft-edge/webview2/). Windows 11 includes it,
  and the installer adds it if it is missing.
- **macOS:** macOS 12 or later, on Apple silicon or Intel. Tested on macOS 27.
- **Linux:** WebKitGTK 4.1 and `curl`, on X11 or Wayland. Tested on Debian 13.

## Install

| System | Download |
| --- | --- |
| Windows | [Ferrium-Setup.exe](https://github.com/PierrunoYT/ferrium-browser/releases/latest/download/Ferrium-Setup.exe) |
| macOS | [Ferrium.dmg](https://github.com/PierrunoYT/ferrium-browser/releases/latest/download/Ferrium.dmg) |
| Debian and Ubuntu, x64 | [ferrium.deb](https://github.com/PierrunoYT/ferrium-browser/releases/latest/download/ferrium.deb) |

**Windows.** The installer, `Ferrium-Setup.exe`, installs Ferrium for your user without administrator rights. It adds
a Start menu entry, an optional desktop shortcut and an uninstaller in **Settings → Apps**. It is not
code-signed, so SmartScreen may warn about an unknown publisher; choose **More info → Run anyway**.

**macOS.** Open `Ferrium.dmg` and drag Ferrium to Applications. It is not notarized by Apple, so macOS
blocks a downloaded copy at first; allow it in **System Settings → Privacy & Security → Open Anyway**.

**Linux.** On Debian, Ubuntu and systems based on them, run `sudo apt install ./ferrium.deb`. The download
is for x64 (amd64). On other processors, [build the package](#packages) yourself.

Websites run in a sandbox that keeps them away from your files. It needs user namespaces, and Ferrium does
not start without them. Ubuntu 24.04 and later only allow them for programs with an AppArmor profile, which
the package installs. If you build Ferrium yourself there, put
[that profile](installer/linux/apparmor) with the path of your `ferrium` in `/etc/apparmor.d` and load it
with `sudo apparmor_parser --replace <file>`.

## Build and run

You need [Rust](https://rustup.rs/) 1.92 or later, and:

- **Windows:** Visual Studio Build Tools with **Desktop development with C++**
- **macOS:** the Xcode Command Line Tools (`xcode-select --install`)
- **Debian and Ubuntu:**
  `sudo apt install build-essential pkg-config libwebkit2gtk-4.1-dev libgtk-3-dev libdbus-1-dev`

```sh
cargo run --release
```

To open pages at startup, pass their addresses:

```sh
cargo run --release -- example.com https://www.rust-lang.org
```

With `--private`, they open in a private window.

### Packages

Each package is built on its own system and written to `target/installer`.

**Windows.** Install [Inno Setup](https://jrsoftware.org/isinfo.php) 6.3 or later
(`winget install JRSoftware.InnoSetup`), then run:

```powershell
powershell -ExecutionPolicy Bypass -File installer\build.ps1
```

**macOS.** `installer/macos/build.sh` builds `Ferrium.dmg` for Apple silicon and Intel.

**Linux.** `installer/linux/build.sh` builds `ferrium.deb`. It runs on the release it was built on and
later ones.

## Keyboard shortcuts

| Windows and Linux | macOS | Action |
| --- | --- | --- |
| Ctrl+T | ⌘T | New tab |
| Ctrl+Shift+N | ⇧⌘N | New private window |
| Ctrl+W, Ctrl+F4 | ⌘W | Close tab |
| Ctrl+Shift+T | ⇧⌘T | Reopen closed tab |
| Ctrl+Shift+K | ⇧⌘K | Duplicate the tab |
| Ctrl+Tab, Ctrl+Page Down | ⌃Tab | Next tab |
| Ctrl+Shift+Tab, Ctrl+Page Up | ⌃⇧Tab | Previous tab |
| Ctrl+Shift+Page Up, Ctrl+Shift+Page Down | ⌃⇧Page Up, ⌃⇧Page Down | Move the tab to the left, to the right |
| Ctrl+1 to Ctrl+8 | ⌘1 to ⌘8 | Go to that tab |
| Ctrl+9 | ⌘9 | Go to the last tab |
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
| Ctrl+H | ⌘Y | Show history |
| Ctrl+J | ⌥⌘L | Show downloads |
| Ctrl+, | ⌘, | Show settings |
| Ctrl+Plus, Ctrl+Minus, Ctrl+0 | ⌘+, ⌘−, ⌘0 | Zoom in, out, reset |
| Ctrl+P | ⌘P | Print |
| F11 | ⌃⌘F | Fullscreen |

## Your data

Cookies, cache, bookmarks, history, your open tabs and other browsing data are stored in these places.
Uninstalling Ferrium keeps them. To erase them, close Ferrium and delete them.

| System | Location |
| --- | --- |
| Windows | `%LOCALAPPDATA%\Ferrium` |
| macOS | `Application Support/dev.pierruno.ferrium`, `WebKit/dev.pierruno.ferrium`, `Caches/dev.pierruno.ferrium` and `HTTPStorages/dev.pierruno.ferrium.binarycookies` in `~/Library` |
| Linux | `$XDG_DATA_HOME/ferrium`, or `~/.local/share/ferrium` if `XDG_DATA_HOME` is not set |

What websites save in a private window does not go there. On Linux, it is in memory, in a folder in `/dev/shm`
that Ferrium deletes when the window closes, or at the next start if the window could not close properly. If
memory runs low, Linux may move parts of it to the swap space on the disk. Without such a folder in memory,
private windows do not open.

Searches use DuckDuckGo, unless you choose another search engine. The start page contacts nobody until you search. On Windows, SmartScreen, a Microsoft service, checks
sites and downloads for known threats. While ad blocking is on, Ferrium checks for new filter lists every day,
at ublockorigin.github.io, malware-filter.gitlab.io and pgl.yoyo.org, and for the lists you added at their
addresses. The menu button next to the address bar leads to the switch that turns it off. Once a day, Ferrium asks
github.com for the number of its latest version, and tries again every hour if there is no answer. It sends nothing
about you, and the settings have a switch for this, too.

## Development

Run the checks before pushing:

```sh
cargo clippy --all-targets -- -D warnings
cargo test
```

| Path | Contents |
| --- | --- |
| `src/main.rs` | Window, tabs and commands |
| `src/platform/` | What differs between Windows, macOS and Linux |
| `src/address.rs` | Deciding between an address and a search |
| `src/session.rs` | Keeping the open tabs for the next start |
| `src/bookmarks.rs` | Bookmarks |
| `src/history.rs` | Visited pages, and suggestions for the address bar |
| `src/placement.rs` | Keeping the size and place of the window |
| `src/settings.rs` | Settings, such as the search engine |
| `src/version.rs` | Looking for a new version |
| `src/zoom.rs` | Keeping the size of each site |
| `src/downloads.rs` | The list of downloads |
| `src/handover.rs` | Handing addresses to a Ferrium that runs already |
| `src/blocker.rs` | Ad blocking: settings and filter lists |
| `src/directives.rs` | Conditions in filter lists |
| `src/engine.rs`, `src/page.js`, `src/policy.js`, `src/watcher.js` | What the ad blocker runs inside pages |
| `src/picker.js` | Choosing an element of a page to hide |
| `src/blocked.html` | Notice in place of a blocked page |
| `assets/ublock/` | The scripts of uBlock Origin, and the program that converts them |
| `tests/app.py` | Uses the running app, with clicks and key presses |
| `src/profile.rs` | What the files in the browser profile share |
| `src/reopen.rs` | What to open again after WebView2 crashed |
| `src/start.rs` | Building the start page |
| `src/shell.html` | Tab strip, toolbar, suggestions and lists |
| `src/start.html` | Start page |
| `build.rs` | Turning `assets/logo.svg` into the app icon |
| `installer/` | Windows installer, macOS disk image and Debian package |

[AGENTS.md](AGENTS.md) has the rules for changing the code, for people and coding agents alike.

## License

Copyright (C) 2026 PierrunoYT

Ferrium is free software, licensed under the [GNU General Public License v3.0 or later](LICENSE), with
an [additional permission](LICENSE-EXCEPTION.md) to combine it with Microsoft Edge WebView2, which is
not free software. It comes with no warranty; see [LICENSE](LICENSE) for details.

The licenses of the open-source software included in Ferrium are in
[THIRD-PARTY-LICENSES.txt](THIRD-PARTY-LICENSES.txt).
