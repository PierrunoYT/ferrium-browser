// Copyright (C) 2026 PierrunoYT
// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission under GPLv3 section 7: see LICENSE-EXCEPTION.md.

//! Blocks ads in WebView2, which has to ask about each request. Scripts that a site needs to work are
//! replaced with harmless ones.

use std::{
    cell::RefCell,
    collections::HashMap,
    env,
    os::windows::process::CommandExt,
    path::PathBuf,
    process::Command,
    rc::Rc,
};

use adblock::{Engine, lists::RuleTypes, request::Request};
use base64::{Engine as _, prelude::BASE64_STANDARD};
use tao::event_loop::EventLoopProxy;
use url::Url;
use webview2_com::{
    AddScriptToExecuteOnDocumentCreatedCompletedHandler, DOMContentLoadedEventHandler,
    ExecuteScriptCompletedHandler,
    Microsoft::Web::WebView2::Win32::*, NavigationCompletedEventHandler, NavigationStartingEventHandler,
    WebResourceRequestedEventHandler, take_pwstr,
};
use windows::{
    Win32::{System::Threading::CREATE_NO_WINDOW, UI::Shell::SHCreateMemStream},
    core::{HSTRING, Interface, PWSTR, w},
};

use crate::{
    UserEvent,
    blocker::{Blocker, ListText},
    engine::{self, hiding_css, quote},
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

pub fn prepare_list(lists: Vec<ListText>) -> PreparedList {
    engine::build(&lists, RuleTypes::All)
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

/// The ad blocker of a tab.
pub struct TabBlocker {
    blocker: Rc<Blocker>,
    scripts: Rc<RefCell<Scripts>>,
}

impl TabBlocker {
    /// Calls `load` when the scripts for the page at this address are in place. Without this, the first page
    /// of a tab misses them: WebView2 only adds scripts in time if the page gets a new process.
    pub fn prepare(
        &self,
        webview: &ICoreWebView2,
        url: &str,
        load: impl FnOnce() -> windows::core::Result<()> + 'static,
    ) -> windows::core::Result<()> {
        add_scripts(webview, &self.blocker, &self.scripts, url, url, load)
    }
}

pub fn attach(webview: &ICoreWebView2, blocker: &Rc<Blocker>) -> windows::core::Result<TabBlocker> {
    let mut token = 0;
    unsafe {
        // Never block the page itself, only what it loads.
        let page = Rc::new(RefCell::new(String::new()));
        let next_page = page.clone();
        let tab = TabBlocker { blocker: blocker.clone(), scripts: Rc::default() };
        let (scripts, scripting) = (tab.scripts.clone(), blocker.clone());
        webview.add_NavigationStarting(
            &NavigationStartingEventHandler::create(Box::new(move |webview, args| {
                let (Some(webview), Some(args)) = (webview, args) else { return Ok(()) };
                let mut url = PWSTR::null();
                args.Uri(&mut url)?;
                let url = without_fragment(take_pwstr(url));
                *next_page.borrow_mut() = url.clone();
                let host = host(&url).filter(|_| scripting.is_active_on(&url));
                remove_scripts(&webview, &scripts, host.as_deref())?;
                add_scripts(&webview, &scripting, &scripts, &url, &url, || Ok(()))
            })),
            &mut token,
        )?;
        let (frame_page, scripting) = (page.clone(), blocker.clone());
        let scripts = tab.scripts.clone();
        webview.add_FrameNavigationStarting(
            &NavigationStartingEventHandler::create(Box::new(move |webview, args| {
                let (Some(webview), Some(args)) = (webview, args) else { return Ok(()) };
                let mut url = PWSTR::null();
                args.Uri(&mut url)?;
                let page = frame_page.borrow().clone();
                add_scripts(&webview, &scripting, &scripts, &page, &take_pwstr(url), || Ok(()))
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
                let request = args.Request()?;
                let mut url = PWSTR::null();
                request.Uri(&mut url)?;
                let url = take_pwstr(url);
                let mut context = COREWEBVIEW2_WEB_RESOURCE_CONTEXT::default();
                args.ResourceContext(&mut context)?;
                if context == COREWEBVIEW2_WEB_RESOURCE_CONTEXT_DOCUMENT && url == *page.borrow() {
                    return Ok(());
                }
                let response = match judge(&requests, &source(&webview)?, &url, context) {
                    Verdict::Allow => return Ok(()),
                    Verdict::Block => {
                        environment.CreateWebResourceResponse(None, 403, w!("Blocked"), w!(""))?
                    }
                    Verdict::Replace { kind, content } => {
                        // Lets scripts read the answer to a request to another site.
                        let mut origin = PWSTR::null();
                        let origin = match request.Headers()?.GetHeader(w!("Origin"), &mut origin) {
                            Ok(()) => take_pwstr(origin),
                            Err(_) => "*".to_owned(),
                        };
                        let headers = HSTRING::from(format!(
                            "Content-Type: {kind}\r\nCache-Control: no-store\r\n\
                             Access-Control-Allow-Origin: {origin}\r\n\
                             Access-Control-Allow-Credentials: true"
                        ));
                        let stream = SHCreateMemStream(Some(&content));
                        environment.CreateWebResourceResponse(stream.as_ref(), 200, w!("OK"), &headers)?
                    }
                };
                args.SetResponse(&response)
            })),
            &mut token,
        )?;

        // Once the page has elements, hides those that the lists name for every site.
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
        )?;
        Ok(tab)
    }
}

/// The scripts that WebView2 runs in the page and its frames, before their own ones.
#[derive(Default)]
struct Scripts {
    by_host: HashMap<String, Script>,
    last_number: u32,
}

struct Script {
    /// Tells it apart from an earlier one for the same host, which WebView2 may confirm later.
    number: u32,
    /// Missing until WebView2 has added it.
    id: Option<String>,
}

/// Removes the scripts for all other hosts.
fn remove_scripts(
    webview: &ICoreWebView2,
    scripts: &RefCell<Scripts>,
    keep: Option<&str>,
) -> windows::core::Result<()> {
    let removed: Vec<Script> = {
        let mut scripts = scripts.borrow_mut();
        scripts.by_host.extract_if(|host, _| Some(&**host) != keep).map(|(_, script)| script).collect()
    };
    for id in removed.into_iter().filter_map(|script| script.id) {
        unsafe { webview.RemoveScriptToExecuteOnDocumentCreated(&HSTRING::from(id)) }?;
    }
    Ok(())
}

fn host(url: &str) -> Option<String> {
    Some(Url::parse(url).ok()?.host_str()?.to_owned())
}

/// Adds the script for the page or frame at this address. Then calls `next`, right away if there is nothing
/// to add.
fn add_scripts(
    webview: &ICoreWebView2,
    blocker: &Blocker,
    scripts: &Rc<RefCell<Scripts>>,
    page: &str,
    url: &str,
    next: impl FnOnce() -> windows::core::Result<()> + 'static,
) -> windows::core::Result<()> {
    let host = host(url).filter(|host| {
        blocker.is_active_on(page) && !scripts.borrow().by_host.contains_key(host)
    });
    let Some(host) = host else { return next() };
    let script = blocker.filter.borrow().as_ref().map(|engine| engine::page_script(engine, url, &host));
    let Some(script) = script else { return next() };
    let number = {
        let mut scripts = scripts.borrow_mut();
        scripts.last_number += 1;
        let number = scripts.last_number;
        scripts.by_host.insert(host.clone(), Script { number, id: None });
        number
    };
    let (scripts, target) = (scripts.clone(), webview.clone());
    let added = AddScriptToExecuteOnDocumentCreatedCompletedHandler::create(Box::new(move |result, id| {
        if result.is_ok() {
            match scripts.borrow_mut().by_host.get_mut(&host) {
                Some(script) if script.number == number => script.id = Some(id),
                // The tab has gone on to another site.
                _ => unsafe { target.RemoveScriptToExecuteOnDocumentCreated(&HSTRING::from(id)) }?,
            }
        }
        // Even without its scripts, the page must load.
        next()
    }));
    unsafe { webview.AddScriptToExecuteOnDocumentCreated(&HSTRING::from(script), &added) }
}

#[derive(Debug, PartialEq)]
enum Verdict {
    Allow,
    Block,
    /// Answers with this instead of asking the server.
    Replace { kind: String, content: Vec<u8> },
}

fn judge(
    blocker: &Blocker,
    page: &str,
    url: &str,
    context: COREWEBVIEW2_WEB_RESOURCE_CONTEXT,
) -> Verdict {
    let filter = blocker.filter.borrow();
    let Some(engine) = &*filter else { return Verdict::Allow };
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
    if !blocker.is_active_on(page) {
        return Verdict::Allow;
    }
    let Ok(request) = Request::new(url, page, kind, "") else { return Verdict::Allow };
    let result = engine.check_network_request(&request);
    if !result.should_block() {
        return Verdict::Allow;
    }
    result.redirect.and_then(|address| read_data(&address)).unwrap_or(Verdict::Block)
}

/// Reads the `data:` address of a resource.
fn read_data(address: &str) -> Option<Verdict> {
    let (kind, content) = address.strip_prefix("data:")?.split_once(";base64,")?;
    Some(Verdict::Replace { kind: kind.to_owned(), content: BASE64_STANDARD.decode(content).ok()? })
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
    let css = hiding_css(selectors);
    if css.is_empty() {
        return Ok(());
    }
    let css = quote(&css);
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
        let judge = |page, url| judge(&blocker, page, url, script);
        assert_eq!(judge(page, "https://ads.test/a.js"), Verdict::Allow);

        let list = "||ads.test^$third-party\n@@||ads.test/fine.js\n||ads.test/lib.js$script,redirect=noop.js";
        *blocker.filter.borrow_mut() = Some(prepare_list(vec![(list.into(), false)]));
        assert_eq!(judge(page, "https://ads.test/a.js"), Verdict::Block);
        assert_eq!(judge(page, "https://ads.test/fine.js"), Verdict::Allow);
        assert_eq!(judge(page, "https://news.test/a.js"), Verdict::Allow);
        assert_eq!(judge("https://ads.test/", "https://ads.test/a.js"), Verdict::Allow);
        let replaced = judge(page, "https://ads.test/lib.js");
        assert!(
            matches!(&replaced, Verdict::Replace { kind, content }
                if kind == "application/javascript" && !content.is_empty()),
            "{replaced:?}"
        );

        blocker.allow(page).unwrap();
        assert_eq!(judge(page, "https://ads.test/a.js"), Verdict::Allow);
        std::fs::remove_dir_all(folder).unwrap();
    }
}
