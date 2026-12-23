<p align="center"><img src="assets/logo.svg" alt="Ferrium logo: a rust-orange iron nut with a globe cut out of it" width="160"></p>

<h1 align="center">Ferrium</h1>

<p align="center"><strong>A small, simple web browser for Windows.</strong></p>

<p align="center">
  <img src="https://img.shields.io/badge/platform-Windows-0078D4" alt="Platform: Windows">
  <img src="https://img.shields.io/badge/made%20with-Rust-dea584?logo=rust" alt="Made with Rust">
  <a href="LICENSE"><img src="https://img.shields.io/badge/license-GPL--3.0-4c1" alt="License: GPL-3.0"></a>
</p>

<p align="center">
  <a href="#build-and-run">Get started</a> ·
  <a href="#features">Features</a> ·
  <a href="#keyboard-shortcuts">Shortcuts</a> ·
  <a href="CHANGELOG.md">Changelog</a>
</p>

Ferrium is a free, open-source web browser for Windows. Its window, tabs and controls are written in
Rust with [wry](https://github.com/tauri-apps/wry) and [tao](https://github.com/tauri-apps/tao). Pages
are displayed by Microsoft Edge WebView2, which is based on Chromium, so websites behave as they do in
other Chromium browsers.

Ferrium is one of the open-source desktop apps from [Pierruno](https://pierruno.dev/).

## Features

- **Tabs.** Open, close and switch tabs with the mouse or the keyboard.
- **One box for addresses and searches.** Type an address to open it, or anything else to search
  DuckDuckGo. Local servers such as `localhost:3000` and files such as `C:\page.html` work too.
- **Sign-in popups that work.** Popups open as tabs and stay connected to the page that opened them.
  Popups you did not click for are blocked.
- **Fullscreen.** For videos, and with F11 for the whole browser.
- **Security.** Microsoft Defender SmartScreen stays on, and pages loaded over plain HTTP are marked
  "Not secure".
- **Light or dark.** The toolbar follows the Windows setting.
- **Small.** The installer is under 3 MB, because Ferrium uses the WebView2 Runtime already included in
  Windows 11.

Bookmarks, a history page, restoring tabs after a restart and ad blocking are not included yet.

## Requirements

- Windows 10 (version 1809 or later) or Windows 11, x64
- The [WebView2 Runtime](https://developer.microsoft.com/microsoft-edge/webview2/), which is included
  in Windows 11. The installer adds it if it is missing.

## Install

No release has been published yet. Until then, [build the installer](#installer) or
[run Ferrium from source](#build-and-run).

The installer, `Ferrium-Setup.exe`, installs Ferrium for your user without administrator rights. It adds
a Start menu entry, an optional desktop shortcut and an uninstaller in **Settings → Apps**. It is not
code-signed, so SmartScreen may warn about an unknown publisher; choose **More info → Run anyway**.

## Build and run

You need [Rust](https://rustup.rs/) 1.92 or later and Visual Studio Build Tools with **Desktop
development with C++**.

```powershell
cargo build --release
.\target\release\ferrium.exe
```

To open pages at startup, pass their addresses:

```powershell
.\target\release\ferrium.exe example.com https://www.rust-lang.org
```

### Installer

Install [Inno Setup 6](https://jrsoftware.org/isinfo.php) (`winget install JRSoftware.InnoSetup`), then
run:

```powershell
powershell -ExecutionPolicy Bypass -File installer\build.ps1
```

It writes `target\installer\Ferrium-Setup.exe`.

## Keyboard shortcuts

| Shortcut | Action |
| --- | --- |
| Ctrl+T | New tab |
| Ctrl+W, Ctrl+F4 | Close tab |
| Ctrl+Tab, Ctrl+Page Down | Next tab |
| Ctrl+Shift+Tab, Ctrl+Page Up | Previous tab |
| Ctrl+1 to Ctrl+8 | Go to that tab |
| Ctrl+9 | Go to the last tab |
| Ctrl+L, Alt+D, F6 | Go to the address bar |
| Alt+Left, Alt+Right | Back, forward |
| Ctrl+R, F5 | Reload |
| F11 | Fullscreen |

## Your data

Cookies, cache and other browsing data are stored in `%LOCALAPPDATA%\Ferrium`. Uninstalling Ferrium
keeps them. To erase them, close Ferrium and delete that folder.

Searches and the new tab page use DuckDuckGo. SmartScreen is a Microsoft service that checks sites and
downloads for known threats.

## Development

Run the checks before pushing:

```powershell
cargo clippy --all-targets -- -D warnings
cargo test
```

| Path | Contents |
| --- | --- |
| `src/main.rs` | Window, tabs and commands |
| `src/platform/` | What differs between Windows, macOS and Linux |
| `src/address.rs` | Deciding between an address and a search |
| `src/shell.html` | Tab strip and toolbar |
| `build.rs` | Turning `assets/logo.svg` into the app icon |
| `installer/` | Windows installer |

[AGENTS.md](AGENTS.md) has the rules for changing the code, for people and coding agents alike.

## License

Copyright (C) 2026 PierrunoYT

Ferrium is free software, licensed under the [GNU General Public License v3.0 or later](LICENSE), with
an [additional permission](LICENSE-EXCEPTION.md) to combine it with Microsoft Edge WebView2, which is
not free software. It comes with no warranty; see [LICENSE](LICENSE) for details.

The licenses of the open-source software included in Ferrium are in
[THIRD-PARTY-LICENSES.txt](THIRD-PARTY-LICENSES.txt).
