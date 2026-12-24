// Copyright (C) 2026 PierrunoYT
// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission under GPLv3 section 7: see LICENSE-EXCEPTION.md.

//! What differs between Windows (WebView2), macOS (WKWebView) and Linux (WebKitGTK). Each system has
//! a module with the same items: `Host`, `attach_tab` and `show_error`.

#[cfg(target_os = "linux")]
mod linux;
#[cfg(target_os = "macos")]
mod macos;
#[cfg(not(target_os = "macos"))]
mod shortcuts;
#[cfg(windows)]
mod windows;

#[cfg(target_os = "linux")]
pub use linux::*;
#[cfg(target_os = "macos")]
pub use macos::*;
#[cfg(windows)]
pub use windows::*;

#[cfg(not(target_os = "linux"))]
pub use bounds::layout;

/// Where Ferrium keeps its own files, such as the open tabs.
#[cfg(not(target_os = "macos"))]
pub use data_dir as profile_dir;

/// Places the webviews by coordinates. On Linux, GTK containers do this.
#[cfg(not(target_os = "linux"))]
mod bounds {
    use tao::{
        dpi::{PhysicalPosition, PhysicalSize},
        window::Window,
    };
    use wry::{Rect, WebView};

    use crate::SHELL_HEIGHT;

    pub fn layout(
        window: &Window,
        shell: &WebView,
        page: &WebView,
        shell_visible: bool,
        shell_covers_page: bool,
    ) -> wry::Result<()> {
        let shell_area =
            if shell_covers_page { page_bounds(window, false) } else { shell_bounds(window) };
        shell.set_bounds(shell_area)?;
        page.set_bounds(page_bounds(window, shell_visible))
    }

    pub fn shell_bounds(window: &Window) -> Rect {
        rect(0, window.inner_size().width, shell_height(window))
    }

    pub fn page_bounds(window: &Window, shell_visible: bool) -> Rect {
        let size = window.inner_size();
        let top = if shell_visible { shell_height(window) } else { 0 };
        rect(top, size.width, size.height.saturating_sub(top))
    }

    fn shell_height(window: &Window) -> u32 {
        (SHELL_HEIGHT * window.scale_factor()).round() as u32
    }

    fn rect(top: u32, width: u32, height: u32) -> Rect {
        Rect {
            position: PhysicalPosition::new(0, top).into(),
            size: PhysicalSize::new(width, height).into(),
        }
    }
}
