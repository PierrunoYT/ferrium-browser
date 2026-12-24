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

/// The key of the script that is only for this address.
pub fn policy_key(url: &str) -> String {
    format!("policy {}", without_fragment(url))
}

/// The scriptlets for the site of this address, what hides ads there, and the policies for all its pages.
/// The address may be a page of its own or a frame in another one.
pub fn site_script(engine: &Engine, page: &str, url: &str) -> Option<PageScript> {
    let key = site_key(url)?;
    let resources = engine.url_cosmetic_resources(url);
    let policies = site_policies(engine, page, url).join(",");
    // uBlock Origin gives its scriptlets the empty object, too.
    let source = format!(
        "(() => {{\nif (location.hostname !== {}) return;\n({POLICY_SCRIPT})(null, {});\n\
         ({PAGE_SCRIPT})({}, [{}]);\n\
         const scriptletGlobals = {{}};\n{}}})()",
        quote(&key),
        quote(&policies),
        quote(&hiding_css(resources.hide_selectors)),
        Vec::from_iter(resources.procedural_actions).join(","),
        resources.injected_script,
    );
    Some(PageScript { key, source })
}

/// The policies that this address has, but not its whole site. On Windows, they can come too late when a tab
/// stays on a site, so the others are in the script for the site.
pub fn policy_script(engine: &Engine, page: &str, url: &str) -> Option<PageScript> {
    let site = site_policies(engine, page, url);
    let mut policies = policies(engine, page, url);
    policies.retain(|policy| !site.contains(policy));
    if policies.is_empty() {
        return None;
    }
    let policies = quote(&policies.join(","));
    let source = format!("({POLICY_SCRIPT})({}, {policies})", quote(without_fragment(url)));
    Some(PageScript { key: policy_key(url), source })
}

fn site_policies(engine: &Engine, page: &str, url: &str) -> Vec<String> {
    let Some(root) = Url::parse(url).ok().and_then(|url| url.join("/").ok()) else { return Vec::new() };
    policies(engine, if page == url { root.as_str() } else { page }, root.as_str())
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
fn quote(text: &str) -> String {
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
            site_script(&engine, "https://a.test/", "https://a.test/").unwrap().source
        };
        assert!(script(false).contains("\"y\"") && !script(false).contains("\"x\""));
        assert!(script(true).contains("\"y\"") && script(true).contains("\"x\""));
    }

    #[test]
    fn policies_depend_on_the_address_and_the_page_around_it() {
        let rules = "||a.test/watch$csp=script-src 'none'\n||b.test^$csp=frame-src 'none',domain=a.test";
        let engine = build(&[(rules.to_owned(), false)]);
        let own = |page, url| policy_script(&engine, page, url).is_some();
        let of_site = |page, url| site_policies(&engine, page, url);
        assert!(own("https://a.test/watch", "https://a.test/watch"));
        assert!(!own("https://a.test/", "https://a.test/"));
        assert!(of_site("https://a.test/watch", "https://a.test/watch").is_empty());
        assert_eq!(of_site("https://a.test/", "https://b.test/x"), ["frame-src 'none'"]);
        assert!(!own("https://a.test/", "https://b.test/x"));
        assert!(of_site("https://b.test/x", "https://b.test/x").is_empty());
    }
}
