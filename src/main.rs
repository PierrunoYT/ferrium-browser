// Copyright (C) 2026 PierrunoYT
// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission under GPLv3 section 7: see LICENSE-EXCEPTION.md.

#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

#[cfg(not(windows))]
compile_error!("Ferrium currently supports Windows only");

mod address;
mod native;

use std::{cell::Cell, env, path::PathBuf, rc::Rc};

use serde::{Deserialize, Serialize};
use tao::{
    dpi::{LogicalSize, PhysicalPosition, PhysicalSize},
    event::{Event, WindowEvent},
    event_loop::{ControlFlow, EventLoop, EventLoopBuilder, EventLoopProxy},
    platform::windows::{IconExtWindows, WindowBuilderExtWindows},
    window::{Fullscreen, Icon, Window, WindowBuilder},
};
use webview2_com::Microsoft::Web::WebView2::Win32::{
    ICoreWebView2Deferral, ICoreWebView2NewWindowRequestedEventArgs,
};
use wry::{
    PageLoadEvent, Rect, WebContext, WebView, WebViewBuilder, WebViewBuilderExtWindows,
    WebViewExtWindows,
};

const HOME: &str = "https://duckduckgo.com/";
/// Height of the tab strip and toolbar in logical pixels; must match `body` in `shell.html`.
const SHELL_HEIGHT: f64 = 82.0;
/// Replaces wry's defaults, which turn off SmartScreen and let every page autoplay sound.
const BROWSER_ARGS: &str = "--disable-features=msWebOOUI,msPdfOOUI";

/// Resource number that `winresource` gives the icon embedded by `build.rs`.
const ICON_RESOURCE: u16 = 1;

type TabId = u32;

/// Something the user asked for, from the shell page or a keyboard shortcut.
#[derive(Debug, PartialEq, Deserialize)]
#[serde(tag = "type", content = "value", rename_all = "camelCase")]
enum Command {
    /// The shell page has loaded and can be rendered.
    Ready,
    NewTab,
    SelectTab(TabId),
    SelectTabAt(usize),
    SelectLastTab,
    NextTab,
    PreviousTab,
    CloseTab(TabId),
    CloseActiveTab,
    Navigate(String),
    Back,
    Forward,
    Reload,
    Stop,
    FocusAddress,
    ToggleFullscreen,
}

enum UserEvent {
    Command(Command),
    /// The URL or history of a tab changed.
    Changed(TabId),
    Title(TabId, String),
    Loading(TabId, bool),
    Fullscreen(TabId, bool),
    Closed(TabId),
    NewWindow {
        args: ICoreWebView2NewWindowRequestedEventArgs,
        deferral: ICoreWebView2Deferral,
    },
}

struct Tab {
    id: TabId,
    webview: WebView,
    title: String,
    loading: bool,
}

#[derive(Serialize)]
struct ShellState<'a> {
    tabs: Vec<ShellTab<'a>>,
    active: TabId,
    url: String,
    can_go_back: bool,
    can_go_forward: bool,
}

#[derive(Serialize)]
struct ShellTab<'a> {
    id: TabId,
    title: &'a str,
    loading: bool,
}

struct App {
    // Webviews are declared before the window so they are dropped first.
    tabs: Vec<Tab>,
    shell: WebView,
    window: Window,
    active: usize,
    next_id: TabId,
    fullscreen: bool,
    shell_focused: Rc<Cell<bool>>,
    proxy: EventLoopProxy<UserEvent>,
}

