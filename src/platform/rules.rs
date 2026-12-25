// Copyright (C) 2026 PierrunoYT
// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission under GPLv3 section 7: see LICENSE-EXCEPTION.md.

//! The filter lists in the format of WebKit, which compiles them and keeps the result.

use std::{
    cell::RefCell,
    collections::{HashMap, HashSet},
    fs,
    hash::{DefaultHasher, Hash, Hasher},
    path::PathBuf,
    process::Command,
    rc::Rc,
};

use adblock::{
    Engine,
    content_blocking::{CbRule, CbType},
    lists::RuleTypes,
    request::Request,
};
use serde_json::json;
use tao::event_loop::EventLoopProxy;

use super::{RuleSet, profile_dir, remove_rules};
use crate::{
    TabId, UserEvent,
    blocker::{Blocker, ListText, belongs_to, parse_lists},
    engine::{self, PageScript},
    profile::{lock, replace_file},
};

/// How many rules WebKit accepts at once.
const MAX_RULES: usize = 150_000;
/// How the names of the rules start that hide elements.
const HIDING: &str = "hiding";

/// What blocks ads in a page.
pub struct Filter {
    rules: Vec<Rules>,
    /// Makes the scripts for pages, which WebKit knows nothing about.
    engine: Engine,
}

struct Rules {
    set: RuleSet,
    /// Whether these hide elements, rather than block requests.
    hiding: bool,
}

impl Filter {
    /// The compiled rules for the page at this address.
    pub fn rules_for(&self, page: &str) -> impl Iterator<Item = &RuleSet> {
        // For the exceptions that `generic_hiding_exceptions` leaves out.
        let hides = !self.engine.url_cosmetic_resources(page).generichide;
        self.rules.iter().filter(move |rules| hides || !rules.hiding).map(|rules| &rules.set)
    }
}

pub fn engine(filter: &Filter) -> &Engine {
    &filter.engine
}

/// What to do with a page that a tab is about to load.
#[derive(Debug, PartialEq)]
pub enum Verdict {
    Show,
    /// Shows a notice in its place.
    Block,
    /// Loads this address instead, which lacks the parameters that only serve tracking.
    Clean(String),
}

/// The rules of WebKit cannot do this. They only cover what pages load.
pub fn judge_page(blocker: &Blocker, url: &str, method: &str) -> Verdict {
    let filter = blocker.filter.borrow();
    let Some(Filter { engine, .. }) = filter.as_ref().filter(|_| blocker.is_active_on(url)) else {
        return Verdict::Show;
    };
    let method = method.to_ascii_lowercase();
    let Ok(request) = Request::new(url, url, "document", &method) else { return Verdict::Show };
    let result = engine.check_network_request(&request);
    if result.should_block() {
        return Verdict::Block;
    }
    result.rewritten_url.filter(|clean| clean != url).map_or(Verdict::Show, Verdict::Clean)
}

/// Whether the user goes back (-1) or forward (1) to a page that is blocked, to go past it. Its notice would
/// become a new entry in the history, and nobody could go back past that. WebKit counts the entries from the
/// blocked page already. `is_shown` tells whether an entry is the page on screen, or `None` without an entry.
pub fn direction(is_shown: impl Fn(i32) -> Option<bool>) -> Option<i32> {
    let is_shown_towards = |step| (1..).map_while(|distance| is_shown(step * distance)).any(|shown| shown);
    [-1, 1].into_iter().find(|step| is_shown_towards(-step))
}

/// Makes a script with which a page opens the address itself. The site then still learns that the visit comes
/// from another one, and gets no more cookies than usual.
pub fn open_from_page(url: &str) -> String {
    format!("location.href = {}", engine::quote(url))
}

pub struct PreparedList {
    engine: Engine,
    /// Changes with the lists and with Ferrium, whose next version may convert them differently.
    version: String,
    /// Missing if there are too many exceptions for WebKit.
    rules: Option<Vec<NamedRules>>,
}

