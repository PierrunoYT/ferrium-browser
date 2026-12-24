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
use serde_json::{Value, json};
use tao::event_loop::EventLoopProxy;
use url::Url;
use webview2_com::{
    AddScriptToExecuteOnDocumentCreatedCompletedHandler, CallDevToolsProtocolMethodCompletedHandler,
    DOMContentLoadedEventHandler, Microsoft::Web::WebView2::Win32::*, NavigationStartingEventHandler,
    WebResourceRequestedEventHandler, take_pwstr,
};
use windows::{
    Win32::{System::Threading::CREATE_NO_WINDOW, UI::Shell::SHCreateMemStream},
    core::{HSTRING, Interface, PCWSTR, PWSTR, w},
};

use crate::{
    UserEvent,
    blocker::{Blocker, ListText},
    engine,
};

pub type Filter = Engine;
pub type PreparedList = Engine;

/// Makes an object whose `next` hides what matches the given selectors, and then waits for new classes and
/// ids in the page. The website may give wrong ones, so only use them to look up what to hide.
const WATCHER: &str = include_str!("../watcher.js");
/// Shown in place of a page that the lists block. It has the address of that page, so the shield allows it.
const BLOCKED_PAGE: &str = include_str!("../blocked.html");

pub fn prepare_list(lists: Vec<ListText>) -> PreparedList {
    engine::build(&lists, RuleTypes::All)
}

pub fn install_list(blocker: &Rc<Blocker>, list: PreparedList, _proxy: &EventLoopProxy<UserEvent>) {
    *blocker.filter.borrow_mut() = Some(list);
}

