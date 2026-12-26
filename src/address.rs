// Copyright (C) 2026 PierrunoYT
// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission under GPLv3 section 7: see LICENSE-EXCEPTION.md.

use std::{borrow::Cow, net::Ipv4Addr};

use url::{Host, Position, Url};

use crate::settings::SearchEngine;

const VIEW_SOURCE: &str = "view-source:";

/// Turns address bar input into a URL to load: an address if it looks like one, otherwise a search.
/// Returns `None` for blank input.
pub fn resolve(input: &str, engine: SearchEngine) -> Option<String> {
    let input = input.trim();
    if input.is_empty() {
        return None;
    }
    let url = explicit_url(input).or_else(|| guessed_url(input)).unwrap_or_else(|| search(input, engine));
    Some(if cfg!(target_os = "macos") { escape_strictly(&url) } else { url.into() })
}

/// Escapes what the URL standard tolerates but RFC 3986 does not, such as a stray `%`. Older versions of
/// macOS reject such addresses, which wry answers with a panic.
fn escape_strictly(url: &Url) -> String {
    let mut escaped = url[..Position::BeforePath].to_owned();
    let mut rest = &url[Position::BeforePath..];
    let mut in_fragment = false;
    while let Some(char) = rest.chars().next() {
        let valid = match char {
            '%' => rest.as_bytes().get(1..3).is_some_and(|hex| hex.iter().all(u8::is_ascii_hexdigit)),
            '#' => !std::mem::replace(&mut in_fragment, true),
            _ => char.is_ascii_alphanumeric() || "-._~:/?@!$&'()*+,;=".contains(char),
        };
        let (current, next) = rest.split_at(char.len_utf8());
        if valid {
            escaped.push_str(current);
        } else {
            current.bytes().for_each(|byte| escaped.push_str(&format!("%{byte:02X}")));
        }
        rest = next;
    }
    escaped
}

/// Whether `resolve` opens this address rather than searching for it.
pub fn is_address(input: &str) -> bool {
    explicit_url(input).is_some()
}

/// Leaves out the user name and password, which do not belong in a file.
pub fn without_password(url: &str) -> Cow<'_, str> {
    // The parser does not look into the address of the page.
    if let Some(page) = url.strip_prefix(VIEW_SOURCE) {
        return match without_password(page) {
            Cow::Borrowed(_) => url.into(),
            Cow::Owned(page) => format!("{VIEW_SOURCE}{page}").into(),
        };
    }
    match Url::parse(url) {
        Ok(mut parsed) if !parsed.username().is_empty() || parsed.password().is_some() => {
            // Only fails for addresses that cannot have a password.
            let _ = parsed.set_password(None);
            let _ = parsed.set_username("");
            String::from(parsed).into()
        }
        _ => url.into(),
    }
}

/// Whether others in the network could read and change this page.
pub fn is_insecure(url: &str) -> bool {
    let Ok(url) = Url::parse(url) else { return false };
    let is_local = match url.host() {
        Some(Host::Domain(domain)) => domain == "localhost" || domain.ends_with(".localhost"),
        Some(Host::Ipv4(address)) => address.is_loopback(),
        Some(Host::Ipv6(address)) => address.is_loopback(),
        None => true,
    };
    url.scheme() == "http" && !is_local
}

/// Whether both addresses belong to the same site. Files and `data:` pages never do.
#[cfg(any(not(windows), test))]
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
    // `Url::port` leaves out port 80, as it is the default for HTTP.
    let authority = input.split(['/', '\\', '?', '#']).next()?;
    let has_port = authority
        .rsplit_once(':')
        .is_some_and(|(_, port)| !port.is_empty() && port.bytes().all(|byte| byte.is_ascii_digit()));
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

fn search(input: &str, engine: SearchEngine) -> Url {
    let (engine, query) = SearchEngine::named_in(input).unwrap_or((engine, input));
    let (address, parameter) = engine.address();
    Url::parse_with_params(address, [(parameter, query)]).expect("search URL is valid")
}

#[cfg(test)]
mod tests {
    use super::{SearchEngine, escape_strictly, is_insecure, resolve, same_origin, without_password};

    #[track_caller]
    fn check(input: &str, expected: &str) {
        assert_eq!(resolve(input, SearchEngine::default()).as_deref(), Some(expected), "input: {input}");
    }

    #[test]
    fn searches_with_the_chosen_engine() {
        for engine in SearchEngine::ALL {
            let (address, parameter) = engine.address();
            let expected = format!("{address}?{parameter}=a+%26+b");
            assert_eq!(resolve("a & b", engine), Some(expected));
            assert_eq!(resolve("example.com", engine).unwrap(), "https://example.com/");
        }
    }

    #[test]
    fn searches_once_with_a_named_engine() {
        check("@bing a & b", "https://www.bing.com/search?q=a+%26+b");
        check(" @Brave  example.com ", "https://search.brave.com/search?q=example.com");
        check("@startpage @bing x", "https://www.startpage.com/do/search?query=%40bing+x");
        // Without a text or a known name, this is what the user looks for.
        check("@bing", "https://duckduckgo.com/?q=%40bing");
        check("@rustlang news", "https://duckduckgo.com/?q=%40rustlang+news");
        check("mail @bing", "https://duckduckgo.com/?q=mail+%40bing");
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
        check("nas:80/a", "http://nas/a");
        check("example.com:80/a?b:c", "http://example.com/a?b:c");
        check("[::1]:80", "http://[::1]/");
        check("example.com/a:80", "https://example.com/a:80");
    }

    #[test]
    fn escapes_what_old_macos_rejects() {
        #[track_caller]
        fn check(input: &str, expected: &str) {
            assert_eq!(escape_strictly(&url::Url::parse(input).unwrap()), expected, "input: {input}");
        }
        check("http://example.com/foo%", "http://example.com/foo%25");
        check("http://example.com/%zz%2", "http://example.com/%25zz%252");
        check("http://example.com/%20?a=%C3%A4#%41", "http://example.com/%20?a=%C3%A4#%41");
        check("http://example.com/[a]|b?c={d}^e", "http://example.com/%5Ba%5D%7Cb?c=%7Bd%7D%5Ee");
        check("http://example.com/#a#b", "http://example.com/#a%23b");
        check("http://[::1]:8080/a?b=c&d=(e)", "http://[::1]:8080/a?b=c&d=(e)");
        check("about:blank", "about:blank");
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
    fn sees_through_names_that_look_local() {
        for url in ["http://a.test/", "http://localhost:x@a.test/", "http://localhost.a.test/", "http://10.0.0.1/"] {
            assert!(is_insecure(url), "{url}");
        }
        for url in ["https://a.test/", "http://localhost:3000/", "http://127.0.0.1/", "http://[::1]/", "about:blank", ""] {
            assert!(!is_insecure(url), "{url}");
        }
    }

    #[test]
    fn leaves_out_passwords() {
        for (url, expected) in [
            ("https://user:secret@a.test/b?c#d", "https://a.test/b?c#d"),
            ("https://user@a.test/", "https://a.test/"),
            ("view-source:https://user:secret@a.test/b", "view-source:https://a.test/b"),
            ("view-source:https://a.test/@b", "view-source:https://a.test/@b"),
            ("https://a.test/@b", "https://a.test/@b"),
            ("about:blank", "about:blank"),
        ] {
            assert_eq!(without_password(url), expected);
        }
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
        assert_eq!(resolve("  ", SearchEngine::default()), None);
    }

    #[test]
    #[cfg(windows)]
    fn opens_local_files() {
        check(r"C:\My Pages\a.html", "file:///C:/My%20Pages/a.html");
    }
}