/// Rules for WebKit to load or compile.
pub struct NamedRules {
    /// The name in the store of WebKit.
    pub name: String,
    /// Missing if WebKit has compiled these rules before.
    pub json: Option<String>,
}

pub fn prepare_list(lists: Vec<ListText>) -> PreparedList {
    let mut hasher = DefaultHasher::new();
    lists.hash(&mut hasher);
    env!("CARGO_PKG_VERSION").hash(&mut hasher);
    let version = format!("{:x}", hasher.finish());
    let compiled = version_file().and_then(|file| fs::read_to_string(file).ok()).unwrap_or_default();
    let mut compiled = compiled.lines();
    let rules = if compiled.next() == Some(&version) {
        Some(compiled.map(|name| NamedRules { name: name.to_owned(), json: None }).collect())
    } else {
        // Another running Ferrium may compile other rules into the same store.
        let blocking = convert(&lists, RuleTypes::NetworkOnly, &format!("blocking-{version}"), MAX_RULES);
        let hiding = convert(&lists, RuleTypes::CosmeticOnly, &format!("{HIDING}-{version}"), MAX_RULES);
        blocking.zip(hiding).map(|(blocking, hiding)| blocking.into_iter().chain(hiding).collect())
    };
    PreparedList { engine: engine::build(&lists), version, rules }
}

/// Splits the rules into as many parts as WebKit needs. Exceptions only work within a part, so each has all
/// of them. Returns `None` if they leave no room for other rules.
fn convert(lists: &[ListText], types: RuleTypes, name: &str, max: usize) -> Option<Vec<NamedRules>> {
    let to_rules = |lists: &[ListText]| {
        let rules = parse_lists(lists, types, true).into_content_blocking();
        rules.expect("the lists are in debug mode").0
    };
    let rules = if types.loads_cosmetic_rules() {
        let mut rules = to_rules(&select(lists, |rule| !shows_elements(rule)));
        exempt_sites(&mut rules, to_rules(&select(lists, shows_elements)));
        rules
    } else {
        to_rules(&select(lists, |rule| !blocks_a_method(rule)))
    };
    let is_exception = |rule: &CbRule| matches!(rule.action.typ, CbType::IgnorePreviousRules);
    let (exceptions, rules): (Vec<_>, Vec<_>) = rules.into_iter().partition(is_exception);
    let sites = if types.loads_cosmetic_rules() { generic_hiding_exceptions(lists) } else { Vec::new() };
    let last = (!sites.is_empty()).then(|| {
        json!({
            "trigger": { "url-filter": ".*", "if-domain": sites },
            "action": { "type": "ignore-previous-rules" },
        })
    });
    if rules.is_empty() {
        return Some(Vec::new());
    }
    let part = max.checked_sub(exceptions.len() + 1).filter(|part| *part > 0)?;
    let to_json = |(index, rules): (usize, &[CbRule])| {
        let rules: Vec<&CbRule> = rules.iter().chain(&exceptions).collect();
        let mut json = serde_json::to_string(&rules).expect("rules are serializable");
        if let Some(last) = &last {
            json.truncate(json.len() - 1);
            json.push_str(&format!(",{last}]"));
        }
        NamedRules { name: format!("{name}-{index}"), json: Some(json) }
    };
    Some(rules.chunks(part).enumerate().map(to_json).collect())
}

fn select(lists: &[ListText], keep: impl Fn(&str) -> bool) -> Vec<ListText> {
    let select = |text: &str| text.lines().filter(|rule| keep(rule)).collect::<Vec<_>>().join("\n");
    lists.iter().map(|(text, trusted)| (select(text), *trusted)).collect()
}

/// Whether this is an exception such as `news.test#@#.ad`.
fn shows_elements(rule: &str) -> bool {
    rule.find('#').is_some_and(|mark| rule[mark..].starts_with("#@"))
}

/// Whether the rule only blocks requests with certain methods. WebKit cannot tell them apart and would block
/// all.
fn blocks_a_method(rule: &str) -> bool {
    !rule.starts_with("@@")
        && rule
            .rsplit_once('$')
            .is_some_and(|(_, options)| options.split(',').any(|option| option.starts_with("method=")))
}