impl App {
    fn new(event_loop: &EventLoop<UserEvent>) -> Result<Self, Box<dyn std::error::Error>> {
        let scale = event_loop.primary_monitor().map_or(1.0, |monitor| monitor.scale_factor());
        let icon = |size: f64| {
            Icon::from_resource(ICON_RESOURCE, Some(LogicalSize::new(size, size).to_physical(scale)))
        };
        let window = WindowBuilder::new()
            .with_title("Ferrium")
            .with_window_icon(Some(icon(16.0)?))
            .with_taskbar_icon(Some(icon(32.0)?))
            .with_inner_size(LogicalSize::new(1280.0, 800.0))
            .with_min_inner_size(LogicalSize::new(480.0, 320.0))
            .build(event_loop)?;
        let proxy = event_loop.create_proxy();
        let shell_focused = Rc::new(Cell::new(false));

        let data_dir = env::var_os("LOCALAPPDATA").ok_or("LOCALAPPDATA is not set")?;
        let mut context = WebContext::new(Some(PathBuf::from(data_dir).join("Ferrium")));
        let commands = proxy.clone();
        let shell = WebViewBuilder::new_with_web_context(&mut context)
            .with_additional_browser_args(BROWSER_ARGS)
            .with_browser_accelerator_keys(false)
            .with_devtools(false)
            .with_bounds(shell_bounds(&window))
            .with_html(include_str!("shell.html"))
            // The shell controls the browser, so nothing dropped on it may replace it.
            .with_navigation_handler(|url| url == "about:blank" || url.starts_with("data:text/html"))
            .with_ipc_handler(move |request| {
                if let Ok(command) = serde_json::from_str(request.body()) {
                    let _ = commands.send_event(UserEvent::Command(command));
                }
            })
            .build_as_child(&window)?;
        native::attach_input(&shell.controller(), &proxy, &shell_focused, true)?;

        let mut app = Self {
            tabs: Vec::new(),
            shell,
            window,
            active: 0,
            next_id: 0,
            fullscreen: false,
            shell_focused,
            proxy,
        };
        let urls: Vec<String> = env::args().skip(1).filter_map(|arg| address::resolve(&arg)).collect();
        for url in &urls {
            app.open_tab(Some(url))?;
        }
        if urls.is_empty() {
            app.open_tab(Some(HOME))?;
            app.focus_address()?;
        }
        Ok(app)
    }

    /// Opens a tab and switches to it. Without a URL nothing is loaded, as a popup requires.
    fn open_tab(&mut self, url: Option<&str>) -> wry::Result<&Tab> {
        let id = self.next_id;
        self.next_id += 1;

        let (titles, starts, loads) = (self.proxy.clone(), self.proxy.clone(), self.proxy.clone());
        let mut builder = WebViewBuilder::new()
            // Sharing the environment shares the cookies and lets popups reach their opener.
            .with_environment(self.shell.environment())
            .with_bounds(self.page_bounds())
            .with_devtools(true)
            .with_hotkeys_zoom(true)
            .with_back_forward_navigation_gestures(true)
            .with_document_title_changed_handler(move |title| {
                let _ = titles.send_event(UserEvent::Title(id, title));
            })
            .with_navigation_handler(move |_| {
                let _ = starts.send_event(UserEvent::Loading(id, true));
                true
            })
            .with_on_page_load_handler(move |event, _| {
                if matches!(event, PageLoadEvent::Finished) {
                    let _ = loads.send_event(UserEvent::Loading(id, false));
                }
            });
        if let Some(url) = url {
            builder = builder.with_url(url);
        }
        let webview = builder.build_as_child(&self.window)?;
        native::attach_input(&webview.controller(), &self.proxy, &self.shell_focused, false)?;
        native::attach_tab(&webview.webview(), id, &self.proxy)?;

        self.tabs.push(Tab { id, webview, title: String::new(), loading: url.is_some() });
        self.select(self.tabs.len() - 1)?;
        Ok(&self.tabs[self.active])
    }

    fn select(&mut self, index: usize) -> wry::Result<()> {
        if index >= self.tabs.len() {
            return Ok(());
        }
        self.active = index;
        self.fullscreen = false;
        self.apply_fullscreen()?;
        // Show the new page before hiding the old one so the window never flashes empty.
        self.tabs[index].webview.set_visible(true)?;
        for (i, tab) in self.tabs.iter().enumerate() {
            if i != index {
                tab.webview.set_visible(false)?;
            }
        }
        self.focus_page()?;
        self.render()
    }

