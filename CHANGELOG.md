# Changelog

Notable changes to Alp are listed here. The format follows
[Keep a Changelog](https://keepachangelog.com/en/1.1.0/), and versions follow
[Semantic Versioning](https://semver.org/).

## [Unreleased]

- Swipe left or right with two fingers over the sidebar to switch spaces.
- Choose a profile for each space. Spaces with the same profile share cookies, logins and browsing history.
  Previous visits stay in the default profile.
- Turn on “Show the same tabs in all windows” in Settings and restart Alp to share open and pinned tabs
  between regular windows.

## [0.1.0] - 2026-12-28

Alp is a small, open-source browser built in Rust. It blocks ads and trackers from the start, keeps your history on your
computer, and sorts your tabs into spaces. This is the first version, for Windows, macOS and Linux.

### Tabs and windows

- Tabs that you can move, duplicate, pin, mute, rename and reopen, with the icons of their websites. They come back at
  the next start.
- A sidebar with favorites, folders inside folders, and spaces with their own name, icon and colors. A space can have
  its own cookies and logins. If you prefer your tabs at the top, choose that at the first start or in the settings.
- A command bar that finds tabs, bookmarks, visited pages and everything that Alp can do.
- Split view with up to four pages. Drag a tab over the page to put it there.
- Previews of links in front of the page you are on, and a card for the tab that the mouse rests on. It has the whole
  title, unread messages in Gmail, your next events, or the checks and reviews of a pull request.
- Selecting several tabs with Ctrl+click or Shift+click, to move, pin, close or split them together.
- Turning a folder into a space of its own, and a space into a folder of another one.
- An archive for tabs that you have not looked at for a while.
- Several windows, and moving tabs between them. The tabs of the main one come back at the next start, and those of the
  others go to the archive when you close them.
- Sleep for tabs that you do not use for some hours, which saves memory. They wake up when you select them. On macOS and
  Linux, their pages load again then. Favorites, and tabs that play something or that you have typed in, stay awake.
- Private windows that forget their pages, cookies and logins when you close them.
- Small windows for links of other programs. You can choose in which space such links open.
- A shortcut that opens a small window from any program. This is off until you turn it on in the settings. On Linux with
  Wayland, your desktop has to start `alp --small` instead.
- A toolbar in the color of the website, if you turn that on.
- Undo for closing and moving tabs.

### Pages

- One box for addresses and searches, with twelve search engines. `@wikipedia ferrets` searches on a website right away,
  and you can add your own searches.
- A calculator in the address bar and the command bar. Type `20% of 50`, and Enter copies the result.
- Ad blocking with the filter lists and scripts of uBlock Origin. You can also hide any part of a page.
- Clean links. Addresses that you copy or share leave out what only tracks, such as `utm_source`.
- Links that go to a quote on a page. Select some text, and choose "Copy link to the selected text".
- Boosts, which change the colors, the font or the look of a website for you. There are nine fonts to choose from.
- A button for each site, for its size, look, permissions, cookies and data.
- Captures of an area, of what you see, or of a whole page.
- Search in the page, zoom that Alp keeps for each site, printing, fullscreen and developer tools.
- Translation of public pages with Google.
- Sign-in popups open as tabs and stay connected to the page that opened them. Others are blocked.

### More than pages

- Bookmarks, history and downloads, with a search. They stay on your computer. A new tab shows the bookmarks that you
  use most.
- Notes with texts, pictures and links, on which you can also draw.
- Your next event in the sidebar, with a button to join its call, and folders with the pull requests of somebody on
  GitHub.
- A player in the sidebar for tabs that play something. On Windows and macOS, a video goes on in a small window.
- Questions to a language model of your choice, about the page you are on or right from the command bar. It can also sort
  and name your tabs. This is off until you set it up.
- Summaries of links, if you turn this on. Hold Shift and rest the mouse on a link, and the language model tells what is
  behind it.
- Short names from the language model for tabs that you pin, if you turn this on.
- Better names for downloads from that language model, if you turn this on. The list of downloads can undo them.
- Extensions from the Chrome Web Store and Edge Add-ons, on Windows.

### Moving in and sharing

- A short welcome at the first start. It takes over your things from other browsers, and asks where you want your tabs
  and what you search with.
- Import of bookmarks and history from Chrome, Edge, Firefox, Arc and 14 other browsers, and of the spaces and pinned
  tabs of Arc.
- Sharing of bookmarks, boosts, searches, spaces and pinned tabs between your computers, encrypted, through a folder of
  your choice.
- Sharing of a space, a folder or a split view with others, as a link. Its page shows the tabs in any browser, and Alp
  adds them. The tabs are in the link itself, and no server gets them.
- Your own keyboard shortcuts.
- Updates with one click. Alp tells you about a new version, checks what it downloads, and starts again with it.
- Buttons in the settings for the launch video and for help if you come from Arc.

### Security

- Pages loaded over plain HTTP are marked "Not secure".
- Websites have to ask before they use the camera, microphone or location.
- On macOS and Linux, a sign on the tab tells that its page uses the camera or microphone. Click it to pause them.
- On Windows, Microsoft Defender SmartScreen stays on, and Alp asks before it keeps a downloaded program.
- On Linux, websites run in a sandbox that keeps them away from your files.

### Packages

- An installer for Windows in English and German, which needs no administrator rights.
- A disk image for Macs with Apple silicon and Intel, signed and checked by Apple.
- A package for Debian, Ubuntu and systems based on them.

### Good to know

- Alp needs Windows 10 (version 1809) or later, macOS 12 or later, or Linux with WebKitGTK 4.1.
- Extensions work on Windows only.
- On macOS, websites cannot get your location yet.
- Passwords are not imported from other browsers.
