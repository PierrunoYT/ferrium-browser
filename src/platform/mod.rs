// Copyright (C) 2026 PierrunoYT
// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission under GPLv3 section 7: see LICENSE-EXCEPTION.md.

//! What differs between Windows (WebView2), macOS (WKWebView) and Linux (WebKitGTK). Each system has
//! a module with the same items: `Host`, `attach_tab` and `show_error`.

#[cfg(target_os = "linux")]
mod linux;
#[cfg(target_os = "macos")]
mod macos;
#[cfg(windows)]
mod requests;
#[cfg(not(windows))]
mod rules;
#[cfg(not(target_os = "macos"))]
mod shortcuts;
#[cfg(windows)]
mod windows;

#[cfg(target_os = "linux")]
pub use linux::*;
#[cfg(target_os = "macos")]
pub use macos::*;
#[cfg(windows)]
pub use requests::{
    Filter, PreparedList, apply_filter, blocked_requests, curl, engine, install_list, prepare_list,
    reload_without_cache,
};
#[cfg(not(windows))]
pub use rules::{Filter, PreparedList, curl, engine, prepare_list};
#[cfg(windows)]
pub use windows::*;

#[cfg(not(target_os = "linux"))]
pub use bounds::layout;

/// Where Ferrium keeps its own files, such as the open tabs.
#[cfg(not(target_os = "macos"))]
pub use data_dir as profile_dir;

/// What a tab shows in place of a page that failed. WebView2 has its own.
#[cfg(not(windows))]
fn error_page(host: &str, reason: &str) -> String {
    let escape = |text: &str| text.replace('&', "&amp;").replace('<', "&lt;");
    include_str!("error.html").replace("{host}", &escape(host)).replace("{reason}", &escape(reason))
}

/// Deletes the cookies, other data and cache of all websites.
#[cfg(not(windows))]
pub fn clear_site_data(tab: &wry::WebView) -> wry::Result<()> {
    tab.clear_all_browsing_data()
}

/// Places the webviews by coordinates. On Linux, GTK containers do this.
#[cfg(not(target_os = "linux"))]
mod bounds {
    use tao::{
        dpi::{PhysicalPosition, PhysicalSize},
        window::Window,
    };
    use wry::{Rect, WebView};

    use crate::SHELL_HEIGHT;

    /// `toolbar` is what the page leaves free at the top, or `None` if the toolbar is hidden. `shell_height`
    /// also has what covers the page.
    pub fn layout(
        window: &Window,
        shell: &WebView,
        page: &WebView,
        toolbar: Option<f64>,
        shell_height: Option<f64>,
    ) -> wry::Result<()> {
        let size = window.inner_size();
        let height = shell_height.map_or(size.height, |height| physical(window, height));
        shell.set_bounds(rect(0, size.width, height.min(size.height)))?;
        page.set_bounds(page_bounds(window, toolbar))
    }

    pub fn shell_bounds(window: &Window) -> Rect {
        rect(0, window.inner_size().width, physical(window, SHELL_HEIGHT))
    }

    pub fn page_bounds(window: &Window, toolbar: Option<f64>) -> Rect {
        let size = window.inner_size();
        let top = toolbar.map_or(0, |height| physical(window, height));
        rect(top, size.width, size.height.saturating_sub(top))
    }

    fn physical(window: &Window, height: f64) -> u32 {
        (height * window.scale_factor()).round() as u32
    }

    fn rect(top: u32, width: u32, height: u32) -> Rect {
        Rect {
            position: PhysicalPosition::new(0, top).into(),
            size: PhysicalSize::new(width, height).into(),
        }
    }
}
