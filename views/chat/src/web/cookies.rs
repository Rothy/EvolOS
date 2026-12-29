//! The cookies of one page that a person keeps. They stay in memory, so they
//! are gone when EvolOS ends, and no other page gets them.

use alloc::{format, string::String, vec::Vec};
use evolos_protocol::{MAX_COOKIES, is_in_site};

use super::address::server;

const MOST: usize = 100;
const LONGEST: usize = 4096;
/// Without a clock, only what ends before this is over: 2020.
const PAST: u64 = 1_577_836_800_000;
const DAY: u64 = 86_400_000;
const MONTHS: [&str; 12] = [
    "jan", "feb", "mar", "apr", "may", "jun", "jul", "aug", "sep", "oct", "nov", "dec",
];

/// Who asks for something.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum By {
    /// A page of the same site, or the person.
    Own,
    /// A page of another site leads here.
    Link,
    /// A form on a page of another site sends something here.
    Foreign,
    Script,
}

/// How far a cookie goes along if another site leads here.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Reach {
    Never,
    Links,
    Always,
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct Cookie {
    name: String,
    value: String,
    domain: String,
    /// Not for what is below the domain.
    is_alone: bool,
    path: String,
    is_hidden: bool,
    reach: Reach,
    /// In milliseconds since 1970.
    end: Option<u64>,
}

impl Cookie {
    /// Reads what a server or a script sets for the page at `address`. The
    /// person allowed cookies for `site` and what is below it.
    fn read(text: &str, address: &str, site: &str, now: Option<u64>) -> Option<Cookie> {
        if text.len() > LONGEST || text.chars().any(char::is_control) {
            return None;
        }
        let own = server(address).filter(|own| is_in_site(own, site))?;
        let mut parts = text.split(';');
        let (name, value) = parts.next()?.split_once('=')?;
        let mut cookie = Cookie {
            name: name.trim().into(),
            value: value.trim().into(),
            domain: own.into(),
            is_alone: true,
            path: folder(address).into(),
            is_hidden: false,
            reach: Reach::Links,
            end: None,
        };
        let mut is_safe = false;
        let mut age = None;
        for part in parts {
            let (key, value) = part.split_once('=').unwrap_or((part, ""));
            let value = value.trim();
            match &*key.trim().to_ascii_lowercase() {
                "domain" if !value.is_empty() => {
                    let domain = value.trim_start_matches('.').to_ascii_lowercase();
                    if !is_in_site(own, &domain) {
                        return None;
                    }
                    // A larger one would lead out of what the person allowed.
                    let is_inside = is_in_site(&domain, site);
                    cookie.domain = if is_inside { domain } else { site.into() };
                    cookie.is_alone = false;
                }
                "path" if value.starts_with('/') => cookie.path = value.into(),
                "secure" => is_safe = true,
                "httponly" => cookie.is_hidden = true,
                "samesite" => {
                    cookie.reach = match &*value.to_ascii_lowercase() {
                        "none" => Reach::Always,
                        "strict" => Reach::Never,
                        _ => Reach::Links,
                    }
                }
                "max-age" => {
                    // Without a clock, it stays until EvolOS ends.
                    age = value.parse::<i64>().ok().map(|seconds| {
                        let long = u64::try_from(seconds).unwrap_or(0).saturating_mul(1000);
                        match (long, now) {
                            (0, _) => Some(0),
                            (_, now) => now.map(|now| now.saturating_add(long)),
                        }
                    });
                }
                "expires" => cookie.end = date(value),
                _ => {}
            }
        }
        cookie.end = age.unwrap_or(cookie.end);
        let is_whole = cookie.is_alone && cookie.path == "/";
        let is_good = !cookie.name.is_empty()
            && (!cookie.name.starts_with("__Secure-") || is_safe)
            && (!cookie.name.starts_with("__Host-") || is_safe && is_whole);
        is_good.then_some(cookie)
    }

