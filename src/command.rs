// Copyright (C) 2026 PierrunoYT
// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission under GPLv3 section 7: see LICENSE-EXCEPTION.md.

//! What the user can ask for.

use serde::{Deserialize, Serialize};

use crate::{
    TabId,
    bookmarks::Bookmark,
    boosts::Boost,
    capture,
    cards::{Rest, Target},
    media, notes,
    session::{FolderId, Space, SpaceId},
    settings::SearchEngine,
    split::Side,
};

/// Something the user asked for, from the shell page or a keyboard shortcut.
#[derive(Clone, Debug, PartialEq, Deserialize)]
#[serde(tag = "type", content = "value", rename_all = "camelCase")]
pub enum Command {
    /// The shell page has loaded and can be rendered.
    Ready,
    /// Closes the window. The entry that macOS offers for this does not wait for the end of a note.
    #[cfg(target_os = "macos")]
    Quit,
    NewTab,
    /// The mouse is down on the button for that.
    PressNewTab,
    /// The user has clicked it, which closes the command bar if that was open.
    ClickNewTab,
    /// Opens a window next to the main one, or the main one if that is closed.
    NewWindow,
    /// Opens an empty small window.
    NewSmallWindow,
    /// Opens a window that forgets everything when it is closed.
    NewPrivateWindow,
    /// Moves a tab to a window of its own, or the active one without an ID.
    MoveToNewWindow(Option<TabId>),
    /// Moves a tab of another window to the main one, or the active one without an ID.
    MoveToMain(Option<TabId>),
    /// Goes to a tab. This ends the selection of several ones.
    SelectTab(TabId),
    /// Adds a tab to the selected ones, or takes it out.
    ToggleSelected(TabId),
    /// Selects all tabs from the last one that was clicked up to this one.
    SelectUpTo(TabId),
    EndSelection,
    /// Selects a tab instead of opening its page here, and closes this tab if it is a new one.
    SwitchToTab(TabId),
    SelectTabAt(usize),
    SelectLastTab,
    NextTab,
    PreviousTab,
    /// Goes to the tab that was used last, or further back if this comes again right away.
    NextRecentTab {
        backwards: bool,
    },
    /// Whether that goes by the last use, rather than by the order of the tabs.
    UseRecentTabs(bool),
    ShowDeveloperTools,
    /// Shows the source of the active page in a new tab. WebKit has no such view.
    #[cfg(windows)]
    ViewSource,
    /// Whether all websites have a button for the developer tools.
    SetDeveloperMode(bool),
    /// Controls what a tab plays.
    ControlMedia {
        id: TabId,
        action: media::Action,
    },
    ClosePlayer(TabId),
    /// Whether a video goes on in a small window when the user leaves its tab.
    FloatVideos(bool),
    /// Saves a picture of the page.
    Capture(capture::Kind),
    /// Moves a tab to another place, counted from zero, while the user drags it. The others with these IDs come along.
    MoveTabs {
        id: TabId,
        ids: Vec<TabId>,
        index: usize,
    },
    /// The user drags tabs over this place of the window, which is not in the toolbar, or is back there.
    DragOver {
        ids: Vec<TabId>,
        at: Option<(f64, f64)>,
    },
    /// Lets go of them, at this place if it is not in the toolbar.
    DropTabs {
        ids: Vec<TabId>,
        at: Option<(f64, f64)>,
    },
    CancelDrag,
    /// Moves the active tab by one place.
    MoveActiveTab {
        backwards: bool,
    },
    /// Mutes a tab, or the active one without an ID. Does the opposite if it is muted.
    ToggleMute(Option<TabId>),
    /// Pauses the camera and microphone of a tab, or of the active one without an ID. Lets the page use them again if
    /// they are paused.
    #[cfg(not(windows))]
    ToggleRecording(Option<TabId>),
    CloseTab(TabId),
    CloseTabs(Vec<TabId>),
    /// Puts tabs into the archive and closes them.
    ArchiveTabs(Vec<TabId>),
    PinTabs {
        ids: Vec<TabId>,
        pinned: bool,
    },
    MuteTabs {
        ids: Vec<TabId>,
        muted: bool,
    },
    CopyTabLinks(Vec<TabId>),
    /// Shows these tabs next to each other.
    SplitTabs(Vec<TabId>),
    CloseActiveTab,
    ReopenTab,
    /// Undoes the last closing or moving of tabs.
    Undo,
    /// Opens an empty tab, also where `NewTab` opens the command bar.
    OpenStartPage,
    /// Opens the address of a tab once more, next to it. Without an ID, that of the active one.
    DuplicateTab(Option<TabId>),
    CloseOtherTabs(TabId),
    CloseTabsToRight(TabId),
    /// Keeps a tab in front of the others, or stops that.
    TogglePin(TabId),
    /// Shows a tab in every space, or only pins it to its own one.
    ToggleFavorite(TabId),
    /// Goes back to the page that the user has pinned.
    BackToPinned(TabId),
    /// Pins the page on screen in place of the one before.
    ReplacePinned(TabId),
    SelectSpace(SpaceId),
    SelectSpaceAt(usize),
    SelectNextSpace {
        backwards: bool,
    },
    /// Copies the address of the active page, or a link to it.
    CopyAddress {
        markdown: bool,
    },
    /// Copies a link to the text that is selected on the page.
    CopyQuote,
    /// Copies the result of a sum.
    CopyResult(String),
    /// Whether to leave out the parts of an address that only track when copying it.
    CopyWithoutTrackers(bool),
    /// Copies links to the tabs in a folder, or in the space on screen.
    CopyLinks(Option<FolderId>),
    /// Copies links to all tabs, by space and folder.
    CopySpaces,
    /// Copies the space on screen, a folder or the split view on screen for somebody else.
    ShareSpace,
    ShareFolder(FolderId),
    ShareSplit,
    MuteAll(bool),
    /// Makes a space and shows it.
    AddSpace,
    /// Shows a space and lets the user change it.
    AskForSpace(SpaceId),
    EditSpace(Space),
    /// Closes the tabs of a space, too.
    RemoveSpace(SpaceId),
    /// Lets the user choose in which other space this one becomes a folder.
    AskForFolderPlace(SpaceId),
    SpaceToFolder {
        id: SpaceId,
        target: SpaceId,
    },
    /// Makes a space of a folder and everything in it.
    FolderToSpace(FolderId),
    MoveToSpace {
        ids: Vec<TabId>,
        space: SpaceId,
    },
    /// Pins tabs in a new folder.
    AddFolder(Vec<TabId>),
    /// Pins tabs in a folder, or outside of all.
    MoveToFolder {
        ids: Vec<TabId>,
        folder: Option<FolderId>,
    },
    /// Lets the user change the name and icon of a tab, or of the active one without an ID.
    AskForTabName(Option<TabId>),
    RenameTab {
        id: TabId,
        name: String,
        icon: String,
    },
    /// Opens or closes a folder.
    ToggleFolder(FolderId),
    ShowFolderMenu(FolderId),
    /// Lets the user type another name.
    AskForFolderName(FolderId),
    RenameFolder {
        id: FolderId,
        name: String,
    },
    /// Its tabs and folders stay.
    RemoveFolder(FolderId),
    AddFolderInside(FolderId),
    /// Adds a folder with the open pull requests of somebody on GitHub.
    AddLiveFolder(String),
    OpenLive(String),
    /// Shows the calendar at this address in the sidebar, or none anymore.
    SetCalendar(Option<String>),
    /// Shows the page in the language of the user.
    Translate,
    /// Chooses the language model, or none with an empty address.
    SetModel {
        address: String,
        name: String,
        key: String,
    },
    AskAboutPage(String),
    /// Asks the language model something that has nothing to do with a page, or lets the user type that.
    AskModel(String),
    /// Lets the language model sort the open tabs into folders, or name the one on screen.
    TidyTabs,
    NameTab,
    /// Whether it gives downloads better names.
    NameDownloads(bool),
    /// Whether it gives short names to tabs that the user pins.
    NamePinned(bool),
    /// Whether it summarizes links that the mouse rests on.
    SummarizeLinks(bool),
    /// Downloads the extension at this address in a store.
    #[cfg(windows)]
    AddExtension(String),
    /// Runs this version of an extension, which the user has seen.
    #[cfg(windows)]
    AcceptExtension {
        id: String,
        version: String,
    },
    #[cfg(windows)]
    EnableExtension {
        id: String,
        enabled: bool,
    },
    #[cfg(windows)]
    RemoveExtension(String),
    /// Shows the window of an extension, or its options.
    #[cfg(windows)]
    OpenExtension {
        id: String,
        options: bool,
    },
    /// Moves a folder into another one, or out of all.
    MoveFolder {
        id: FolderId,
        parent: Option<FolderId>,
    },
    /// Opens or closes all folders of the space on screen.
    OpenAllFolders(bool),
    /// Closes the tabs of the space that are not pinned.
    CloseUnpinned,
    /// Lets the user choose what to show on this side of the active tab.
    AddToSplit(Side),
    /// Gives the active tab another place in its split.
    MoveInSplit {
        backwards: bool,
    },
    /// Gives the active tab more or less room in its split.
    ResizeInSplit {
        larger: bool,
    },
    /// Gives all tabs of the split on screen the same room.
    EvenSplit,
    /// Shows a tab next to the active one.
    SplitWith(TabId),
    /// Makes a tab of the page that the user has a look at.
    KeepPeek,
    /// Shows that page next to the one with its link.
    SplitPeek,
    /// Changes the look of a site.
    SetBoost {
        site: String,
        boost: Boost,
    },
    /// Copies a boost as a text for somebody else.
    ShareBoost {
        site: String,
        boost: Boost,
    },
    /// The user goes on in the toolbar, such as with a click.
    ToolbarFocused,
    /// Opens a tab from the archive again.
    OpenArchived(String),
    /// After how many hours to archive tabs, or never.
    ArchiveAfter(Option<u32>),
    /// After how many minutes to let unused tabs sleep, or never.
    SleepAfter(Option<u32>),
    /// Whether to open links of other programs in small windows.
    UseSmallWindows(bool),
    /// After how many hours without use small windows close, or never.
    CloseSmallWindowsAfter(Option<u32>),
    /// Whether a shortcut opens a small window from any program.
    OpenSmallAnywhere(bool),
    /// Whether all windows but private and small ones have the same tabs, from the next start on.
    ShareWindows(bool),
    /// Opens links of other programs to this site in a space.
    AddRoute {
        site: String,
        space: SpaceId,
    },
    RemoveRoute(String),
    /// Adds a search on a site. The address has `%s` in place of the text.
    AddSearch {
        name: String,
        address: String,
    },
    RemoveSearch(String),
    /// Whether the user presses keys for a new shortcut, which then do nothing else.
    RecordShortcut(bool),
    /// Gives an action another shortcut, or none for an empty text.
    SetShortcut {
        id: String,
        keys: String,
    },
    ResetShortcut(String),
    /// Shows a card about what the mouse or the keyboard rests on.
    ShowCard(Rest),
    /// Whether the mouse is on the card.
    MouseOnCard(bool),
    /// Whether it is on the tab or pull request of that.
    MouseOnTarget(bool),
    HideCard,
    /// Goes to the tab or pull request of a card.
    TakeCard(Target),
    /// The card with this number needs that many logical pixels. The text is for screen readers.
    ResizeCard {
        number: u32,
        height: f64,
        text: String,
    },
    /// Whether to show cards about tabs.
    PreviewTabs(bool),
    /// Whether links to other sites open as a preview in pinned tabs.
    PeekFromPinned(bool),
    /// Shows a tab alone again.
    LeaveSplit(TabId),
    /// Puts the tabs of a split above each other, or side by side again.
    TurnSplit(TabId),
    /// Shows what the user can do with a tab.
    ShowTabMenu(TabId),
    Navigate(String),
    Back,
    Forward,
    Reload,
    /// Asks the site for everything again, also for what is in the cache.
    ReloadWithoutCache,
    Stop,
    FocusAddress,
    ToggleFullscreen,
    ZoomIn,
    ZoomOut,
    ZoomReset,
    Print,
    /// Adds the active page to the bookmarks, or removes it.
    ToggleBookmark,
    /// Shows a list in place of the page, or hides it again.
    TogglePanel(Panel),
    HidePanel,
    /// Closes the welcome, at its end or before.
    EndWelcome,
    SearchPanel(String),
    RemoveItem(String),
    RenameBookmark {
        url: String,
        title: String,
    },
    /// Forgets the visits of the last hours, or everything.
    ClearHistory {
        hours: Option<u32>,
    },
    /// Deletes the cookies and everything else that websites keep.
    ClearSiteData,
    /// Blocks ads on the site of the active page, or allows them.
    ToggleBlocking,
    /// Blocks ads, except on the allowed sites, or nowhere.
    EnableBlocking(bool),
    /// Replaces the user's own rules for the ad blocker.
    SetRules {
        /// Those that the user has started from.
        known: String,
        rules: String,
    },
    AddList(String),
    RemoveList(String),
    /// Shows what the user can do about the site of the active page.
    ShowSiteMenu,
    /// Deletes the cookies and other data of that site.
    ClearThisSite,
    /// Lets that site ask again for the camera and other things.
    #[cfg(windows)]
    ForgetPermissions,
    /// Lets the user click an element of the page to hide it from now on, or stops that.
    PickElement,
    SetSearchEngine(SearchEngine),
    /// Adds the bookmarks from a file of another browser.
    ImportBookmarks(Vec<Bookmark>),
    /// Takes over what the user has in the browser with this ID.
    ImportFrom(String),
    /// Shares bookmarks, spaces and more with other devices through a folder.
    ShareWithDevices {
        folder: String,
        password: String,
    },
    StopSharing,
    /// Saves the bookmarks in a file for other browsers.
    ExportBookmarks,
    /// Whether to look for new versions of Alp.
    CheckVersion(bool),
    /// Whether to open the tabs of the last time at the start.
    RestoreTabs(bool),
    /// Whether to show the bookmarks below the address bar.
    ShowBookmarksBar(bool),
    ToggleBookmarksBar,
    /// Whether to show the tabs and the address bar in a sidebar.
    ShowSidebar(bool),
    /// Hides the sidebar, or shows it again.
    ToggleSidebar,
    /// Sets the width of the sidebar in logical pixels. `done` tells that the user has let it go.
    ResizeSidebar {
        width: f64,
        done: bool,
    },
    /// Whether the toolbar takes the color that a website names for it.
    ColorToolbar(bool),
    /// Has the system open links with Alp.
    BecomeDefaultBrowser,
    /// Keeps a download that could harm the computer.
    #[cfg(windows)]
    KeepDownload(std::path::PathBuf),
    /// Gives a download the name back that it had before the language model gave it another one.
    UndoName(std::path::PathBuf),
    /// Shows a downloaded file in its folder.
    ShowDownload(std::path::PathBuf),
    /// Asks for a small picture of a capture.
    ShowPreview(std::path::PathBuf),
    OpenCapture(std::path::PathBuf),
    /// Starts a note, or one with a picture.
    AddNote,
    /// Starts a note with a link to the page.
    AddNoteWithPage,
    AddNoteWithCapture(std::path::PathBuf),
    ShowNote(String),
    SaveNote(notes::Note),
    /// Forgets what could not be saved of a note.
    DiscardNote(String),
    /// Whether the toolbar is preparing pictures for a note.
    PreparePictures(bool),
    /// Adds a picture to a note that is not on screen anymore.
    AddPictureToNote { id: String, picture: String, width: f64, height: f64 },
    /// The toolbar has sent what the user has written last.
    NoteFinished,
    DeleteNote(String),
    /// Asks for the latest version right away.
    CheckNow,
    /// Installs the latest version and starts Alp again, or opens its page if that is not possible.
    InstallNewVersion,
    OpenInNewTab(String),
    /// Asks for pages that fit the text in the address bar.
    Suggest(String),
    /// Shows that many logical pixels of suggestions below the toolbar, in front of the page.
    ResizeSuggestions(f64),
    /// The page of the command bar has loaded.
    BarReady,
    /// Asks for what fits the text in the command bar.
    AskCommandBar(String),
    ResizeCommandBar(f64),
    HideCommandBar,
    /// Does what the command bar has offered at this place.
    TakeOffer(usize),
    /// Shows the field for finding text in the page. WebView2 has its own.
    #[cfg(not(windows))]
    ShowFind,
    #[cfg(not(windows))]
    Find(FindQuery),
    /// Goes to the next match, or to the previous one.
    #[cfg(not(windows))]
    FindAgain {
        backwards: bool,
    },
    #[cfg(not(windows))]
    StopFind,
}

