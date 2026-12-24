// Copyright (C) 2026 PierrunoYT
// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission under GPLv3 section 7: see LICENSE-EXCEPTION.md.

//! The filter lists in the format of WebKit, which compiles them and keeps the result.

use std::{
    cell::RefCell,
    collections::HashSet,
    fs,
    hash::{DefaultHasher, Hash, Hasher},
    path::PathBuf,
    process::Command,
    rc::Rc,
};

use adblock::{Engine, lists::RuleTypes};
use tao::event_loop::EventLoopProxy;
use url::Url;

use super::{RuleSet, profile_dir};
use crate::{
    UserEvent,
    blocker::{Blocker, ListText, parse_lists},
    engine,
    profile::replace_file,
};

/// The names of the compiled rules in the store of WebKit, which accepts 150,000 rules each.
pub const RULE_SETS: [(&str, RuleTypes); 2] =
    [("blocking", RuleTypes::NetworkOnly), ("hiding", RuleTypes::CosmeticOnly)];

/// What blocks ads in a page.
pub struct Filter {
    pub rules: Vec<RuleSet>,
    /// Makes the scripts for pages, which WebKit knows nothing about.
    pub engine: Engine,
}

pub fn engine(filter: &Filter) -> &Engine {
    &filter.engine
}

pub struct PreparedList {
    engine: Engine,
    /// Missing if WebKit has compiled these lists before.
    new: Option<NewRules>,
}

struct NewRules {
    /// Changes with the lists and with Ferrium, whose next version may convert them differently.
    version: String,
    /// One for each of `RULE_SETS`.
    json: Vec<String>,
}

pub fn prepare_list(lists: Vec<ListText>) -> PreparedList {
    let mut hasher = DefaultHasher::new();
    lists.hash(&mut hasher);
    let version = format!("{} {:x}", env!("CARGO_PKG_VERSION"), hasher.finish());
    let compiled = version_file().and_then(|file| fs::read_to_string(file).ok());
    let new = (compiled.as_ref() != Some(&version)).then(|| {
        let json = RULE_SETS.iter().map(|(_, types)| convert(&lists, *types)).collect();
        NewRules { version, json }
    });
    PreparedList { engine: engine::build(&lists, RuleTypes::All), new }
}

fn convert(lists: &[ListText], types: RuleTypes) -> String {
    let rules = parse_lists(lists, types, true).into_content_blocking();
    let (rules, _) = rules.expect("the lists are in debug mode");
    serde_json::to_string(&rules).expect("rules are serializable")
}

/// Collects the rule sets, which WebKit loads or compiles one after the other.
pub struct Installation {
    blocker: Rc<Blocker>,
    proxy: EventLoopProxy<UserEvent>,
    rules: Vec<RuleSet>,
    missing: usize,
    failed: bool,
    /// Missing for rules that were compiled before.
    version: Option<String>,
}

impl Installation {
    /// Also returns the rules to compile. Sends `UserEvent::FilterChanged` when all are there. Until then,
    /// the previous ones stay, but the new scripts can be used.
    pub fn new(
        blocker: &Rc<Blocker>,
        list: PreparedList,
        proxy: &EventLoopProxy<UserEvent>,
    ) -> (Rc<RefCell<Self>>, Option<Vec<String>>) {
        let (version, json) = list.new.map(|new| (new.version, new.json)).unzip();
        let previous = blocker.filter.borrow_mut().take();
        let rules = previous.map(|filter| filter.rules).unwrap_or_default();
        *blocker.filter.borrow_mut() = Some(Filter { rules, engine: list.engine });
        let installation = Self {
            blocker: blocker.clone(),
            proxy: proxy.clone(),
            rules: Vec::new(),
            missing: RULE_SETS.len(),
            failed: false,
            version,
        };
        (Rc::new(RefCell::new(installation)), json)
    }

    pub fn add(&mut self, result: Result<RuleSet, String>) {
        match result {
            Ok(rules) => self.rules.push(rules),
            Err(error) => {
                eprintln!("ferrium: WebKit cannot use the filter lists: {error}");
                self.failed = true;
            }
        }
        self.missing -= 1;
        if self.missing > 0 {
            return;
        }
        if !self.failed && self.version.is_some() {
            set_compiled(self.version.as_deref());
        } else if self.failed && self.version.is_none() {
            // The compiled rules are gone or damaged, so make new ones.
            set_compiled(None);
            self.blocker.reload_list();
        }
        if let Some(filter) = &mut *self.blocker.filter.borrow_mut()
            && !self.rules.is_empty()
        {
            filter.rules = std::mem::take(&mut self.rules);
        }
        let _ = self.proxy.send_event(UserEvent::FilterChanged);
    }
}

/// Records which lists WebKit has compiled, or that it has none.
fn set_compiled(version: Option<&str>) {
    let saved = version_file().map_or(Ok(()), |file| {
        replace_file(&file, version.unwrap_or_default().as_bytes())
    });
    if let Err(error) = saved {
        eprintln!("ferrium: cannot save the version of the filter lists: {error}");
    }
}

fn version_file() -> Option<PathBuf> {
    Some(profile_dir()?.join("lists.compiled"))
}

/// The hosts whose pages and frames have their script in a tab.
pub type ScriptedHosts = Rc<RefCell<HashSet<String>>>;

/// The script for the page or frame at this address, unless the tab has it. It must be added before the
/// address loads.
pub fn script_for(blocker: &Blocker, hosts: &ScriptedHosts, page: &str, url: &str) -> Option<String> {
    let filter = blocker.filter.borrow();
    let filter = filter.as_ref().filter(|_| blocker.is_active_on(page))?;
    let address = Url::parse(url).ok()?;
    let host = address.host_str()?;
    hosts.borrow_mut().insert(host.to_owned()).then(|| engine::page_script(&filter.engine, url, host))
}

pub fn curl() -> Command {
    Command::new("curl")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn converts_blocking_hiding_and_exceptions() {
        let list = "||ads.test^$third-party\n@@||ads.test/fine.js\n##.ad\nnews.test#@#.ad";
        let lists = [(list.to_owned(), false)];
        let kinds = |types| {
            let rules: Vec<serde_json::Value> = serde_json::from_str(&convert(&lists, types)).unwrap();
            let kind = |rule: &serde_json::Value| rule["action"]["type"].as_str().unwrap().to_owned();
            rules.iter().map(kind).collect::<std::collections::BTreeSet<_>>()
        };
        let blocking = kinds(RuleTypes::NetworkOnly);
        assert!(blocking.contains("block") && blocking.contains("ignore-previous-rules"), "{blocking:?}");
        assert!(!blocking.contains("css-display-none"), "{blocking:?}");
        let hiding = kinds(RuleTypes::CosmeticOnly);
        assert!(hiding.contains("css-display-none") && !hiding.contains("block"), "{hiding:?}");
    }
}