    /// Closes a tab. Returns `false` once none are left.
    fn close(&mut self, index: usize) -> wry::Result<bool> {
        self.tabs.remove(index);
        if self.tabs.is_empty() {
            return Ok(false);
        }
        if index == self.active {
            self.select(index.min(self.tabs.len() - 1))?;
        } else {
            if index < self.active {
                self.active -= 1;
            }
            self.render()?;
        }
        Ok(true)
    }

    fn position(&self, id: TabId) -> Option<usize> {
        self.tabs.iter().position(|tab| tab.id == id)
    }

    /// Handles an event. Returns `false` when the browser should exit.
    fn handle(&mut self, event: UserEvent) -> wry::Result<bool> {
        match event {
            UserEvent::Command(command) => return self.run(command),
            UserEvent::Changed(id) => {
                if self.tabs[self.active].id == id {
                    self.render()?;
                }
            }
            UserEvent::Title(id, title) => {
                if let Some(index) = self.position(id) {
                    self.tabs[index].title = title;
                    self.render()?;
                }
            }
            UserEvent::Loading(id, loading) => {
                if let Some(index) = self.position(id) {
                    self.tabs[index].loading = loading;
                    self.render()?;
                }
            }
            UserEvent::Fullscreen(id, fullscreen) => {
                if self.tabs[self.active].id == id {
                    self.fullscreen = fullscreen;
                    self.apply_fullscreen()?;
                }
            }
            UserEvent::Closed(id) => {
                if let Some(index) = self.position(id) {
                    return self.close(index);
                }
            }
            UserEvent::NewWindow { args, deferral } => {
                // Always complete the deferral: the opening page is blocked until then.
                let opened = self
                    .open_tab(None)
                    .and_then(|tab| Ok(unsafe { args.SetNewWindow(&tab.webview.webview()) }?));
                unsafe { deferral.Complete() }?;
                opened?;
            }
        }
        Ok(true)
    }

    fn run(&mut self, command: Command) -> wry::Result<bool> {
        let count = self.tabs.len();
        let page = &self.tabs[self.active].webview;
        match command {
            Command::Ready => {
                self.render()?;
                if self.shell_focused.get() {
                    self.focus_address()?;
                }
            }
            Command::NewTab => {
                self.open_tab(Some(HOME))?;
                self.focus_address()?;
            }
            Command::SelectTab(id) => {
                if let Some(index) = self.position(id) {
                    self.select(index)?;
                }
            }
            Command::SelectTabAt(index) => self.select(index)?,
            Command::SelectLastTab => self.select(count - 1)?,
            Command::NextTab => self.select((self.active + 1) % count)?,
            Command::PreviousTab => self.select((self.active + count - 1) % count)?,
            Command::CloseTab(id) => {
                if let Some(index) = self.position(id) {
                    return self.close(index);
                }
            }
            Command::CloseActiveTab => return self.close(self.active),
            Command::Navigate(input) => {
                if let Some(url) = address::resolve(&input) {
                    page.load_url(&url)?;
                    self.focus_page()?;
                }
            }
            Command::Back => page.go_back()?,
            Command::Forward => page.go_forward()?,
            Command::Reload => page.reload()?,
            Command::Stop => unsafe { page.webview().Stop() }?,
            Command::FocusAddress => {
                if self.fullscreen {
                    self.fullscreen = false;
                    self.apply_fullscreen()?;
                }
                self.focus_address()?;
            }
            Command::ToggleFullscreen => {
                self.fullscreen = !self.fullscreen;
                self.apply_fullscreen()?;
            }
        }
        Ok(true)
    }

    fn focus_page(&self) -> wry::Result<()> {
        self.shell_focused.set(false);
        self.focus_webview(&self.tabs[self.active].webview)
    }

    fn focus_address(&self) -> wry::Result<()> {
        self.shell_focused.set(true);
        self.focus_webview(&self.shell)?;
        // The page may still be loading; it asks again through `Command::Ready`.
        self.shell.evaluate_script("window.focusAddress?.()")
    }