/// Applies the exceptions from hiding elements. The `adblock` crate converts them to rules that hide the
/// elements on all other sites.
fn exempt_sites(rules: &mut Vec<CbRule>, exceptions: Vec<CbRule>) {
    let mut exempt: HashMap<String, Vec<String>> = HashMap::new();
    for CbRule { action, trigger } in exceptions {
        // Exceptions for all sites but some are not worth the effort.
        let (Some(selector), Some(sites)) = (action.selector, trigger.unless_domain) else { continue };
        exempt.entry(selector).or_default().extend(sites);
    }
    // A star at the start includes the subdomains.
    let name = |site: &str| site.trim_start_matches('*').to_owned();
    let overlap = |a: &str, b: &str| belongs_to(a, b) || belongs_to(b, a);
    rules.retain_mut(|rule| {
        let sites = rule.action.selector.as_ref().and_then(|selector| exempt.get(selector));
        let Some(sites) = sites else { return true };
        let Some(hosts) = &rule.trigger.if_domain else {
            rule.trigger.unless_domain.get_or_insert_default().extend(sites.iter().cloned());
            return true;
        };
        // WebKit takes no exceptions here, but the scripts of these sites have the same rules and do.
        !hosts.iter().any(|host| sites.iter().any(|site| overlap(&name(host), &name(site))))
    });
}

/// The sites that break if rules for all sites hide elements there. The rules for just these sites are also
/// in their scripts. The `adblock` crate does not convert these exceptions, and attaching other rules to a
/// tab comes too late for the page that is starting to load.
fn generic_hiding_exceptions(lists: &[ListText]) -> Vec<String> {
    let is_host = |host: &&str| {
        host.contains('.') && host.chars().all(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '-'))
    };
    let rules = || lists.iter().flat_map(|(rules, _)| rules.lines()).filter(|rule| rule.starts_with("@@"));
    let cancelled: HashSet<&str> = rules().filter_map(|rule| rule.strip_suffix(",badfilter")).collect();
    let mut sites = Vec::new();
    for rule in rules().filter(|rule| !cancelled.contains(rule)) {
        let Some((address, options)) = rule[2..].rsplit_once('$') else { continue };
        let mut names = options.split(',');
        if !names.any(|option| matches!(option, "ghide" | "generichide")) || options.contains("badfilter") {
            continue;
        }
        let domains = options.split(',').find_map(|option| {
            option.strip_prefix("domain=").or_else(|| option.strip_prefix("from="))
        });
        let host = address.strip_prefix("||").and_then(|address| address.strip_suffix('^'));
        match (host, domains) {
            (Some(host), None) => sites.extend(Some(host).filter(is_host)),
            // A part of a site can be left out with `~`, but not here.
            (None, Some(domains)) if matches!(address, "" | "*") && !domains.contains('~') => {
                sites.extend(domains.split('|').filter(is_host));
            }
            _ => {}
        }
    }
    // The star includes the subdomains.
    sites.into_iter().map(|site| format!("*{}", site.to_ascii_lowercase())).collect()
}

/// Collects the rules, which WebKit loads or compiles one after the other.
pub struct Installation {
    blocker: Rc<Blocker>,
    proxy: EventLoopProxy<UserEvent>,
    version: String,
    names: Vec<String>,
    /// Whether WebKit had compiled the rules before.
    compiled: bool,
    rules: Vec<Rules>,
    missing: usize,
    failed: bool,
}

