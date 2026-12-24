// Copyright (C) 2026 PierrunoYT
// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission under GPLv3 section 7: see LICENSE-EXCEPTION.md.

//! What the `adblock` crate does not know about filter lists. It takes the conditions, with which one list
//! serves several browsers, for comments, and would use the rules for all browsers at once. It also refuses
//! rules with some options, for which there are others.

use std::{borrow::Cow, ops::Range};

/// What holds for Ferrium. Everything else, such as `cap_html_filtering`, does not.
const TRUE: &[&str] =
    &["true", "ext_ublock", "cap_user_stylesheet", if cfg!(windows) { "env_chromium" } else { "env_safari" }];

/// Leaves out the rules whose conditions do not hold, and translates the others for the `adblock` crate.
pub fn translate(list: &str) -> String {
    let mut rules = String::with_capacity(list.len());
    // Whether the lines around each open block apply, and whether its own condition holds.
    let mut blocks: Vec<(bool, bool)> = Vec::new();
    for line in list.lines() {
        let applies = blocks.last().is_none_or(|(outer, own)| *outer && *own);
        let condition = line.strip_prefix("!#if");
        if let Some(condition) = condition.filter(|rest| !rest.starts_with(char::is_alphanumeric)) {
            blocks.push((applies, holds(condition)));
        } else if line.starts_with("!#else") {
            if let Some((_, own)) = blocks.last_mut() {
                *own = !*own;
            }
        } else if line.starts_with("!#endif") {
            blocks.pop();
        } else if applies {
            rules.push_str(&translate_options(line));
            rules.push('\n');
        }
    }
    rules
}

fn translate_options(rule: &str) -> Cow<'_, str> {
    let mut rule = Cow::Borrowed(rule);
    // The opposites of these have no translation.
    let is_plain = |rule: &str, range: &Range<usize>| !rule[..range.start].ends_with('~');
    // Leaves out requests to other hosts of the same site. The opposite, `strict1p`, would add them, so the
    // engine may refuse it.
    if let Some(range) = find_option(&rule, "strict3p").filter(|range| is_plain(&rule, range)) {
        rule.to_mut().replace_range(range, "3p");
    }
    if let Some(range) = find_option(&rule, "popunder") {
        rule.to_mut().replace_range(range, "popup");
    }
    if let Some(range) = find_option(&rule, "denyallow=").filter(|range| is_plain(&rule, range)) {
        let domains = rule[range.start + "denyallow=".len()..range.end].replace('|', "|~");
        rule.to_mut().replace_range(range, &format!("to=~{domains}"));
    }
    rule
}

/// Finds an option of a rule for requests, with its value.
fn find_option(rule: &str, option: &str) -> Option<Range<usize>> {
    const OTHER_RULES: [&str; 6] = ["##", "#@#", "#?#", "#@?#", "#$#", "#%#"];
    if rule.starts_with('!') || OTHER_RULES.iter().any(|mark| rule.contains(mark)) {
        return None;
    }
    // The address before the options may contain the same text.
    let options = rule.rfind('$')?;
    let (start, _) = rule.match_indices(option).find(|(start, _)| {
        let end = start + option.len();
        let ends = option.ends_with('=') || matches!(rule.as_bytes().get(end), None | Some(b','));
        ends && *start > options && matches!(rule.as_bytes()[start - 1], b'$' | b',' | b'~')
    })?;
    let end = rule[start..].find(',').map_or(rule.len(), |length| start + length);
    Some(start..end)
}

fn holds(condition: &str) -> bool {
    let mut parser = Parser { rest: condition, failed: false };
    parser.any() && !parser.failed && parser.rest.trim().is_empty()
}

struct Parser<'a> {
    rest: &'a str,
    failed: bool,
}

impl Parser<'_> {
    fn take(&mut self, token: &str) -> bool {
        self.rest = self.rest.trim_start();
        let rest = self.rest.strip_prefix(token);
        self.rest = rest.unwrap_or(self.rest);
        rest.is_some()
    }

    fn any(&mut self) -> bool {
        let mut result = self.all();
        while self.take("||") {
            // Not `||`, which would skip reading the right side.
            result |= self.all();
        }
        result
    }

    fn all(&mut self) -> bool {
        let mut result = self.value();
        while self.take("&&") {
            result &= self.value();
        }
        result
    }

    fn value(&mut self) -> bool {
        if self.take("!") {
            return !self.value();
        }
        if self.take("(") {
            let result = self.any();
            self.failed |= !self.take(")");
            return result;
        }
        let is_part = |c: char| c.is_ascii_alphanumeric() || c == '_';
        let end = self.rest.find(|c| !is_part(c)).unwrap_or(self.rest.len());
        let (name, rest) = self.rest.split_at(end);
        self.rest = rest;
        self.failed |= name.is_empty();
        TRUE.contains(&name)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keeps_only_the_rules_for_this_browser() {
        let list = "a\n!#if env_firefox\nb\n!#if ext_ublock\nc\n!#endif\n!#else\nd\n!#endif\n\
                    !#if ext_ublock\ne\n!#else\nf\n!#endif\n!#ifdef x\ng";
        assert_eq!(translate(list), "a\nd\ne\n!#ifdef x\ng\n");
    }

    #[test]
    fn translates_options() {
        for (rule, expected) in [
            ("*$script,3p,denyallow=a.com|b.com,domain=c.com", "*$script,3p,to=~a.com|~b.com,domain=c.com"),
            ("*$denyallow=a.com", "*$to=~a.com"),
            ("/x/$script,3p,strict3p,match-case", "/x/$script,3p,3p,match-case"),
            ("||a.com^$strict3p", "||a.com^$3p"),
            ("||a.com^$~strict3p", "||a.com^$~strict3p"),
            ("/x/$xhr,1p,strict1p", "/x/$xhr,1p,strict1p"),
            ("*$popunder,domain=a.com", "*$popup,domain=a.com"),
            ("||a.com^$~popunder", "||a.com^$~popup"),
            ("||a.com/x,popunder,y$script", "||a.com/x,popunder,y$script"),
            ("a.com#?#div:has-text($popunder)", "a.com#?#div:has-text($popunder)"),
            ("||strict3p.com/denyallow=1$script", "||strict3p.com/denyallow=1$script"),
            ("a.com##+js(x, $popunder)", "a.com##+js(x, $popunder)"),
        ] {
            assert_eq!(translate_options(rule), expected);
        }
        let engine = adblock::Engine::new_with_list_text(translate("*$script,denyallow=fine.test,domain=a.test"));
        let blocks = |url| {
            let request = adblock::request::Request::new(url, "https://a.test/", "script", "").unwrap();
            engine.check_network_request(&request).should_block()
        };
        assert!(blocks("https://ads.test/a.js") && !blocks("https://cdn.fine.test/a.js"));
        let parses = |rule| adblock::lists::parse_filter(rule, false, Default::default()).is_ok();
        assert!(parses("/x/$script,3p,3p") && !parses("/x/$xhr,1p,strict1p"));
    }

    #[test]
    fn evaluates_conditions() {
        for (condition, expected) in [
            (" ext_ublock", true),
            (" !cap_html_filtering", true),
            (" env_firefox && ext_ublock", false),
            (" env_firefox || ext_ublock", true),
            (" ext_ublock || env_firefox && env_firefox", true),
            (" !(env_firefox || ext_ublock)", false),
            (" (ext_ublock", false),
            (" !(env_firefox", false),
            (" ext_ublock ?", false),
            (" true", true),
            (" !", false),
            ("", false),
        ] {
            assert_eq!(holds(condition), expected, "{condition}");
        }
    }
}
