// Copyright (C) 2026 PierrunoYT
// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission under GPLv3 section 7: see LICENSE-EXCEPTION.md.

//! Blocks ads in WebView2, which has to ask about each request.

use std::{
    cell::RefCell,
    env,
    os::windows::process::CommandExt,
    path::PathBuf,
    process::Command,
    rc::Rc,
};

use adblock::{Engine, request::Request};
use tao::event_loop::EventLoopProxy;
use webview2_com::{
    ContentLoadingEventHandler, DOMContentLoadedEventHandler, ExecuteScriptCompletedHandler,
    Microsoft::Web::WebView2::Win32::*, NavigationCompletedEventHandler, NavigationStartingEventHandler,
    WebResourceRequestedEventHandler, take_pwstr,
};
use windows::{
    Win32::System::Threading::CREATE_NO_WINDOW,
    core::{HSTRING, Interface, PWSTR, w},
};

use crate::{
    UserEvent,
    blocker::{Blocker, parse_list},
};

pub type Filter = Engine;
pub type PreparedList = Engine;

/// The names of all classes and ids in the page. The website may give wrong ones, so only use them to look
/// up what to hide.
const NAMES_SCRIPT: &str = "(() => {
    const classes = new Set, ids = new Set;
    for (const element of document.querySelectorAll('[class], [id]')) {
        element.classList.forEach(name => classes.add(name));
        if (typeof element.id === 'string' && element.id) ids.add(element.id);
    }
    return [[...classes], [...ids]];
})()";

pub fn prepare_list(list: String) -> PreparedList {
    Engine::new_with_filter_set(parse_list(list, false))
}

pub fn install_list(blocker: &Rc<Blocker>, list: PreparedList, _proxy: &EventLoopProxy<UserEvent>) {
    *blocker.filter.borrow_mut() = Some(list);
}

/// Windows has had `curl` since version 1803. The full path keeps other programs of that name out.
pub fn curl() -> Command {
    let windows = env::var_os("SystemRoot").map_or_else(|| r"C:\Windows".into(), PathBuf::from);
    let mut command = Command::new(windows.join(r"System32\curl.exe"));
    command.creation_flags(CREATE_NO_WINDOW.0);
    command
}

pub fn attach(webview: &ICoreWebView2, blocker: &Rc<Blocker>) -> windows::core::Result<()> {
    let mut token = 0;
    unsafe {
        // Never block the page itself, only what it loads.
        let page = Rc::new(RefCell::new(String::new()));
        let next_page = page.clone();
        webview.add_NavigationStarting(
            &NavigationStartingEventHandler::create(Box::new(move |_, args| {
                let Some(args) = args else { return Ok(()) };
                let mut url = PWSTR::null();
                args.Uri(&mut url)?;
                *next_page.borrow_mut() = without_fragment(take_pwstr(url));
                Ok(())
            })),
            &mut token,
        )?;

        let environment = webview.cast::<ICoreWebView2_2>()?.Environment()?;
        let all = COREWEBVIEW2_WEB_RESOURCE_CONTEXT_ALL;
        match webview.cast::<ICoreWebView2_22>() {
            // Includes frames from other sites and workers.
            Ok(webview) => webview.AddWebResourceRequestedFilterWithRequestSourceKinds(
                w!("*"),
                all,
                COREWEBVIEW2_WEB_RESOURCE_REQUEST_SOURCE_KINDS_ALL,
            )?,
            Err(_) => webview.AddWebResourceRequestedFilter(w!("*"), all)?,
        }
        let requests = blocker.clone();
        webview.add_WebResourceRequested(
            &WebResourceRequestedEventHandler::create(Box::new(move |webview, args| {
                let (Some(webview), Some(args)) = (webview, args) else { return Ok(()) };
                let mut url = PWSTR::null();
                args.Request()?.Uri(&mut url)?;
                let url = take_pwstr(url);
                let mut context = COREWEBVIEW2_WEB_RESOURCE_CONTEXT::default();
                args.ResourceContext(&mut context)?;
                if context == COREWEBVIEW2_WEB_RESOURCE_CONTEXT_DOCUMENT && url == *page.borrow() {
                    return Ok(());
                }
                if blocks(&requests, &source(&webview)?, &url, context) {
                    let response =
                        environment.CreateWebResourceResponse(None, 403, w!("Blocked"), w!(""))?;
                    args.SetResponse(&response)?;
                }
                Ok(())
            })),
            &mut token,
        )?;

        // Hides what remains of the ads: first what the list names for this site, and once the page has
        // elements, those that the list names for every site.
        let hiding = blocker.clone();
        webview.add_ContentLoading(
            &ContentLoadingEventHandler::create(Box::new(move |webview, _| {
                webview.map_or(Ok(()), |webview| hide_for_site(&webview, &hiding))
            })),
            &mut token,
        )?;
        let hiding = blocker.clone();
        webview.cast::<ICoreWebView2_2>()?.add_DOMContentLoaded(
            &DOMContentLoadedEventHandler::create(Box::new(move |webview, _| {
                webview.map_or(Ok(()), |webview| hide_by_name(webview, hiding.clone()))
            })),
            &mut token,
        )?;
        let hiding = blocker.clone();
        webview.add_NavigationCompleted(
            &NavigationCompletedEventHandler::create(Box::new(move |webview, _| {
                webview.map_or(Ok(()), |webview| hide_by_name(webview, hiding.clone()))
            })),
            &mut token,
        )
    }
}