impl Installation {
    /// Also returns the rules to load or compile. Sends `UserEvent::FilterChanged` when all are there. Until
    /// then, the previous ones stay, but the new scripts can be used.
    pub fn new(
        blocker: &Rc<Blocker>,
        list: PreparedList,
        proxy: &EventLoopProxy<UserEvent>,
    ) -> (Rc<RefCell<Self>>, Vec<NamedRules>) {
        let PreparedList { engine, version, rules } = list;
        let previous = blocker.filter.borrow_mut().take().map_or(Vec::new(), |filter| filter.rules);
        *blocker.filter.borrow_mut() = Some(Filter { rules: previous, engine });
        blocker.installing.set(true);
        let failed = rules.is_none();
        if failed {
            eprintln!("ferrium: the filter lists have too many exceptions for WebKit");
        }
        let rules = rules.unwrap_or_default();
        let compiled = !failed && rules.iter().all(|rules| rules.json.is_none());
        let mut installation = Self {
            blocker: blocker.clone(),
            proxy: proxy.clone(),
            version,
            names: rules.iter().map(|rules| rules.name.clone()).collect(),
            compiled,
            rules: Vec::new(),
            missing: rules.len(),
            failed,
        };
        if rules.is_empty() {
            installation.finish();
        }
        (Rc::new(RefCell::new(installation)), rules)
    }

    pub fn add(&mut self, name: &str, result: Result<RuleSet, String>) {
        match result {
            Ok(set) => self.rules.push(Rules { set, hiding: name.starts_with(HIDING) }),
            Err(error) => {
                eprintln!("ferrium: WebKit cannot use the filter lists: {error}");
                self.failed = true;
            }
        }
        self.missing -= 1;
        if self.missing == 0 {
            self.finish();
        }
    }

    fn finish(&mut self) {
        self.blocker.installing.set(false);
        if !self.failed {
            if let Some(filter) = &mut *self.blocker.filter.borrow_mut() {
                filter.rules = std::mem::take(&mut self.rules);
            }
            if !self.compiled {
                remove_rules(&save_compiled(&self.version, &self.names));
            }
        } else if self.compiled {
            // The compiled rules are gone or damaged, so make new ones.
            forget_compiled(&self.version);
            self.blocker.reload_list();
        }
        let failed = self.failed && !self.compiled;
        let _ = self.proxy.send_event(UserEvent::FilterChanged { failed });
    }
}

/// Records which lists WebKit has compiled, and the names of the rules. Returns the names from before that are
/// of no use anymore.
fn save_compiled(version: &str, names: &[String]) -> Vec<String> {
    let Some(file) = version_file() else { return Vec::new() };
    let content = [&[version.to_owned()], names].concat().join("\n");
    let saved = lock(&file).and_then(|_lock| {
        let before = fs::read_to_string(&file).unwrap_or_default();
        replace_file(&file, content.as_bytes())?;
        let before = before.lines().skip(1).map(str::to_owned);
        Ok(before.filter(|name| !names.contains(name)).collect())
    });
    saved.unwrap_or_else(|error| {
        eprintln!("ferrium: cannot save the version of the filter lists: {error}");
        Vec::new()
    })
}

/// Has these lists compiled again, unless another running Ferrium has replaced them already.
fn forget_compiled(version: &str) {
    let Some(file) = version_file() else { return };
    let forgotten = lock(&file).and_then(|_lock| {
        let is_current = fs::read_to_string(&file)?.lines().next() == Some(version);
        if is_current { replace_file(&file, b"") } else { Ok(()) }
    });
    if let Err(error) = forgotten {
        eprintln!("ferrium: cannot forget the compiled filter lists: {error}");
    }
}

fn version_file() -> Option<PathBuf> {
    Some(profile_dir()?.join("lists.compiled"))
}

/// The scripts of a tab. On Linux, tabs that pages have opened share them with the tabs of these pages.
#[derive(Default)]
pub struct Scripted {
    /// The addresses of the pages that they are for.
    pages: HashMap<TabId, String>,
    /// The keys of the scripts, for the pages and their frames.
    keys: HashSet<String>,
}

pub type TabScripts = Rc<RefCell<Scripted>>;

impl Scripted {
    pub fn is_for(&self, tab: TabId, page: &str) -> bool {
        self.pages.get(&tab).is_some_and(|current| current == page)
    }

    /// Forgets all scripts, as the tab goes to another page. Returns the pages that need theirs now.
    pub fn start(&mut self, tab: TabId, page: &str) -> Vec<String> {
        self.pages.insert(tab, page.to_owned());
        self.keys.clear();
        self.pages.values().cloned().collect()
    }

