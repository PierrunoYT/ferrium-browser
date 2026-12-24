// Copyright (C) 2026 PierrunoYT
// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission under GPLv3 section 7: see LICENSE-EXCEPTION.md.

//! What the ad blocker runs inside pages, on every system.

use adblock::{Engine, lists::RuleTypes, request::Request, resources::Resource};
use url::Url;

use crate::blocker::{ListText, parse_lists};

/// The scripts of uBlock Origin, made by `assets/ublock/convert.mjs`.
const RESOURCES: &str = include_str!("../assets/ublock/resources.json");
/// A function that hides ads in a page.
const PAGE_SCRIPT: &str = include_str!("page.js");
/// A function that gives a page Content Security Policies.
const POLICY_SCRIPT: &str = include_str!("policy.js");
/// Shown in place of a page that the lists block. It has the address of that page, so the shield allows it.
pub const BLOCKED_PAGE: &str = include_str!("blocked.html");

pub fn build(lists: &[ListText]) -> Engine {
    let mut engine = Engine::new_with_filter_set(parse_lists(lists, RuleTypes::All, false));
    let resources: Vec<Resource> = serde_json::from_str(RESOURCES).expect("the resources are valid");
    engine.use_resources(resources);
    engine
}

/// A script that must run in a page or frame before its own scripts.
pub struct PageScript {
    /// Stands for the pages that the script is for. It does nothing on others.
    pub key: String,
    pub source: String,
}

/// The key of the script for the site of this address.
pub fn site_key(url: &str) -> Option<String> {
    Some(Url::parse(url).ok()?.host_str()?.to_owned())
}

/// The key of the script with the policies for just this address, which is a page of its own or a frame in
/// another one. The same address can have different policies as a frame.
pub fn policy_key(page: &str, url: &str) -> String {
    let place = if page == url { "page" } else { "frame" };
    format!("policy {place} {}", without_fragment(url))
}

/// The key of the script with the policies for all pages of the site.
pub fn site_policy_key(url: &str) -> Option<String> {
    Some(format!("policies {}", site_key(url)?))
}

/// The scriptlets for the site of this address, and what hides ads there.
pub fn site_script(engine: &Engine, url: &str) -> Option<PageScript> {
    let key = site_key(url)?;
    let resources = engine.url_cosmetic_resources(url);
    // uBlock Origin gives its scriptlets the empty object, too.
    let source = format!(
        "(() => {{\nif (location.hostname !== {}) return;\n({PAGE_SCRIPT})({}, [{}]);\n\
         const scriptletGlobals = {{}};\n{}}})()",
        quote(&key),
        quote(&hiding_css(resources.hide_selectors)),
        Vec::from_iter(resources.procedural_actions).join(","),
        resources.injected_script,
    );
    Some(PageScript { key, source })
}

/// Gives the page or frame at this address its policies. On Windows, a script can come too late when a tab
/// stays on a site, so the policies for the whole site have their own, which stays. It is missing if the
/// lists make an exception for this address.
pub fn policy_scripts(engine: &Engine, page: &str, url: &str) -> Vec<PageScript> {
    let is_page = page == url;
    let script = |key, place: &str, policies: &[String]| PageScript {
        key,
        source: format!("({POLICY_SCRIPT})({is_page}, {}, {})", quote(place), quote(&policies.join(","))),
    };
    let mut own = policies(engine, page, url);
    let mut scripts = Vec::new();
    let root = Url::parse(url).ok().filter(|_| is_page).and_then(|url| url.join("/").ok());
    if let (Some(root), Some(host), Some(key)) = (root, site_key(url), site_policy_key(url)) {
        let site = policies(engine, root.as_str(), root.as_str());
        if !site.is_empty() && site.iter().all(|policy| own.contains(policy)) {
            own.retain(|policy| !site.contains(policy));
            scripts.push(script(key, &host, &site));
        }
    }
    if !own.is_empty() {
        scripts.push(script(policy_key(page, url), without_fragment(url), &own));
    }
    scripts
}

fn policies(engine: &Engine, page: &str, url: &str) -> Vec<String> {
    let kind = if page == url { "document" } else { "subdocument" };
    let request = Request::new(url, page, kind, "get").ok();
    let policies = request.and_then(|request| engine.get_csp_directives(&request)).unwrap_or_default();
    policies.split(',').filter(|policy| !policy.is_empty()).map(str::to_owned).collect()
}

fn without_fragment(url: &str) -> &str {
    url.split('#').next().unwrap_or_default()
}

/// Has one rule for each selector, as an invalid one spoils its whole rule.
fn hiding_css(selectors: impl IntoIterator<Item = String>) -> String {
    selectors.into_iter().map(|selector| format!("{selector} {{ display: none !important; }}\n")).collect()
}

/// Makes a JavaScript string.
pub fn quote(text: &str) -> String {
    serde_json::to_string(text).expect("text is serializable")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_trusted_lists_run_trusted_scriptlets() {
        let rules = "a.test##+js(trusted-set, x, 1)\na.test##+js(set, y, 1)";
        let script = |trusted| {
            let engine = build(&[(rules.to_owned(), trusted)]);
            site_script(&engine, "https://a.test/").unwrap().source
        };
        assert!(script(false).contains("\"y\"") && !script(false).contains("\"x\""));
        assert!(script(true).contains("\"y\"") && script(true).contains("\"x\""));
    }

    #[test]
    fn policies_depend_on_the_address_and_the_page_around_it() {
        let rules = "||a.test/watch$csp=script-src 'none'\n||b.test^$csp=frame-src 'none',domain=a.test\n\
                     ||shop.test^$csp=script-src 'none'\n@@||shop.test/pay$csp";
        let engine = build(&[(rules.to_owned(), false)]);
        let keys = |page, url| {
            Vec::from_iter(policy_scripts(&engine, page, url).into_iter().map(|script| script.key))
        };
        let none: [&str; 0] = [];
        assert_eq!(keys("https://a.test/watch", "https://a.test/watch"), ["policy page https://a.test/watch"]);
        assert_eq!(keys("https://a.test/", "https://a.test/"), none);
        assert_eq!(keys("https://a.test/", "https://b.test/x"), ["policy frame https://b.test/x"]);
        assert_eq!(keys("https://b.test/x", "https://b.test/x"), none);
        assert_eq!(keys("https://shop.test/a", "https://shop.test/a"), ["policies shop.test"]);
        assert_eq!(keys("https://shop.test/pay", "https://shop.test/pay"), none);
    }
}