    fn is_for(&self, server: &str, path: &str) -> bool {
        let is_there = if self.is_alone {
            server == self.domain
        } else {
            is_in_site(server, &self.domain)
        };
        let below = path.strip_prefix(&*self.path);
        let is_below = below
            .is_some_and(|it| it.is_empty() || self.path.ends_with('/') || it.starts_with('/'));
        is_there && is_below
    }

    fn is_over(&self, now: Option<u64>) -> bool {
        self.end.is_some_and(|end| end <= now.unwrap_or(PAST))
    }
}

fn path(address: &str) -> &str {
    let rest = address.split_once("://").map_or("", |(_, rest)| rest);
    let path = rest.find('/').map_or("/", |start| &rest[start..]);
    path.split(['?', '#']).next().unwrap_or("/")
}

/// What the cookies of an address are for if they do not say it.
fn folder(address: &str) -> &str {
    match path(address).rsplit_once('/') {
        Some((folder, _)) if !folder.is_empty() => folder,
        _ => "/",
    }
}

/// A date like `Wed, 21 Oct 2026 07:28:00 GMT`, also in older forms.
fn date(text: &str) -> Option<u64> {
    let (mut day, mut month, mut year, mut time) = (None, None, None, None);
    for word in text.split([' ', ',', '-']).filter(|word| !word.is_empty()) {
        let start = word.get(..3).unwrap_or("").to_ascii_lowercase();
        if word.contains(':') {
            let mut parts = word.split(':').map(|part| part.parse::<u64>().ok());
            time = Some((parts.next()??, parts.next()??, parts.next()??));
        } else if let Some(place) = MONTHS.iter().position(|month| *month == start) {
            month = Some(place as u64 + 1);
        } else if let Ok(number) = word.parse::<u64>() {
            match (day, year) {
                (None, _) => day = Some(number),
                (_, None) => year = Some(number),
                _ => {}
            }
        }
    }
    let year = match year? {
        short @ 0..70 => short + 2000,
        short @ 70..100 => short + 1900,
        year => year,
    };
    let (month, day, (hour, minute, second)) = (month?, day?, time?);
    let is_real = (1601..=9999).contains(&year)
        && (1..=31).contains(&day)
        && hour < 24
        && minute < 60
        && second < 61;
    if !is_real {
        return None;
    }
    if year < 1970 {
        return Some(0);
    }
    // The year begins in March here, so the odd day is at its end.
    let (year, month) = match month {
        1 | 2 => (year - 1, month + 9),
        _ => (year, month - 3),
    };
    let days = year * 365 + year / 4 - year / 100 + year / 400 + (month * 153 + 2) / 5 + day - 1;
    let days = days.saturating_sub(719_468);
    Some(days * DAY + (hour * 3600 + minute * 60 + second) * 1000)
}

#[derive(Debug, Default)]
pub(crate) struct Cookies(Vec<Cookie>);

impl Cookies {
    /// Returns whether anything changed.
    pub fn set(&mut self, text: &str, address: &str, site: &str, now: Option<u64>, by: By) -> bool {
        let Some(new) = Cookie::read(text, address, site, now) else {
            return false;
        };
        let is_script = by == By::Script;
        let is_same =
            |it: &Cookie| (&it.name, &it.domain, &it.path) == (&new.name, &new.domain, &new.path);
        let old = self.0.iter().position(is_same);
        let is_guarded = old.is_some_and(|place| self.0[place].is_hidden) || new.is_hidden;
        if is_script && is_guarded {
            return false;
        }
        if new.is_over(now) {
            return old.map(|place| self.0.remove(place)).is_some();
        }
        match old {
            Some(place) => self.0[place] = new,
            None => {
                if self.0.len() == MOST {
                    self.0.remove(0);
                }
                self.0.push(new);
            }
        }
        true
    }

