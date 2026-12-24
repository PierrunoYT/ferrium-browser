// Copyright (C) 2026 PierrunoYT
// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission under GPLv3 section 7: see LICENSE-EXCEPTION.md.

//! The list of ads in the format of WebKit, which compiles it and keeps the result.

use std::{fs, path::PathBuf, process::Command};

use super::profile_dir;
use crate::{blocker::parse_list, profile::replace_file};

/// The name of the compiled list in the store of WebKit.
pub const RULES_NAME: &str = "easylist";

pub enum PreparedList {
    /// WebKit has compiled this list before.
    Compiled,
    New {
        /// Changes with the list and with Ferrium, whose next version may convert it differently.
        version: String,
        json: String,
    },
}

pub fn prepare_list(list: String) -> PreparedList {
    let version = list.lines().find(|line| line.starts_with("! Version:")).unwrap_or_default();
    let version = format!("{} {version}", env!("CARGO_PKG_VERSION"));
    let compiled = version_file().and_then(|file| fs::read_to_string(file).ok());
    if compiled.as_ref() == Some(&version) {
        return PreparedList::Compiled;
    }
    PreparedList::New { version, json: convert(list) }
}

fn convert(list: String) -> String {
    let (rules, _) = parse_list(list, true).into_content_blocking().expect("the list is in debug mode");
    serde_json::to_string(&rules).expect("rules are serializable")
}

/// Records which list WebKit has compiled, or that it has none.
pub fn set_compiled(version: Option<&str>) {
    let saved = version_file().map_or(Ok(()), |file| {
        replace_file(&file, version.unwrap_or_default().as_bytes())
    });
    if let Err(error) = saved {
        eprintln!("ferrium: cannot save the version of the list of ads: {error}");
    }
}

fn version_file() -> Option<PathBuf> {
    Some(profile_dir()?.join("easylist.compiled"))
}

pub fn curl() -> Command {
    Command::new("curl")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn converts_blocking_hiding_and_exceptions() {
        let list = "[Adblock Plus 2.0]\n! Version: 7\n||ads.test^$third-party\n@@||ads.test/fine.js\n##.ad";
        let json = convert(list.into());
        let rules: Vec<serde_json::Value> = serde_json::from_str(&json).unwrap();
        for kind in ["block", "ignore-previous-rules", "css-display-none"] {
            assert!(rules.iter().any(|rule| rule["action"]["type"] == kind), "{kind}: {json}");
        }
    }
}
