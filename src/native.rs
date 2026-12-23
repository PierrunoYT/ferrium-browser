// Copyright (C) 2026 PierrunoYT
// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission under GPLv3 section 7: see LICENSE-EXCEPTION.md.

//! WebView2 events that wry does not expose.

use std::{cell::Cell, rc::Rc};

use tao::event_loop::EventLoopProxy;
use webview2_com::{
    AcceleratorKeyPressedEventHandler, ContainsFullScreenElementChangedEventHandler,
    FocusChangedEventHandler, HistoryChangedEventHandler, Microsoft::Web::WebView2::Win32::*,
    NewWindowRequestedEventHandler, SourceChangedEventHandler, WindowCloseRequestedEventHandler,
};
use windows::{
    Win32::UI::{
        Input::KeyboardAndMouse::*,
        WindowsAndMessaging::{MB_ICONERROR, MB_OK, MessageBoxW},
    },
    core::{BOOL, HSTRING, Interface, Result, w},
};

use crate::{Command, TabId, UserEvent};

pub fn show_error(message: &str) {
    unsafe { MessageBoxW(None, &HSTRING::from(message), w!("Ferrium"), MB_OK | MB_ICONERROR) };
}

/// Handles browser shortcuts whichever webview has the keyboard, and records whether it is the shell.
pub fn attach_input(
    controller: &ICoreWebView2Controller,
    proxy: &EventLoopProxy<UserEvent>,
    shell_focused: &Rc<Cell<bool>>,
    is_shell: bool,
) -> Result<()> {
    let proxy = proxy.clone();
    let shell_focused = shell_focused.clone();
    let mut token = 0;
    unsafe {
        controller.add_AcceleratorKeyPressed(
            &AcceleratorKeyPressedEventHandler::create(Box::new(move |_, args| {
                let Some(args) = args else { return Ok(()) };
                let mut kind = COREWEBVIEW2_KEY_EVENT_KIND::default();
                args.KeyEventKind(&mut kind)?;
                if kind != COREWEBVIEW2_KEY_EVENT_KIND_KEY_DOWN
                    && kind != COREWEBVIEW2_KEY_EVENT_KIND_SYSTEM_KEY_DOWN
                {
                    return Ok(());
                }
                let mut key = 0;
                args.VirtualKey(&mut key)?;
                let held = |key: VIRTUAL_KEY| GetKeyState(key.0.into()) < 0;
                let key = VIRTUAL_KEY(key as u16);
                if let Some(command) =
                    shortcut(key, held(VK_CONTROL), held(VK_SHIFT), held(VK_MENU))
                {
                    args.SetHandled(true)?;
                    let _ = proxy.send_event(UserEvent::Command(command));
                }
                Ok(())
            })),
            &mut token,
        )?;
        controller.add_GotFocus(
            &FocusChangedEventHandler::create(Box::new(move |_, _| {
                shell_focused.set(is_shell);
                Ok(())
            })),
            &mut token,
        )
    }
}

fn shortcut(key: VIRTUAL_KEY, ctrl: bool, shift: bool, alt: bool) -> Option<Command> {
    // Ctrl and Alt together is AltGr, which types characters.
    Some(match (ctrl, shift, alt, key) {
        (true, false, false, VK_T) => Command::NewTab,
        (true, false, false, VK_W | VK_F4) => Command::CloseActiveTab,
        (true, false, false, VK_L) | (false, false, true, VK_D) => Command::FocusAddress,
        (false, false, false, VK_F6) => Command::FocusAddress,
        (true, false, false, VK_TAB | VK_NEXT) => Command::NextTab,
        (true, true, false, VK_TAB) | (true, false, false, VK_PRIOR) => Command::PreviousTab,
        (true, false, false, VIRTUAL_KEY(key @ 0x31..=0x38)) => {
            Command::SelectTabAt(usize::from(key - 0x31))
        }
        (true, false, false, VK_9) => Command::SelectLastTab,
        (true, false, false, VK_R) | (false, false, false, VK_F5) => Command::Reload,
        (false, false, true, VK_LEFT) => Command::Back,
        (false, false, true, VK_RIGHT) => Command::Forward,
        (false, false, false, VK_F11) => Command::ToggleFullscreen,
        _ => return None,
    })
}

pub fn attach_tab(
    webview: &ICoreWebView2,
    id: TabId,
    proxy: &EventLoopProxy<UserEvent>,
) -> Result<()> {
    let sender = |event: fn(TabId) -> UserEvent| {
        let proxy = proxy.clone();
        move || {
            let _ = proxy.send_event(event(id));
            Ok(())
        }
    };
    let mut token = 0;
    unsafe {
        let settings = webview.Settings()?;
        settings.SetIsStatusBarEnabled(true)?;
        settings.cast::<ICoreWebView2Settings4>()?.SetIsPasswordAutosaveEnabled(true)?;

        // Also covers in-page navigation, which never fires a page load.
        let changed = sender(UserEvent::Changed);
        webview.add_SourceChanged(
            &SourceChangedEventHandler::create(Box::new(move |_, _| changed())),
            &mut token,
        )?;
        let changed = sender(UserEvent::Changed);
        webview.add_HistoryChanged(
            &HistoryChangedEventHandler::create(Box::new(move |_, _| changed())),
            &mut token,
        )?;
        let closed = sender(UserEvent::Closed);
        webview.add_WindowCloseRequested(
            &WindowCloseRequestedEventHandler::create(Box::new(move |_, _| closed())),
            &mut token,
        )?;

        let events = proxy.clone();
        webview.add_ContainsFullScreenElementChanged(
            &ContainsFullScreenElementChangedEventHandler::create(Box::new(move |webview, _| {
                let Some(webview) = webview else { return Ok(()) };
                let mut fullscreen = BOOL::default();
                webview.ContainsFullScreenElement(&mut fullscreen)?;
                let _ = events.send_event(UserEvent::Fullscreen(id, fullscreen.as_bool()));
                Ok(())
            })),
            &mut token,
        )?;

        // wry's own handler runs first and blocks every popup. Popups the user asked for become
        // tabs; the deferral keeps `window.opener` working, which sign-in popups rely on.
        let events = proxy.clone();
        webview.add_NewWindowRequested(
            &NewWindowRequestedEventHandler::create(Box::new(move |_, args| {
                let Some(args) = args else { return Ok(()) };
                let mut user_initiated = BOOL::default();
                args.IsUserInitiated(&mut user_initiated)?;
                if user_initiated.as_bool() {
                    let deferral = args.GetDeferral()?;
                    let _ = events.send_event(UserEvent::NewWindow { args, deferral });
                }
                Ok(())
            })),
            &mut token,
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn altgr_and_text_editing_keys_are_not_shortcuts() {
        assert_eq!(shortcut(VK_L, true, false, true), None);
        assert_eq!(shortcut(VK_LEFT, true, false, false), None);
        assert_eq!(shortcut(VK_C, true, false, false), None);
        assert_eq!(shortcut(VK_T, false, false, false), None);
    }

    #[test]
    fn number_keys_select_tabs_from_zero() {
        assert_eq!(shortcut(VK_1, true, false, false), Some(Command::SelectTabAt(0)));
        assert_eq!(shortcut(VK_8, true, false, false), Some(Command::SelectTabAt(7)));
        assert_eq!(shortcut(VK_9, true, false, false), Some(Command::SelectLastTab));
    }
}
