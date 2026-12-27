//! Addresses of web pages: which one a person writes, and what it belongs to.

use alloc::{format, string::String, vec, vec::Vec};
use evolos_protocol::{MAX_TEXT, is_in_site, is_site};

use crate::kept::is_part_of_an_order;

const SCHEME: &str = "https://";
/// Between the parts of a title.
const BREAKS: [&str; 5] = [" - ", " \u{2013} ", " | ", ": ", " \u{b7} "];
/// Stand before the end of a name in some countries, like in `bbc.co.uk`.
const GENERAL: [&str; 7] = ["ac", "co", "com", "edu", "gov", "net", "org"];
const MAX_NAME: usize = 40;

/// The address if the text is nothing else, with or without a word like "open".
pub(crate) fn typed(text: &str) -> Option<String> {
    let mut words = text.split_whitespace().filter(|word| {
        let plain = word.trim_matches(|letter: char| letter.is_ascii_punctuation());
        !is_part_of_an_order(&plain.to_lowercase())
    });
    let word = words.next().filter(|_| words.next().is_none())?;
    let word = word.trim_start_matches(['"', '\'', '(', '<']);
    let word = word.trim_end_matches(['"', '\'', ')', '>', '.', ',', '!', '?', ';', ':']);
    let address = match word.split_once("://") {
        Some((scheme, rest)) => {
            let mut web = ["http", "https"].iter();
            let is_web = web.any(|web| scheme.eq_ignore_ascii_case(web));
            whole(rest).filter(|_| is_web)?
        }
        None => whole(word)?,
    };
    let last = server(&address)?.rsplit('.').next()?;
    let is_end = last.starts_with("xn--") || last.bytes().all(|byte| byte.is_ascii_lowercase());
    (is_end && last.len() > 1).then_some(address)
}

/// The same address over a safe connection.
pub(crate) fn secure(address: &str) -> Option<String> {
    let (scheme, rest) = address.split_once("://")?;
    whole(rest).filter(|_| matches!(scheme, "http" | "https"))
}

/// What follows `https://`, with a server in small letters and a path.
fn whole(rest: &str) -> Option<String> {
    let end = rest.find(['/', '?', '#']).unwrap_or(rest.len());
    let (server, path) = rest.split_at(end);
    let server = server.to_ascii_lowercase();
    let mut address = format!("{SCHEME}{server}");
    if !path.starts_with('/') {
        address.push('/');
    }
    for byte in path.bytes() {
        if byte.is_ascii_graphic() {
            address.push(byte.into());
        } else {
            address += &format!("%{byte:02X}");
        }
    }
    (is_site(&server) && address.len() <= MAX_TEXT).then_some(address)
}

pub(crate) fn server(address: &str) -> Option<&str> {
    let rest = address.strip_prefix(SCHEME)?;
    let server = rest.split(['/', '?', '#']).next()?;
    is_site(server).then_some(server)
}

/// What a person agrees to: the server without `www`, and all below it.
pub(crate) fn site(address: &str) -> Option<&str> {
    let server = server(address)?;
    let without = server.strip_prefix("www.");
    Some(without.filter(|name| is_site(name)).unwrap_or(server))
}

pub(crate) fn is_on(address: &str, sites: &[String]) -> bool {
    let server = server(address);
    server.is_some_and(|server| sites.iter().any(|site| is_in_site(server, site)))
}

/// As the header shows it.
pub(crate) fn shown(address: &str) -> &str {
    let rest = address.strip_prefix(SCHEME).unwrap_or(address);
    rest.strip_suffix('/').unwrap_or(rest)
}

fn is_start(address: &str) -> bool {
    !shown(address).contains(['/', '?', '#'])
}

/// The word that people call the site, like `amazon` in `amazon.co.uk`.
fn word(site: &str) -> &str {
    let mut labels = site.rsplit('.').skip(1);
    let first = labels.next().unwrap_or(site);
    let is_general = GENERAL.contains(&first);
    labels.next().filter(|_| is_general).unwrap_or(first)
}