impl Command {
    /// Whether this changes spaces, their profiles or folders, rather than where tabs are. Opening and closing a folder
    /// only changes what is on screen.
    pub fn manages_spaces(&self) -> bool {
        matches!(
            self,
            Self::AddSpace
                | Self::AskForSpace(_)
                | Self::EditSpace(_)
                | Self::RemoveSpace(_)
                | Self::AskForFolderPlace(_)
                | Self::SpaceToFolder { .. }
                | Self::FolderToSpace(_)
                | Self::AddFolder(_)
                | Self::AddFolderInside(_)
                | Self::AddLiveFolder(_)
                | Self::AskForFolderName(_)
                | Self::RenameFolder { .. }
                | Self::RemoveFolder(_)
                | Self::MoveFolder { .. }
                | Self::TidyTabs
        )
    }
}

#[cfg(not(windows))]
#[derive(Clone, Debug, PartialEq, Deserialize)]
pub struct FindQuery {
    pub text: String,
    pub backwards: bool,
    /// Whether to go on from the current match, rather than to check whether it still matches.
    pub again: bool,
}

/// A list that the toolbar can show in place of the page.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Panel {
    Bookmarks,
    History,
    Downloads,
    Archive,
    Captures,
    Notes,
    /// The tabs of all spaces.
    AllTabs,
    Boost,
    /// Questions about the page to a language model.
    Ask,
    AdBlocking,
    Settings,
    /// Sets Alp up at the first start.
    Welcome,
}
