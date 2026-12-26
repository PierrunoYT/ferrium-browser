# Ferrium: notes for coding agents

Ferrium is a web browser for Windows, macOS and Linux. The window, tabs and controls are Rust (`tao` and
`wry`); pages are displayed by Microsoft Edge WebView2, WKWebView or WebKitGTK 4.1. The app is called
Ferrium, the crate `ferrium-browser` and the executable `ferrium` (`ferrium.exe` on Windows).

WebView2 has its own field for finding text in a page. On macOS and Linux it is in the toolbar. On macOS,
location requests are refused without asking.

## Commands

```sh
cargo run --release
cargo test
cargo clippy --all-targets
```

Clippy must be free of warnings on every system, since each one compiles its own module.
`.github/workflows/ci.yml` runs clippy and the tests on all three after each push. It also builds the
packages, installs them and starts Ferrium. Then `tests/app.py` uses it with real clicks and key presses. The
jobs with an `instabox` runner use paid machines of instabox.sh. If one stays queued, `instabox ci` tells why.
On its Macs, `tests/app.py` cannot run, since macOS does not let it control other apps.

On Windows, a release build fails with "access denied" while `ferrium.exe` is running: ask the user to close
it, never end the process yourself.

## Source

| File | Contents |
|---|---|
| `src/main.rs` | Window, tabs, `Command` and `UserEvent` handling |
| `src/platform/` | One module per system for what `wry` does not cover: shortcuts, popups, fullscreen |
|`src/address.rs`|Deciding between an address and a search|
|`src/session.rs`|Keeping the open tabs for the next start|
|`src/bookmarks.rs`|Bookmarks|
|`src/history.rs`|Visited pages, and suggestions for the address bar|
|`src/placement.rs`|Keeping the size and place of the window|
|`src/settings.rs`|Settings, except for those of the ad blocker|
|`src/version.rs`|Looking for a new version|
|`src/zoom.rs`|Keeping the size of each site|
|`src/downloads.rs`|The list of downloads|
|`src/handover.rs`|Handing addresses to a Ferrium that runs already|
|`src/profile.rs`|What the files in the browser profile share|
|`src/reopen.rs`|What to open again after WebView2 crashed|
|`src/start.rs`|Building the start page|
| `src/shell.html` | Tab strip and toolbar |
|`src/start.html`|Start page, loaded as a `data:` address|
|`src/blocker.rs`, `src/directives.rs`|Ad blocker: settings and filter lists|
|`src/engine.rs`, `src/page.js`, `src/policy.js`, `src/watcher.js`, `src/picker.js`|What the ad blocker runs inside pages|
|`assets/ublock/`|Scripts of uBlock Origin, converted for the `adblock` crate|
| `build.rs` | Renders `assets/logo.svg` to the icon of each system |
|`tests/app.py`|Uses the running app|
|`installer/`| Windows installer, macOS disk image and Debian package |

The toolbar is its own webview. It sends a `Command` as JSON to Rust, and Rust answers by calling
`window.render(state)`. Rust owns all state. Bookmarks, history and suggestions belong to the toolbar too, so
that websites cannot reach them. It is in front of the pages and becomes higher to show them.

## Rules that are easy to break

- **Never give page webviews an IPC handler.** Only the toolbar may send commands. Anything a website
  can call could control the browser. The ad blocker asks pages instead, as `next_names` and `update_picker`
  do, and treats the answers as untrusted.
- **Never create or drop a webview inside a WebView2 callback.** It can deadlock. Send a `UserEvent`
  and do the work in the event loop.
- **Always complete the deferral of a new-window request**, also on errors. The opening page is blocked
  until then.
- **Open popups with `SetNewWindow`**, not by loading their URL in a new tab. Sign-in popups need
  `window.opener`.
- **Keep `BROWSER_ARGS`.** The defaults in `wry` turn SmartScreen off.
- **Create every tab with the toolbar's WebView2 environment**, so that all tabs share cookies.
- **Nothing about a private window may reach the disk**, unless the user keeps it on purpose, such as a
  bookmark. It is a process of its own, started with `--private`. Whatever saves something must check
  `App::private`. If its tabs cannot be private, it must not open. Do not use `with_incognito` on macOS and
  Linux: it gives each tab its own cookies.
- **Drop `App` before the process exits**, so that WebView2 can save cookies, and private data on Linux goes.
- **Never load `javascript:` addresses typed by the user.** They are searched instead.
- **The scripts of the ad blocker must be in place before a page loads.** WebView2 adds them asynchronously,
  which is too late for the first page of a tab, so `TabBlocker::prepare` waits for them. Do not hold back
  page requests with a deferral of `WebResourceRequested` instead: the tab then hangs.
- **On Windows, only DevTools can stop the first request of a popup.** `WebResourceRequested` misses it if the popup
  has no opener, as after Ctrl+click, and `NavigationStarting` comes too late. `TabBlocker::prepare_popup` therefore
  uses `Fetch`. It must answer every request that pauses, or the tab hangs.
- **WebKit accepts at most 150,000 rules at once**, fewer than the lists have. `convert` splits them, and
  repeats the exceptions, which only work within a part. The names in its store contain the version of the
  rules, as all running Ferriums share it. Do not compile new ones before the last have finished:
  `Blocker::installing` tells.