/// What the view is called in the menu.
pub(crate) fn name(address: &str, title: &str) -> String {
    let site = site(address).unwrap_or(address);
    let word = word(site);
    let plain = |text: &str| -> String {
        let letters = text.chars().filter(|letter| letter.is_alphanumeric());
        letters.flat_map(char::to_lowercase).collect()
    };
    let mut parts = vec![title];
    for text in BREAKS {
        parts = parts.iter().flat_map(|part| part.split(text)).collect();
    }
    let parts: Vec<&str> = parts.iter().map(|part| part.trim()).collect();
    let mut parts = parts.into_iter().filter(|part| !part.is_empty());
    let name = if is_start(address) {
        let names = [plain(word), plain(site)];
        parts.find(|part| names.contains(&plain(part)))
    } else {
        parts.next()
    };
    match name {
        Some(name) => {
            let name: String = name.chars().take(MAX_NAME).collect();
            name.trim().into()
        }
        None => {
            let mut letters = word.chars();
            let first = letters.next().map(|letter| letter.to_ascii_uppercase());
            first.into_iter().chain(letters).collect()
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_address_alone_is_understood() {
        for (text, address) in [
            ("example.com", "https://example.com/"),
            ("Open www.Example.com!", "https://www.example.com/"),
            ("öffne mir bitte example.co.uk", "https://example.co.uk/"),
            ("http://example.com", "https://example.com/"),
            ("HTTPS://example.com/A?b=C#d", "https://example.com/A?b=C#d"),
            ("example.com?a", "https://example.com/?a"),
            ("example.com/ä", "https://example.com/%C3%A4"),
            ("xn--bcher-kva.example", "https://xn--bcher-kva.example/"),
        ] {
            assert_eq!(typed(text).as_deref(), Some(address), "{text}");
        }
        for text in [
            "",
            "open",
            "hello",
            "e.g.",
            "3.5",
            "1.2.3.4",
            "me@example.com",
            "ftp://example.com",
            "example.com:81",
            "user@example.com/x",
            "https://api.mistral.ai/v1/models",
            "what is example.com",
            "example.com and example.org",
            "router/setup",
            &format!("example.com/{}", "x".repeat(MAX_TEXT)),
        ] {
            assert_eq!(typed(text), None, "{text}");
        }
    }

    #[test]
    fn a_link_never_leads_to_an_open_connection() {
        let address = Some("https://example.com/a".into());
        assert_eq!(secure("http://example.com/a"), address);
        assert_eq!(secure("https://example.com/a"), address);
        for address in ["mailto:a@example.com", "file:///a", "http://10.0.0.1/", ""] {
            assert_eq!(secure(address), None, "{address}");
        }
    }

    #[test]
    fn a_site_is_the_server_without_www() {
        assert_eq!(site("https://www.example.com/a"), Some("example.com"));
        assert_eq!(site("https://a.example.com?b"), Some("a.example.com"));
        assert_eq!(site("https://www.com/"), Some("www.com"));
        assert_eq!(site("http://example.com/"), None);
        assert_eq!(shown("https://example.com/"), "example.com");
        assert_eq!(shown("https://example.com/a/"), "example.com/a");
    }

    #[test]
    fn a_page_gets_a_name_that_people_say() {
        for (address, title, expected) in [
            ("https://www.amazon.de/", "Low prices every day", "Amazon"),
            (
                "https://blue-planet.example/",
                "Blue Planet: maps",
                "Blue Planet",
            ),
            ("https://bbc.co.uk/", "", "Bbc"),
            ("https://bbc.co.uk/", "Home | BBC", "BBC"),
            ("https://en.wikipedia.org/", "x", "Wikipedia"),
            (
                "https://en.wikipedia.org/wiki/Rust",
                "Rust (language) - Wikipedia",
                "Rust (language)",
            ),
            ("https://a.example/b", " - ", "A"),
            (
                "https://a.example/b",
                &"x".repeat(99),
                &"x".repeat(MAX_NAME),
            ),
        ] {
            assert_eq!(name(address, title), expected, "{address} {title}");
        }
    }
}
