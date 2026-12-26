// Copyright (C) 2026 PierrunoYT
// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission under GPLv3 section 7: see LICENSE-EXCEPTION.md.

//! Keyboard shortcuts on Windows and Linux. On macOS they belong to the menu bar.

use crate::{Command, Panel};

#[derive(Clone, Copy)]
pub enum Key {
    /// A letter in lower case, a digit or a symbol.
    Char(char),
    Tab,
    Left,
    Right,
    PageUp,
    PageDown,
    Function(u8),
}

#[derive(Clone, Copy, Default)]
pub struct Modifiers {
    pub ctrl: bool,
    pub shift: bool,
    pub alt: bool,
}

pub fn shortcut(key: Key, modifiers: Modifiers) -> Option<Command> {
    use Key::*;

    let Modifiers { ctrl, shift, alt } = modifiers;
    // Ctrl and Alt together is AltGr, which types characters.
    Some(match (ctrl, shift, alt, key) {
        (true, false, false, Char('t')) => Command::NewTab,
        (true, true, false, Char('t')) => Command::ReopenTab,
        (true, true, false, Char('k')) => Command::DuplicateTab(None),
        (true, true, false, Char('n')) => Command::NewPrivateWindow,
        (true, false, false, Char('w') | Function(4)) => Command::CloseActiveTab,
        (true, false, false, Char('m')) => Command::ToggleMute(None),
        (true, false, false, Char('l')) | (false, false, true, Char('d')) => Command::FocusAddress,
        (false, false, false, Function(6)) => Command::FocusAddress,
        (true, false, false, Tab | PageDown) => Command::NextTab,
        (true, true, false, Tab) | (true, false, false, PageUp) => Command::PreviousTab,
        (true, true, false, PageUp) => Command::MoveActiveTab { backwards: true },
        (true, true, false, PageDown) => Command::MoveActiveTab { backwards: false },
        (true, false, false, Char(digit @ '1'..='8')) => {
            Command::SelectTabAt(digit as usize - '1' as usize)
        }
        (true, false, false, Char('9')) => Command::SelectLastTab,
        (true, false, false, Char('r')) | (false, false, false, Function(5)) => Command::Reload,
        (true, true, false, Char('r')) | (true, false, false, Function(5)) => Command::ReloadWithoutCache,
        (false, false, true, Left) => Command::Back,
        (false, false, true, Right) => Command::Forward,
        (false, false, false, Function(11)) => Command::ToggleFullscreen,
        (true, false, false, Char('d')) => Command::ToggleBookmark,
        (true, true, false, Char('o')) => Command::TogglePanel(Panel::Bookmarks),
        (true, true, false, Char('b')) => Command::ToggleBookmarksBar,
        (true, false, false, Char('h')) => Command::TogglePanel(Panel::History),
        (true, false, false, Char('j')) => Command::TogglePanel(Panel::Downloads),
        (true, false, false, Char(',')) => Command::TogglePanel(Panel::Settings),
        #[cfg(not(windows))]
        (true, false, false, Char('f')) => Command::ShowFind,
        #[cfg(not(windows))]
        (true, false, false, Char('g')) | (false, false, false, Function(3)) => {
            Command::FindAgain { backwards: false }
        }
        #[cfg(not(windows))]
        (true, true, false, Char('g')) | (false, true, false, Function(3)) => {
            Command::FindAgain { backwards: true }
        }
        (true, _, false, Char('+' | '=')) => Command::ZoomIn,
        (true, false, false, Char('-')) => Command::ZoomOut,
        (true, false, false, Char('0')) => Command::ZoomReset,
        // WebView2 prints by itself.
        (true, false, false, Char('p')) if cfg!(target_os = "linux") => Command::Print,
        _ => return None,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    const CTRL: Modifiers = Modifiers { ctrl: true, shift: false, alt: false };

    #[test]
    fn altgr_and_text_editing_keys_are_not_shortcuts() {
        assert_eq!(shortcut(Key::Char('l'), Modifiers { alt: true, ..CTRL }), None);
        assert_eq!(shortcut(Key::Left, CTRL), None);
        assert_eq!(shortcut(Key::Char('c'), CTRL), None);
        assert_eq!(shortcut(Key::Char('t'), Modifiers::default()), None);
    }

    #[test]
    fn shift_moves_the_tab_instead_of_switching() {
        let shift = Modifiers { shift: true, ..CTRL };
        assert_eq!(shortcut(Key::PageUp, CTRL), Some(Command::PreviousTab));
        assert_eq!(shortcut(Key::PageUp, shift), Some(Command::MoveActiveTab { backwards: true }));
        assert_eq!(shortcut(Key::PageDown, shift), Some(Command::MoveActiveTab { backwards: false }));
    }

    #[test]
    fn number_keys_select_tabs_from_zero() {
        assert_eq!(shortcut(Key::Char('1'), CTRL), Some(Command::SelectTabAt(0)));
        assert_eq!(shortcut(Key::Char('8'), CTRL), Some(Command::SelectTabAt(7)));
        assert_eq!(shortcut(Key::Char('9'), CTRL), Some(Command::SelectLastTab));
    }
}
