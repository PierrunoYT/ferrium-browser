// Copyright (C) 2026 PierrunoYT
// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission under GPLv3 section 7: see LICENSE-EXCEPTION.md.

//! The conditions in filter lists, with which one list serves several browsers. The `adblock` crate takes
//! them for comments and would use the rules for all browsers at once.

/// What holds for Ferrium. Everything else, such as `cap_html_filtering`, does not.
const TRUE: &[&str] =
    &["ext_ublock", "cap_user_stylesheet", if cfg!(windows) { "env_chromium" } else { "env_safari" }];

/// Leaves out the rules whose conditions do not hold.
pub fn apply_conditions(list: &str) -> String {
    let mut rules = String::with_capacity(list.len());
    // Whether the lines around each open block apply, and whether its own condition holds.
    let mut blocks: Vec<(bool, bool)> = Vec::new();
    for line in list.lines() {
        let applies = blocks.last().is_none_or(|(outer, own)| *outer && *own);
        if let Some(condition) = line.strip_prefix("!#if") {
            blocks.push((applies, holds(condition)));
        } else if line.starts_with("!#else") {
            if let Some((_, own)) = blocks.last_mut() {
                *own = !*own;
            }
        } else if line.starts_with("!#endif") {
            blocks.pop();
        } else if applies {
            rules.push_str(line);
            rules.push('\n');
        }
    }
    rules
}

fn holds(condition: &str) -> bool {
    let mut parser = Parser { rest: condition };
    parser.any() && parser.rest.trim().is_empty()
}

struct Parser<'a> {
    rest: &'a str,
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
            return self.take(")") && result;
        }
        let is_part = |c: char| c.is_ascii_alphanumeric() || c == '_';
        let end = self.rest.find(|c| !is_part(c)).unwrap_or(self.rest.len());
        let (name, rest) = self.rest.split_at(end);
        self.rest = rest;
        TRUE.contains(&name)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keeps_only_the_rules_for_this_browser() {
        let list = "a\n!#if env_firefox\nb\n!#if ext_ublock\nc\n!#endif\n!#else\nd\n!#endif\n\
                    !#if ext_ublock\ne\n!#else\nf\n!#endif\ng";
        assert_eq!(apply_conditions(list), "a\nd\ne\ng\n");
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
            (" ext_ublock ?", false),
            ("", false),
        ] {
            assert_eq!(holds(condition), expected, "{condition}");
        }
    }
}
