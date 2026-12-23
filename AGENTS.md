# Ferrium: notes for coding agents

Ferrium is a Windows web browser. The window, tabs and controls are Rust (`tao` and `wry`); pages are
displayed by Microsoft Edge WebView2. The app is called Ferrium, the crate `ferrium-browser` and the
executable `ferrium.exe`.

## macOS and Linux port: in progress

The code for macOS (WKWebView) and Linux (WebKitGTK 4.1) passes clippy, but **has never been run**. Do
not claim support in the README before the list below has been checked on a real system.

Linux needs `libwebkit2gtk-4.1-dev`, `libgtk-3-dev`, `libdbus-1-dev` and `pkg-config` (Debian/Ubuntu
names, not verified).

Check on each system:

- The toolbar and the page are laid out correctly, also after resizing and on high-DPI screens
- Tabs, address bar, back, forward, reload, stop, zoom and print
- The address changes on in-page navigation (`history.pushState`)
- A sign-in popup opens as a tab, can message `window.opener`, and `window.close()` closes it
- Popups without a click are blocked
- Shortcuts work with the keyboard in the page and in the toolbar; on macOS also copy and paste
- Fullscreen videos and the fullscreen command
- Downloads are saved to the Downloads folder and shown in the toolbar
- Camera, microphone and location ask first. On macOS, `wry` grants camera and microphone by default
- On macOS: `alert`, `confirm` and `prompt`, and the error page for a site that does not exist
- Cookies survive a restart, and no process stays behind after closing

Still to do: packages for both systems, their dependencies in `THIRD-PARTY-LICENSES.txt`, README and
changelog. Finding text in a page is only built into WebView2. Remove this section when done.

## Commands

```sh
cargo run --release
cargo test
cargo clippy --all-targets
```

Clippy must be free of warnings. A release build fails with "access denied" while `ferrium.exe` is
running: ask the user to close it, never end the process yourself.

## Source

| File | Contents |
|---|---|
| `src/main.rs` | Window, tabs, `Command` and `UserEvent` handling |
| `src/platform/` | One module per system for what `wry` does not cover: shortcuts, popups, fullscreen |
| `src/address.rs` | Deciding between an address and a search |
| `src/shell.html` | Tab strip and toolbar |
| `build.rs` | Renders `assets/logo.svg` to the icon embedded in `ferrium.exe` |
| `installer/` | Inno Setup script and the script that builds it |

The toolbar is its own webview. It sends a `Command` as JSON to Rust, and Rust answers by calling
`window.render(state)`. Rust owns all state.

## Rules that are easy to break

- **Never give page webviews an IPC handler.** Only the toolbar may send commands. Anything a website
  can call could control the browser.
- **Never create or drop a webview inside a WebView2 callback.** It can deadlock. Send a `UserEvent`
  and do the work in the event loop.
- **Always complete the deferral of a new-window request**, also on errors. The opening page is blocked
  until then.
- **Open popups with `SetNewWindow`**, not by loading their URL in a new tab. Sign-in popups need
  `window.opener`.
- **Keep `BROWSER_ARGS`.** The defaults in `wry` turn SmartScreen off.
- **Create every tab with the toolbar's WebView2 environment**, so that all tabs share cookies.
- **Drop `App` before the process exits**, so that WebView2 can save cookies.
- **Never load `javascript:` addresses typed by the user.** They are searched instead.
- `SHELL_HEIGHT` in `main.rs` must equal the `body` height in `shell.html`.

## Testing the app

Unit tests do not cover the window. After changing tabs, popups, shortcuts, focus or fullscreen, run
the app and try the change.

- Set `LOCALAPPDATA` to a temporary folder so that the user's profile is not touched.
- Set `WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS=--remote-debugging-port=9333` to inspect the toolbar and
  the pages through the DevTools protocol.
- Shortcuts need real key presses. Check that Ferrium is the foreground window before sending any.
- Close every instance you started. One left running keeps the profile open and makes restart tests
  meaningless.

## Commits

Commit every new feature or change separately, then push it.

- One feature, fix or change per commit, together with its tests, `CHANGELOG.md` entry and
  documentation.
- Before committing code, `cargo test` and `cargo clippy --all-targets` must pass.
- Write a short subject that says what the commit does, such as `Add bookmarks` or
  `Fix focus after closing a tab`.
- Commit only your own changes. Leave other uncommitted work alone.
- Push after each commit. If the push is rejected, pull and resolve the conflict. Never force-push.
- Never commit secrets, browser profiles or anything in `target/`.

## Releases

**Ferrium is released as an installer, not as a zip.** Do not add a zip or portable build.

Build it with `powershell -ExecutionPolicy Bypass -File installer/build.ps1`, which needs Inno Setup 6.
The result is `target/installer/Ferrium-Setup.exe`.

- Never change `AppId` in `installer/ferrium.iss`. Updates would install a second copy.
- It installs for the current user to `%LOCALAPPDATA%\Programs\Ferrium`. `%LOCALAPPDATA%\Ferrium` is the
  browser profile: never install to it, and never delete it when uninstalling.
- It must include `LICENSE`, `LICENSE-EXCEPTION.md` and `THIRD-PARTY-LICENSES.txt`.
- Keep `+crt-static` in `.cargo/config.toml`. Without it, Ferrium does not start on PCs that lack the
  Visual C++ Redistributable.
- After changing the installer, test installing, updating while Ferrium is running, and uninstalling.

Publish the matching source code with every release, as the GPL requires.

## Licensing

- Ferrium is GPL-3.0-or-later with an additional permission for WebView2. The copyright holder is
  PierrunoYT.
- Start every new source file with the same three-line notice as the existing ones.
- Only add dependencies whose license is compatible with GPL-3.0.
- Update `THIRD-PARTY-LICENSES.txt` whenever a dependency is added, removed or updated. List what this
  prints, with each component's copyright lines:

  ```sh
  cargo tree --target x86_64-pc-windows-msvc -e normal,no-proc-macro --prefix none -f "{p} {l}"
  ```

## Documentation

- Record changes that users notice in `CHANGELOG.md`, in plain language.
- Update `README.md` when features, shortcuts or requirements change.
- Describe Ferrium as "built in Rust". Do not claim that it has a Rust browser engine.