    /// What goes along to this address, like `a=1; b=2`.
    pub fn of(&self, address: &str, site: &str, now: Option<u64>, by: By) -> String {
        let Some(server) = server(address).filter(|server| is_in_site(server, site)) else {
            return String::new();
        };
        let path = path(address);
        let mut found: Vec<&Cookie> = self.0.iter().collect();
        found.retain(|cookie| {
            let is_open = match by {
                By::Own => true,
                By::Link => cookie.reach != Reach::Never,
                By::Foreign => cookie.reach == Reach::Always,
                By::Script => !cookie.is_hidden,
            };
            is_open && !cookie.is_over(now) && cookie.is_for(server, path)
        });
        found.sort_by_key(|cookie| core::cmp::Reverse(cookie.path.len()));
        let mut text = String::new();
        for cookie in found {
            let next = format!("{}={}", cookie.name, cookie.value);
            if text.len() + next.len() + 2 > MAX_COOKIES {
                continue;
            }
            if !text.is_empty() {
                text += "; ";
            }
            text += &next;
        }
        text
    }

    /// Forgets everything of this site.
    pub fn forget(&mut self, site: &str) {
        self.0.retain(|cookie| !is_in_site(&cookie.domain, site));
    }
}

/// Where a page is that sends something.
pub(crate) fn origin(address: &str) -> String {
    server(address).map_or(String::new(), |server| format!("https://{server}"))
}

#[cfg(test)]
mod tests {
    use super::*;

    const PAGE: &str = "https://www.shop.example/a/b?c";
    const SITE: &str = "shop.example";
    /// 2026-12-28.
    const NOW: Option<u64> = Some(1_798_416_000_000);

    fn with(texts: &[&str]) -> Cookies {
        let mut cookies = Cookies::default();
        for text in texts {
            cookies.set(text, PAGE, SITE, NOW, By::Own);
        }
        cookies
    }

    fn at(cookies: &Cookies, address: &str) -> String {
        cookies.of(address, SITE, NOW, By::Own)
    }

    #[test]
    fn a_cookie_goes_only_where_it_belongs() {
        let cookies = with(&[
            "own=1",
            "all=2; Domain=.Shop.example; Path=/",
            "deep=3; path=/a/b",
        ]);
        assert_eq!(at(&cookies, PAGE), "deep=3; own=1; all=2");
        assert_eq!(at(&cookies, "https://www.shop.example/ab"), "all=2");
        assert_eq!(at(&cookies, "https://pay.shop.example/a/b"), "all=2");
        for other in ["https://badshop.example/a/b", "https://other.example/a/b"] {
            assert_eq!(at(&cookies, other), "");
        }
    }

    #[test]
    fn nobody_sets_cookies_for_others() {
        for text in [
            "a=1; Domain=other.example",
            "a=1; Domain=pay.shop.example",
            "a=1; Domain=xshop.example",
            "__Host-a=1; Secure; Path=/; Domain=shop.example",
            "__Host-a=1; Path=/",
            "__Secure-a=1",
            "a=1\r\nHost: x",
            "a=1\t2",
            "=1",
            "a",
            "",
        ] {
            assert_eq!(with(&[text]).0, [], "{text}");
        }
        let mut cookies = Cookies::default();
        let elsewhere = "https://other.example/";
        assert!(!cookies.set("a=1", elsewhere, SITE, NOW, By::Own));
        // Allowed was only the smaller site.
        let site = "www.shop.example";
        assert!(cookies.set("a=1; Domain=shop.example; Path=/", PAGE, site, NOW, By::Own));
        assert_eq!(at(&cookies, "https://pay.shop.example/"), "");
        assert_eq!(with(&["__Host-a=1; Secure; Path=/"]).0.len(), 1);
    }

