// Copyright (C) 2026 PierrunoYT
// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission under GPLv3 section 7: see LICENSE-EXCEPTION.md.

//! What the ad blocker runs inside pages, on every system.

use adblock::{Engine, lists::RuleTypes, request::Request, resources::Resource};

use crate::blocker::{ListText, parse_lists};

/// The scripts of uBlock Origin, made by `assets/ublock/convert.mjs`.
const RESOURCES: &str = include_str!("../assets/ublock/resources.json");
/// A function that hides ads in a page.
const PAGE_SCRIPT: &str = include_str!("page.js");

pub fn build(lists: &[ListText], rule_types: RuleTypes) -> Engine {
    let mut engine = Engine::new_with_filter_set(parse_lists(lists, rule_types, false));
    let resources: Vec<Resource> = serde_json::from_str(RESOURCES).expect("the resources are valid");
    engine.use_resources(resources);
    engine
}

/// The script for the page or frame at this address: the scriptlets, and what hides ads there. It must run
/// before the scripts of the page, and does nothing on other hosts.
pub fn page_script(engine: &Engine, url: &str, host: &str) -> String {
    let resources = engine.url_cosmetic_resources(url);
    let request = Request::new(url, url, "document", "").ok();
    let policies = request.and_then(|request| engine.get_csp_directives(&request)).unwrap_or_default();
    // uBlock Origin gives its scriptlets the empty object, too.
    format!(
        "(() => {{\nif (location.hostname !== {}) return;\n({PAGE_SCRIPT})({}, [{}], {});\n\
         const scriptletGlobals = {{}};\n{}}})()",
        quote(host),
        quote(&hiding_css(resources.hide_selectors)),
        Vec::from_iter(resources.procedural_actions).join(","),
        quote(&policies),
        resources.injected_script,
    )
}

/// Has one rule for each selector, as an invalid one spoils its whole rule.
pub fn hiding_css(selectors: impl IntoIterator<Item = String>) -> String {
    selectors.into_iter().map(|selector| format!("{selector} {{ display: none !important; }}\n")).collect()
}

/// Makes a JavaScript string.
pub fn quote(text: &str) -> String {
    serde_json::to_string(text).expect("text is serializable")
}
