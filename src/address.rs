// Copyright (C) 2026 PierrunoYT
// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission under GPLv3 section 7: see LICENSE-EXCEPTION.md.

use std::net::Ipv4Addr;

use url::{Host, Url};

const SEARCH: &str = "https://duckduckgo.com/";

/// Turns address bar input into a URL to load: an address if it looks like one, otherwise a search.
/// Returns `None` for blank input.
pub fn resolve(input: &str) -> Option<String> {
    let input = input.trim();
    if input.is_empty() {
        return None;
    }
    Some(explicit_url(input).or_else(|| guessed_url(input)).unwrap_or_else(|| search(input)).into())
}

/// Whether `resolve` opens this address rather than searching for it.
#[cfg(windows)]
pub fn is_address(input: &str) -> bool {
    explicit_url(input).is_some()
}

/// Whether both addresses belong to the same site. Files and `data:` pages never do.
#[cfg(any(target_os = "macos", test))]
pub fn same_origin(a: &str, b: &str) -> bool {
    matches!((Url::parse(a), Url::parse(b)), (Ok(a), Ok(b)) if a.origin() == b.origin())
}

fn explicit_url(input: &str) -> Option<Url> {
    if let Ok(url) = Url::from_file_path(input) {
        return Some(url);
    }
    // Other schemes are searched: `javascript:` would run in the current page, and
    // `localhost:3000` parses as a URL whose scheme is `localhost`.
    Url::parse(input)
        .ok()
        .filter(|url| matches!(url.scheme(), "http" | "https" | "file" | "about" | "view-source"))
}

fn guessed_url(input: &str) -> Option<Url> {
    if input.contains(char::is_whitespace) {
        return None;
    }
    let mut url = Url::parse(&format!("http://{input}")).ok()?;
    if !url.username().is_empty() || url.password().is_some() {
        return None;
    }
    let has_port = url.port().is_some();
    let public = match url.host()? {
        Host::Ipv6(_) => false,
        // The parser also reads `3.14` and `42` as IPv4, so require all four parts.
        Host::Ipv4(_) => {
            let host = input.split(['/', '?', '#', ':']).next()?;
            host.parse::<Ipv4Addr>().ok()?;
            false
        }
        Host::Domain(domain) if domain == "localhost" || domain.ends_with(".localhost") => false,
        Host::Domain(domain) => {
            let labels: Vec<&str> = domain.trim_end_matches('.').split('.').collect();
            let is_public = labels.len() > 1
                && labels.iter().all(|label| !label.is_empty())
                && labels.last().is_some_and(|tld| tld.len() > 1);
            if !is_public && !has_port {
                return None;
            }
            is_public && !has_port
        }
    };
    if public {
        url.set_scheme("https").ok()?;
    }
    Some(url)
}

fn search(query: &str) -> Url {
    Url::parse_with_params(SEARCH, [("q", query)]).expect("search URL is valid")
}

#[cfg(test)]
mod tests {
    use super::{resolve, same_origin};

    #[track_caller]
    fn check(input: &str, expected: &str) {
        assert_eq!(resolve(input).as_deref(), Some(expected), "input: {input}");
    }

    #[test]
    fn loads_addresses() {
        check("example.com", "https://example.com/");
        check("  example.com/a?b=c#d ", "https://example.com/a?b=c#d");
        check("http://example.com", "http://example.com/");
        check("HTTPS://Example.com/A", "https://example.com/A");
        check("münchen.de", "https://xn--mnchen-3ya.de/");
        check("about:blank", "about:blank");
    }

    #[test]
    fn uses_http_for_local_servers() {
        check("localhost", "http://localhost/");
        check("localhost:3000/x", "http://localhost:3000/x");
        check("192.168.1.1", "http://192.168.1.1/");
        check("127.0.0.1:8080", "http://127.0.0.1:8080/");
        check("[::1]:8080", "http://[::1]:8080/");
        check("nas:5000", "http://nas:5000/");
    }

    #[test]
    fn searches_everything_else() {
        check("rust", "https://duckduckgo.com/?q=rust");
        check("what is example.com", "https://duckduckgo.com/?q=what+is+example.com");
        check("3.14", "https://duckduckgo.com/?q=3.14");
        check("c++ & c#", "https://duckduckgo.com/?q=c%2B%2B+%26+c%23");
        check("me@example.com", "https://duckduckgo.com/?q=me%40example.com");
        check("etc...", "https://duckduckgo.com/?q=etc...");
        check("javascript:alert(1)", "https://duckduckgo.com/?q=javascript%3Aalert%281%29");
    }

    #[test]
    fn compares_origins() {
        assert!(same_origin("https://example.com/a", "https://example.com:443/b?c#d"));
        assert!(!same_origin("https://example.com/", "http://example.com/"));
        assert!(!same_origin("https://example.com/", "https://example.com:8443/"));
        assert!(!same_origin("https://example.com/", "https://www.example.com/"));
        assert!(!same_origin("https://example.com@evil.test/", "https://example.com/"));
        assert!(!same_origin("data:text/html,a", "data:text/html,a"));
        assert!(!same_origin("https://example.com/", ""));
    }

    #[test]
    fn ignores_blank_input() {
        assert_eq!(resolve("  "), None);
    }

    #[test]
    #[cfg(windows)]
    fn opens_local_files() {
        check(r"C:\My Pages\a.html", "file:///C:/My%20Pages/a.html");
    }
}