    #[cfg(target_os = "linux")]
    pub fn close(&mut self, tab: TabId) {
        self.pages.remove(&tab);
    }
}

/// The scripts for the page or frame at this address that the tab does not have yet. They must be added
/// before the address loads.
pub fn new_scripts(blocker: &Blocker, scripts: &TabScripts, page: &str, url: &str) -> Vec<PageScript> {
    let filter = blocker.filter.borrow();
    let Some(Filter { engine, .. }) = filter.as_ref().filter(|_| blocker.is_active_on(page)) else {
        return Vec::new();
    };
    let keys = &mut scripts.borrow_mut().keys;
    let mut scripts = engine::policy_scripts(engine, page, url);
    scripts.retain(|script| !keys.contains(&script.key));
    if engine::site_key(url).is_some_and(|key| !keys.contains(&key)) {
        scripts.extend(engine::site_script(engine, url));
    }
    keys.extend(scripts.iter().map(|script| script.key.clone()));
    scripts
}

pub fn curl() -> Command {
    Command::new("curl")
}

#[cfg(test)]
mod tests {
    use super::*;

    fn kinds(rules: &NamedRules) -> Vec<String> {
        let rules: Vec<serde_json::Value> = serde_json::from_str(rules.json.as_ref().unwrap()).unwrap();
        rules.iter().map(|rule| rule["action"]["type"].as_str().unwrap().to_owned()).collect()
    }

    #[test]
    fn converts_blocking_and_hiding_apart() {
        let lists = [("||ads.test^$third-party\n@@||ads.test/fine.js\n##.ad\nnews.test#@#.ad".to_owned(), false)];
        let blocking = convert(&lists, RuleTypes::NetworkOnly, "blocking", MAX_RULES).unwrap();
        let blocking = kinds(&blocking[0]);
        assert!(blocking.iter().any(|kind| kind == "block"), "{blocking:?}");
        assert!(blocking.iter().any(|kind| kind == "ignore-previous-rules"), "{blocking:?}");
        let hiding = convert(&lists, RuleTypes::CosmeticOnly, HIDING, MAX_RULES).unwrap();
        assert!(kinds(&hiding[0]).iter().all(|kind| kind != "block"));
        assert!(convert(&lists[..0], RuleTypes::NetworkOnly, "blocking", MAX_RULES).unwrap().is_empty());
    }

    #[test]
    fn exceptions_hide_nothing_on_other_sites() {
        let rules = "##.ad\nnews.test#@#.ad\nnews.test#@#.banner\nshop.test##.shop\nshop.test#@#.shop\n\
                     a.test##.part\nx.a.test#@#.part\nb.test##.part\n~c.test##.keep";
        let lists = [(rules.to_owned(), false)];
        let hiding = convert(&lists, RuleTypes::CosmeticOnly, HIDING, MAX_RULES).unwrap();
        let rules: Vec<serde_json::Value> = serde_json::from_str(hiding[0].json.as_ref().unwrap()).unwrap();
        let mut rules: Vec<String> = rules
            .iter()
            .map(|rule| {
                let trigger = &rule["trigger"];
                let selector = rule["action"]["selector"].as_str().unwrap();
                format!("{selector} if {} unless {}", trigger["if-domain"], trigger["unless-domain"])
            })
            .collect();
        rules.sort();
        assert_eq!(
            rules,
            [
                r#".ad if null unless ["*news.test"]"#,
                r#".keep if null unless ["*c.test"]"#,
                r#".part if ["*b.test"] unless null"#,
            ]
        );
    }

    #[test]
    fn leaves_rules_for_a_method_to_ferrium() {
        let rules = "||a.test^$xhr,method=post\n@@||b.test^$xhr,method=get\n||c.test^$xhr";
        let lists = [(rules.to_owned(), false)];
        let blocking = convert(&lists, RuleTypes::NetworkOnly, "blocking", MAX_RULES).unwrap();
        let kinds = kinds(&blocking[0]);
        assert_eq!(kinds.iter().filter(|kind| *kind == "block").count(), 1, "{kinds:?}");
        assert!(!blocking[0].json.as_ref().unwrap().contains("a\\\\.test"));
    }