- **On macOS, a popup needs its own `WKUserContentController`.** It would otherwise share the rules and
  scripts of the page that opens it. On Linux, it always shares them, so `Content` keeps track of the pages.
- **On macOS, unhandled keys must skip tao's view.** `FocusObserver` in `macos.rs` arranges this. Without
  it, Home and End type control characters.
- **On Linux, turn the sandbox on before the first page loads.** WebKitGTK leaves it off by default and
  aborts when it is changed later. Never fall back to running without it.
- **On Linux, a closed page is reported by `destroy`, not `close`.** `wry` destroys the page first.
- **On Windows, answer every `SaveFileSecurityCheckStarting`.** Ferrium hides the window of WebView2 where the user
  could keep a program. Without an answer, the download never ends, and its file goes when Ferrium closes.
- **On Windows, keep the check of each request fast.** Every request of a page waits for it, on the thread
  that also draws the window. WebKit gets the whole list of ads instead and checks by itself.
- `SHELL_HEIGHT` in `main.rs` must equal the heights of `#strip` and `#bar` in `shell.html` together, and
  `BOOKMARKS_BAR_HEIGHT` that of `#favorites`. `--toolbar` there has the same sums.

## Testing the app

Unit tests do not cover the window. After changing tabs, popups, shortcuts, focus or fullscreen, run
the app and try the change. `tests/app.py` covers the ad blocker, the history around it, moving and muting tabs,
switching to them from the address bar, choosing the search engine and private windows. Its first lines say what
it needs. It clicks at fixed places, so update it when the toolbar changes. It moves the mouse and types, so do
not run it on Windows while the user works on the same PC.

- Do not touch the user's profile: set `LOCALAPPDATA` on Windows or `XDG_DATA_HOME` on Linux to a
  temporary folder. On macOS, `cargo run` has its own profile, separate from the installed app.
- On Windows, set `WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS=--remote-debugging-port=9333` to
  inspect the toolbar and the pages through the DevTools protocol.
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

**Ferrium is released as an installer, a disk image and a Debian package, not as a zip.** Do not add a zip
or portable build. All of them must include `LICENSE`, `LICENSE-EXCEPTION.md` and
`THIRD-PARTY-LICENSES.txt`.

`.github/workflows/release.yml` publishes a release when a version tag is pushed. It takes the packages that CI
has built and tested on `main` for that commit. Only release when the user asks for it:

1. Set the version in `Cargo.toml` and `Cargo.lock`, and the date in `CHANGELOG.md`. Commit and push.
2. Wait until CI has passed for that commit.
3. Tag it and push the tag: `git tag v0.1.0`, then `git push origin v0.1.0`.

Never move or reuse the tag of a published release. Publish a new version instead.

On Windows, `powershell -ExecutionPolicy Bypass -File installer/build.ps1` builds the installer. It needs
Inno Setup 6.3 or later. The result is `target/installer/Ferrium-Setup.exe`.

- Never change `AppId` in `installer/ferrium.iss`. Updates would install a second copy.
- It installs for the current user to `%LOCALAPPDATA%\Programs\Ferrium`. `%LOCALAPPDATA%\Ferrium` is the
  browser profile: never install to it, and never delete it when uninstalling.
- Keep `+crt-static` in `.cargo/config.toml`. Without it, Ferrium does not start on PCs that lack the
  Visual C++ Redistributable.
- After changing the installer, test installing, updating while Ferrium is running, and uninstalling.

On macOS, `installer/macos/build.sh` builds `target/installer/Ferrium.dmg`.

- Never change `CFBundleIdentifier` in `Info.plist`. WebKit names the browser profile after it.
- The app is signed without a certificate and not notarized, so macOS warns about downloaded copies.

On Linux, `installer/linux/build.sh` builds `target/installer/ferrium.deb`. Build it on the oldest release
it should run on.

Publish the matching source code with every release, as the GPL requires.

## Licensing

- Ferrium is GPL-3.0-or-later with an additional permission for WebView2. The copyright holder is
  PierrunoYT.
- Start every new source file with the same three-line notice as the existing ones.
- Only add dependencies whose license is compatible with GPL-3.0.
- Update `THIRD-PARTY-LICENSES.txt` whenever a dependency is added, removed or updated. List what this
  prints for `x86_64-pc-windows-msvc`, `aarch64-apple-darwin` and `x86_64-unknown-linux-gnu`, with each
  component's copyright lines:

  ```sh
  cargo tree --target <target> -e normal,no-proc-macro --prefix none -f "{p} {l}"
  ```

- `assets/ublock/resources.json` comes from uBlock Origin 1.78.2. To update it, download the source code of a
  release, run `node assets/ublock/convert.mjs <folder>`, and change the version here and in
  `THIRD-PARTY-LICENSES.txt`.

## Documentation

- Record changes that users notice in `CHANGELOG.md`, in plain language.
- Update `README.md` when features, shortcuts or requirements change.
- Describe Ferrium as "built in Rust". Do not claim that it has a Rust browser engine.