    fn focus_webview(&self, webview: &WebView) -> wry::Result<()> {
        // WebView2 refuses focus while minimized; it is restored when the window is activated.
        if self.window.is_minimized() { Ok(()) } else { webview.focus() }
    }

    fn page_bounds(&self) -> Rect {
        let size = self.window.inner_size();
        let top = if self.fullscreen { 0 } else { shell_height(&self.window) };
        Rect {
            position: PhysicalPosition::new(0, top).into(),
            size: PhysicalSize::new(size.width, size.height.saturating_sub(top)).into(),
        }
    }

    fn layout(&self) -> wry::Result<()> {
        if self.window.is_minimized() {
            return Ok(());
        }
        self.shell.set_bounds(shell_bounds(&self.window))?;
        self.tabs[self.active].webview.set_bounds(self.page_bounds())
    }

    fn apply_fullscreen(&self) -> wry::Result<()> {
        if self.window.fullscreen().is_some() != self.fullscreen {
            self.window.set_fullscreen(self.fullscreen.then_some(Fullscreen::Borderless(None)));
            self.shell.set_visible(!self.fullscreen)?;
        }
        self.layout()
    }

    fn render(&self) -> wry::Result<()> {
        let tab = &self.tabs[self.active];
        let title = if tab.title.is_empty() { "New tab" } else { &tab.title };
        self.window.set_title(&format!("{title} - Ferrium"));

        let state = ShellState {
            tabs: self
                .tabs
                .iter()
                .map(|tab| ShellTab { id: tab.id, title: &tab.title, loading: tab.loading })
                .collect(),
            active: tab.id,
            url: tab.webview.url()?,
            can_go_back: tab.webview.can_go_back()?,
            can_go_forward: tab.webview.can_go_forward()?,
        };
        let state = serde_json::to_string(&state).expect("shell state is serializable");
        self.shell.evaluate_script(&format!("window.render?.({state})"))
    }

    fn window_event(&mut self, event: WindowEvent) -> wry::Result<()> {
        match event {
            WindowEvent::Resized(_) => self.layout(),
            WindowEvent::Focused(true) if self.shell_focused.get() => {
                self.focus_webview(&self.shell)
            }
            WindowEvent::Focused(true) => self.focus_page(),
            // Keeps menus and autofill popups next to the page.
            WindowEvent::Moved(_) => {
                for webview in [&self.shell, &self.tabs[self.active].webview] {
                    unsafe { webview.controller().NotifyParentWindowPositionChanged() }?;
                }
                Ok(())
            }
            _ => Ok(()),
        }
    }
}

fn shell_height(window: &Window) -> u32 {
    (SHELL_HEIGHT * window.scale_factor()).round() as u32
}

fn shell_bounds(window: &Window) -> Rect {
    Rect {
        position: PhysicalPosition::new(0, 0).into(),
        size: PhysicalSize::new(window.inner_size().width, shell_height(window)).into(),
    }
}

fn main() {
    let event_loop = EventLoopBuilder::<UserEvent>::with_user_event().build();
    let mut app = match App::new(&event_loop) {
        Ok(app) => Some(app),
        Err(error) => {
            native::show_error(&format!(
                "Ferrium could not start.\n\n{error}\n\n\
                 It needs the Microsoft Edge WebView2 Runtime, which is included in Windows 11."
            ));
            return;
        }
    };

    event_loop.run(move |event, _, control_flow| {
        *control_flow = ControlFlow::Wait;
        let Some(browser) = &mut app else { return };
        let keep_running = match event {
            Event::WindowEvent { event: WindowEvent::CloseRequested, .. } => Ok(false),
            Event::WindowEvent { event, .. } => browser.window_event(event).map(|()| true),
            Event::UserEvent(event) => browser.handle(event),
            _ => Ok(true),
        };
        match keep_running {
            Ok(true) => {}
            Ok(false) => {
                // The event loop exits the process without dropping its state, and WebView2 needs
                // a clean shutdown to save cookies.
                app = None;
                *control_flow = ControlFlow::Exit;
            }
            Err(error) => eprintln!("ferrium: {error}"),
        }
    });
}