    #[test]
    fn exempts_sites_from_generic_hiding() {
        let rules = "##.ad\n@@||A.test^$generichide\n@@*$ghide,domain=b.test|d.*\n@@||e.test/x$ghide\n\
                     @@||f.test^$script\n@@||g.test^$elemhide\n@@*$ghide,domain=h.test|~x.h.test\n\
                     @@||i.test^$generichide\n@@||i.test^$generichide,badfilter";
        let lists = [(rules.to_owned(), false)];
        assert_eq!(generic_hiding_exceptions(&lists), ["*a.test", "*b.test"]);
        let hiding = convert(&lists, RuleTypes::CosmeticOnly, HIDING, MAX_RULES).unwrap();
        assert_eq!(kinds(&hiding[0]), ["css-display-none", "ignore-previous-rules"]);
        assert!(hiding[0].json.as_ref().unwrap().contains(r#""if-domain":["*a.test","*b.test"]"#));
    }

    #[test]
    fn judges_pages_unless_the_site_is_allowed() {
        let folder = std::env::temp_dir().join(format!("ferrium-rules-{}", std::process::id()));
        let blocker = Blocker::open(&folder);
        let judge_page = |blocker: &Blocker, url: &str| super::judge_page(blocker, url, "GET");
        let bad = "https://bad.test/";
        assert_eq!(judge_page(&blocker, bad), Verdict::Show);

        let rules = "||ads.test^$third-party\n||bad.test^$document\n||shop.test^$removeparam=utm\n\
                     ||form.test^$document,method=get";
        let engine = engine::build(&[(rules.to_owned(), false)]);
        *blocker.filter.borrow_mut() = Some(Filter { rules: Vec::new(), engine });
        assert_eq!(judge_page(&blocker, bad), Verdict::Block);
        assert_eq!(judge_page(&blocker, "https://form.test/"), Verdict::Block);
        assert_eq!(super::judge_page(&blocker, "https://form.test/", "POST"), Verdict::Show);
        // This rule only covers what other sites load.
        assert_eq!(judge_page(&blocker, "https://ads.test/"), Verdict::Show);
        let clean = |url: &str| Verdict::Clean(url.to_owned());
        assert_eq!(judge_page(&blocker, "https://shop.test/?a=1&utm=2"), clean("https://shop.test/?a=1"));
        assert_eq!(judge_page(&blocker, "https://shop.test/?utm=2&a=1#x"), clean("https://shop.test/?a=1#x"));
        assert_eq!(judge_page(&blocker, "https://shop.test/?a=1"), Verdict::Show);

        blocker.allow(bad).unwrap();
        assert_eq!(judge_page(&blocker, bad), Verdict::Show);
        fs::remove_dir_all(folder).unwrap();
    }

    #[test]
    fn goes_past_blocked_pages_in_the_direction_of_the_user() {
        let from = |shown: i32, blocked: i32| {
            direction(|index| (0..5).contains(&(blocked + index)).then_some(blocked + index == shown))
        };
        assert_eq!((from(3, 2), from(4, 1)), (Some(-1), Some(-1)));
        assert_eq!((from(1, 2), from(0, 3)), (Some(1), Some(1)));
        assert_eq!((from(2, 2), from(9, 2)), (None, None));
    }

    #[test]
    fn repeats_exceptions_in_every_part() {
        let rules: String = (0..20).map(|index| format!("||ads{index}.test^$script,third-party\n")).collect();
        let lists = [(format!("{rules}@@||ads1.test/fine.js$script\n"), false)];
        let parts = convert(&lists, RuleTypes::NetworkOnly, "blocking", 10).unwrap();
        assert!(parts.len() > 2);
        assert!(convert(&lists, RuleTypes::NetworkOnly, "blocking", 1).is_none(), "nothing fits");
        for part in &parts {
            let kinds = kinds(part);
            assert!(kinds.len() <= 10 && kinds.last().unwrap() == "ignore-previous-rules", "{kinds:?}");
        }
    }
}