pub fn engine(filter: &Filter) -> &Engine {
    filter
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
                let is_page = context == COREWEBVIEW2_WEB_RESOURCE_CONTEXT_DOCUMENT && url == *page.borrow();
                let verdict = if is_page {
                    judge(&requests, &url, &url, "document")
                } else {
                    judge(&requests, &source(&webview)?, &url, kind(context))
                };
                let response = match verdict {
                    Verdict::Allow => return Ok(()),
                    Verdict::Block if is_page => {
                        let stream = SHCreateMemStream(Some(BLOCKED_PAGE.as_bytes()));
                        let headers = w!("Content-Type: text/html; charset=utf-8\r\nCache-Control: no-store");
                        environment.CreateWebResourceResponse(stream.as_ref(), 403, w!("Blocked"), headers)?
                    }
                    Verdict::Redirect(url) => {
                        let mut method = PWSTR::null();
                        request.Method(&mut method)?;
                        // Others may carry data, which the server expects at the original address.
                        if take_pwstr(method) != "GET" {
                            return Ok(());
                        }
                        let headers = format!(
                            "Location: {url}\r\nCache-Control: no-store\r\n{}",
                            access_headers(&request)?
                        );
                        let headers = HSTRING::from(headers);
                        environment.CreateWebResourceResponse(None, 307, w!("Redirect"), &headers)?
                    }
                    Verdict::Block => {
                        environment.CreateWebResourceResponse(None, 403, w!("Blocked"), w!(""))?
                    }
                    Verdict::Replace { kind, content } => {
                        let headers = HSTRING::from(format!(
                            "Content-Type: {kind}\r\nCache-Control: no-store\r\n{}",
                            access_headers(&request)?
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
                webview.map_or(Ok(()), |webview| watch_names(webview, hiding.clone()))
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
    /// Loads this address, which lacks the parameters that only serve tracking.
    Redirect(String),
}

/// Lets scripts read the answer to a request to another site.
fn access_headers(request: &ICoreWebView2WebResourceRequest) -> windows::core::Result<String> {
    let mut origin = PWSTR::null();
    let origin = match unsafe { request.Headers()?.GetHeader(w!("Origin"), &mut origin) } {
        Ok(()) => take_pwstr(origin),
        Err(_) => "*".to_owned(),
    };
    Ok(format!("Access-Control-Allow-Origin: {origin}\r\nAccess-Control-Allow-Credentials: true"))
}

/// What the filter lists call a kind of request.
fn kind(context: COREWEBVIEW2_WEB_RESOURCE_CONTEXT) -> &'static str {
    match context {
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
    }
}

fn judge(blocker: &Blocker, page: &str, url: &str, kind: &str) -> Verdict {
    let filter = blocker.filter.borrow();
    let Some(engine) = &*filter else { return Verdict::Allow };
    if !blocker.is_active_on(page) {
        return Verdict::Allow;
    }
    let Ok(request) = Request::new(url, page, kind, "") else { return Verdict::Allow };
    let result = engine.check_network_request(&request);
    if !result.should_block() {
        return result.rewritten_url.map_or(Verdict::Allow, Verdict::Redirect);
    }
    result.redirect.and_then(|address| read_data(&address)).unwrap_or(Verdict::Block)
}

/// Reads the `data:` address of a resource.
fn read_data(address: &str) -> Option<Verdict> {
    let (kind, content) = address.strip_prefix("data:")?.split_once(";base64,")?;
    Some(Verdict::Replace { kind: kind.to_owned(), content: BASE64_STANDARD.decode(content).ok()? })
}

/// Hides elements by their class or id for as long as the page is open.
fn watch_names(webview: ICoreWebView2, blocker: Rc<Blocker>) -> windows::core::Result<()> {
    if !blocker.is_active_on(&source(&webview)?) {
        return Ok(());
    }
    let target = webview.clone();
    call_devtools(&webview, w!("Runtime.evaluate"), json!({ "expression": WATCHER }), move |answer| {
        let Some(watcher) = answer["result"]["objectId"].as_str() else { return Ok(()) };
        next_names(target, blocker, watcher.to_owned(), Vec::new())
    })
}

/// Hides what matches the selectors, and then what else turns up. The page cannot call Ferrium: this asks
/// it, and the answer arrives when there is something new. After the page is gone, the call fails.
fn next_names(
    webview: ICoreWebView2,
    blocker: Rc<Blocker>,
    watcher: String,
    selectors: Vec<String>,
) -> windows::core::Result<()> {
    let parameters = json!({
        "objectId": watcher,
        "functionDeclaration": "function(selectors) { return this.next(selectors); }",
        "arguments": [{ "value": selectors }],
        "awaitPromise": true,
        "returnByValue": true,
    });
    let target = webview.clone();
    call_devtools(&webview, w!("Runtime.callFunctionOn"), parameters, move |mut answer| {
        let names = serde_json::from_value(answer["result"]["value"].take());
        let Ok((classes, ids)): Result<(Vec<String>, Vec<String>), _> = names else { return Ok(()) };
        let page = source(&target)?;
        let selectors = {
            let filter = blocker.filter.borrow();
            let (Some(engine), true) = (&*filter, blocker.is_active_on(&page)) else { return Ok(()) };
            let site = engine.url_cosmetic_resources(&page);
            if site.generichide {
                return Ok(());
            }
            engine.hidden_class_id_selectors(classes, ids, &site.exceptions)
        };
        next_names(target, blocker, watcher, selectors)
    })
}

/// Calls a method of the DevTools protocol. `done` does not run if that fails.
fn call_devtools(
    webview: &ICoreWebView2,
    method: PCWSTR,
    parameters: Value,
    done: impl FnOnce(Value) -> windows::core::Result<()> + 'static,
) -> windows::core::Result<()> {
    let completed = CallDevToolsProtocolMethodCompletedHandler::create(Box::new(move |result, answer| {
        match (result, serde_json::from_str(&answer)) {
            (Ok(()), Ok(answer)) => done(answer),
            _ => Ok(()),
        }
    }));
    let parameters = HSTRING::from(parameters.to_string());
    unsafe { webview.CallDevToolsProtocolMethod(method, &parameters, &completed) }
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
        let page = "https://news.test/";
        let judge = |page, url| judge(&blocker, page, url, "script");
        assert_eq!(judge(page, "https://ads.test/a.js"), Verdict::Allow);

        let list = "||ads.test^$third-party\n@@||ads.test/fine.js\n||ads.test/lib.js$script,redirect=noop.js\n\
                    ||bad.test^$document\n*$popup,domain=news.test,to=popads.test\n\
                    ||shop.test^$removeparam=utm";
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

        let open = |url| super::judge(&blocker, url, url, "document");
        assert_eq!(open("https://bad.test/"), Verdict::Block);
        assert_eq!(open("https://ads.test/"), Verdict::Allow);
        assert_eq!(open("https://shop.test/?a=1&utm=2"), Verdict::Redirect("https://shop.test/?a=1".into()));
        assert!(blocker.blocks_popup(page, "https://popads.test/x"));
        assert!(!blocker.blocks_popup(page, "https://login.test/x"));

        blocker.allow(page).unwrap();
        assert_eq!(judge(page, "https://ads.test/a.js"), Verdict::Allow);
        assert!(!blocker.blocks_popup(page, "https://popads.test/x"));
        std::fs::remove_dir_all(folder).unwrap();
    }
}