fn blocks(
    blocker: &Blocker,
    page: &str,
    url: &str,
    context: COREWEBVIEW2_WEB_RESOURCE_CONTEXT,
) -> bool {
    let filter = blocker.filter.borrow();
    let Some(engine) = &*filter else { return false };
    let kind = match context {
        COREWEBVIEW2_WEB_RESOURCE_CONTEXT_DOCUMENT => "subdocument",
        COREWEBVIEW2_WEB_RESOURCE_CONTEXT_STYLESHEET => "stylesheet",
        COREWEBVIEW2_WEB_RESOURCE_CONTEXT_IMAGE => "image",
        COREWEBVIEW2_WEB_RESOURCE_CONTEXT_MEDIA => "media",
        COREWEBVIEW2_WEB_RESOURCE_CONTEXT_FONT => "font",
        COREWEBVIEW2_WEB_RESOURCE_CONTEXT_SCRIPT => "script",
        COREWEBVIEW2_WEB_RESOURCE_CONTEXT_XML_HTTP_REQUEST
        | COREWEBVIEW2_WEB_RESOURCE_CONTEXT_FETCH => "xmlhttprequest",
        COREWEBVIEW2_WEB_RESOURCE_CONTEXT_PING => "ping",
        COREWEBVIEW2_WEB_RESOURCE_CONTEXT_WEBSOCKET => "websocket",
        _ => "other",
    };
    blocker.is_active_on(page)
        && Request::new(url, page, kind, "")
            .is_ok_and(|request| engine.check_network_request(&request).should_block())
}

fn hide_for_site(webview: &ICoreWebView2, blocker: &Blocker) -> windows::core::Result<()> {
    let page = source(webview)?;
    // Does not hold on to the filter while it calls WebView2, which may handle other events meanwhile.
    let selectors = match &*blocker.filter.borrow() {
        Some(engine) if blocker.is_active_on(&page) => engine.url_cosmetic_resources(&page).hide_selectors,
        _ => return Ok(()),
    };
    hide(webview, selectors)
}

fn hide_by_name(webview: ICoreWebView2, blocker: Rc<Blocker>) -> windows::core::Result<()> {
    if !blocker.is_active_on(&source(&webview)?) {
        return Ok(());
    }
    let target = webview.clone();
    let hide_names = ExecuteScriptCompletedHandler::create(Box::new(move |result, names| {
        result?;
        // The page may be another one by now.
        let page = source(&target)?;
        let Ok((classes, ids)) = serde_json::from_str::<(Vec<String>, Vec<String>)>(&names) else {
            return Ok(());
        };
        let selectors = {
            let filter = blocker.filter.borrow();
            let (Some(engine), true) = (&*filter, blocker.is_active_on(&page)) else { return Ok(()) };
            let site = engine.url_cosmetic_resources(&page);
            if site.generichide {
                return Ok(());
            }
            engine.hidden_class_id_selectors(classes, ids, &site.exceptions)
        };
        hide(&target, selectors)
    }));
    unsafe { webview.ExecuteScript(&HSTRING::from(NAMES_SCRIPT), &hide_names) }
}

fn hide(
    webview: &ICoreWebView2,
    selectors: impl IntoIterator<Item = String>,
) -> windows::core::Result<()> {
    // One rule each, as an invalid selector spoils its whole rule.
    let css: String = selectors
        .into_iter()
        .map(|selector| format!("{selector} {{ display: none !important; }}\n"))
        .collect();
    if css.is_empty() {
        return Ok(());
    }
    let css = serde_json::to_string(&css).expect("text is serializable");
    let script = format!(
        "(css => {{
            const sheet = new CSSStyleSheet;
            sheet.replaceSync(css);
            document.adoptedStyleSheets = [...document.adoptedStyleSheets, sheet];
        }})({css})"
    );
    let ignore = ExecuteScriptCompletedHandler::create(Box::new(|_, _| Ok(())));
    unsafe { webview.ExecuteScript(&HSTRING::from(script), &ignore) }
}

fn source(webview: &ICoreWebView2) -> windows::core::Result<String> {
    let mut url = PWSTR::null();
    unsafe { webview.Source(&mut url) }?;
    Ok(take_pwstr(url))
}

fn without_fragment(mut url: String) -> String {
    if let Some(index) = url.find('#') {
        url.truncate(index);
    }
    url
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn blocks_what_the_list_names_unless_the_site_is_allowed() {
        let folder = env::temp_dir().join(format!("ferrium-requests-{}", std::process::id()));
        let blocker = Blocker::open(&folder);
        let script = COREWEBVIEW2_WEB_RESOURCE_CONTEXT_SCRIPT;
        let page = "https://news.test/";
        assert!(!blocks(&blocker, page, "https://ads.test/a.js", script));

        let list = "[Adblock Plus 2.0]\n||ads.test^$third-party\n@@||ads.test/fine.js";
        *blocker.filter.borrow_mut() = Some(prepare_list(list.into()));
        assert!(blocks(&blocker, page, "https://ads.test/a.js", script));
        assert!(!blocks(&blocker, page, "https://ads.test/fine.js", script));
        assert!(!blocks(&blocker, page, "https://news.test/a.js", script));
        assert!(!blocks(&blocker, "https://ads.test/", "https://ads.test/a.js", script));

        blocker.allow(page).unwrap();
        assert!(!blocks(&blocker, page, "https://ads.test/a.js", script));
        std::fs::remove_dir_all(folder).unwrap();
    }
}