    #[test]
    fn cookies_end() {
        for end in [
            "Max-Age=0",
            "Max-Age=-5",
            "Expires=Thu, 01 Jan 1970 00:00:00 GMT",
            "Expires=Sunday, 27-Dec-26 10:00:00 GMT",
            "Max-Age=0; Expires=Fri, 01 Jan 2100 00:00:00 GMT",
        ] {
            assert_eq!(with(&["a=1", &format!("a=2; {end}")]).0, [], "{end}");
        }
        let cookies = with(&[
            "a=1; Max-Age=60",
            "b=2; Expires=Tue, 29 Dec 2026 00:00:00 GMT",
        ]);
        assert_eq!(at(&cookies, PAGE), "a=1; b=2");
        let later = |seconds: u64| NOW.map(|now| now + seconds * 1000);
        assert_eq!(cookies.of(PAGE, SITE, later(61), By::Own), "b=2");
        assert_eq!(cookies.of(PAGE, SITE, later(86_401), By::Own), "");
        assert_eq!(date("Wed, 28 Dec 2026 00:00:00 GMT"), NOW);
        assert_eq!(date("Tue, 29 Feb 2000 00:00:01 GMT"), Some(951_782_401_000));
        for text in [
            "",
            "soon",
            "1 Jan 2027",
            "99 Jan 2027 00:00:00",
            "1 Jan 2027 1:2",
        ] {
            assert_eq!(date(text), None, "{text}");
        }
    }

    #[test]
    fn scripts_and_other_sites_get_less() {
        let mut cookies = with(&["login=1; HttpOnly", "open=2; SameSite=None", "color=3"]);
        assert_eq!(cookies.of(PAGE, SITE, NOW, By::Script), "open=2; color=3");
        assert_eq!(cookies.of(PAGE, SITE, NOW, By::Foreign), "open=2");
        for text in ["login=x", "login=; Max-Age=0", "new=1; HttpOnly"] {
            assert!(!cookies.set(text, PAGE, SITE, NOW, By::Script), "{text}");
        }
        assert!(cookies.set("color=4", PAGE, SITE, NOW, By::Script));
        assert_eq!(at(&cookies, PAGE), "login=1; open=2; color=4");
        cookies.forget(SITE);
        assert_eq!(cookies.0, []);
    }

    #[test]
    fn a_strict_cookie_stays_with_its_site() {
        let cookies = with(&["a=1; SameSite=Strict", "b=2; SameSite=Lax", "c=3"]);
        assert_eq!(cookies.of(PAGE, SITE, NOW, By::Link), "b=2; c=3");
        assert_eq!(cookies.of(PAGE, SITE, NOW, By::Foreign), "");
        assert_eq!(at(&cookies, PAGE), "a=1; b=2; c=3");
    }

    #[test]
    fn without_a_clock_a_login_still_works() {
        let mut cookies = Cookies::default();
        for text in [
            "a=1; Max-Age=60",
            "b=2; Expires=Tue, 29 Dec 2026 00:00:00 GMT",
        ] {
            assert!(cookies.set(text, PAGE, SITE, None, By::Own));
        }
        assert_eq!(cookies.of(PAGE, SITE, None, By::Own), "a=1; b=2");
        cookies.set("a=; Max-Age=0", PAGE, SITE, None, By::Own);
        cookies.set(
            "b=; Expires=Thu, 01 Jan 1970 00:00:00 GMT",
            PAGE,
            SITE,
            None,
            By::Own,
        );
        assert_eq!(cookies.0, []);
    }

    #[test]
    fn a_page_cannot_fill_the_memory() {
        let mut cookies = Cookies::default();
        for number in 0..200 {
            let text = format!("a{number}={}", "x".repeat(1000));
            cookies.set(&text, PAGE, SITE, NOW, By::Own);
        }
        assert_eq!(cookies.0.len(), MOST);
        assert!(at(&cookies, PAGE).len() <= MAX_COOKIES);
        let long = format!("a={}", "x".repeat(LONGEST));
        assert!(!cookies.set(&long, PAGE, SITE, NOW, By::Own));
    }
}
