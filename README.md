<img src="assets/logo.svg" alt="" width="96">

# Ferrium Browser

A small web browser for Windows, built in Rust.

Ferrium's window, tabs and controls are written in Rust. Pages are displayed by Microsoft Edge
WebView2, which is based on Chromium, so websites behave as they do in other Chromium browsers.

Ferrium is at an early stage. See [what is missing](#not-available-yet) before using it as your main
browser.

## Features

- Tabs, back, forward, reload and stop
- An address bar that opens addresses and searches DuckDuckGo for everything else
- Sign-in popups that open as tabs and stay connected to the page that opened them
- Blocking of popups you did not click for
- Fullscreen for videos and for the whole browser
- Microsoft Defender SmartScreen left on
- Light and dark appearance, following Windows

## Requirements

- Windows
- The [WebView2 Runtime](https://developer.microsoft.com/microsoft-edge/webview2/), which is
  included in Windows 11

## Build and run

Install [Rust](https://rustup.rs) 1.92 or later with the MSVC toolchain, then run this in the project
folder:

```sh
cargo run --release
```

The browser is built as `target/release/ferrium.exe`. To open pages at startup, pass their addresses:

```sh
ferrium.exe example.com https://www.rust-lang.org
```

## Build the installer

Install [Inno Setup 6](https://jrsoftware.org/isinfo.php), then run:

```sh
powershell -ExecutionPolicy Bypass -File installer/build.ps1
```

This creates `target/installer/Ferrium-Setup.exe`. It installs Ferrium for the current user without
administrator rights, and also installs the WebView2 Runtime if it is missing.

## Keyboard shortcuts

| Shortcut | Action |
|---|---|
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

Cookies, cache and other browsing data are stored in `%LOCALAPPDATA%\Ferrium`. To erase them, close
Ferrium and delete that folder. Uninstalling Ferrium keeps it.

Address bar searches and the new tab page use DuckDuckGo. SmartScreen is a Microsoft service that
checks sites and downloads for known threats.

## Not available yet

- Bookmarks and a history page
- Restoring tabs after a restart
- Ad blocking
- macOS and Linux

## Development

```sh
cargo test
cargo clippy --all-targets
```

| File | Contents |
|---|---|
| `src/main.rs` | Window, tabs and commands |
| `src/native.rs` | Shortcuts, popups and other WebView2 events |
| `src/address.rs` | Deciding between an address and a search |
| `src/shell.html` | Tab strip and toolbar |
| `build.rs` | Turning `assets/logo.svg` into the app icon |
| `installer/` | Windows installer |

Changes are listed in the [changelog](CHANGELOG.md).

## License

Copyright (C) 2026 PierrunoYT

Ferrium is free software: you can redistribute it and/or modify it under the terms of the
[GNU General Public License](LICENSE) as published by the Free Software Foundation, either version 3
of the License, or (at your option) any later version. If you distribute Ferrium or a version based on
it, you must offer the source code under the same license.

An [additional permission](LICENSE-EXCEPTION.md) allows combining Ferrium with Microsoft Edge
WebView2, which is not free software.

Ferrium includes other open-source software. Its licenses are in
[THIRD-PARTY-LICENSES.txt](THIRD-PARTY-LICENSES.txt), which must accompany every copy of
`ferrium.exe` you share.

Ferrium is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the
implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE. See the license for details.
