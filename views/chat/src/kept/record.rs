//! What the stick holds about one view.

use super::Kept;
use crate::web::{is_on, secure};
use alloc::{format, string::String, vec::Vec};
use evolos_protocol::is_site;

/// Another version gets another number and is left alone.
const VERSION: &str = "evolos view 1";
/// An EvolOS without web pages leaves these alone.
const PAGE_VERSION: &str = "evolos page 1";

pub(super) fn write(view: &Kept) -> Vec<u8> {
    let version = view.address.as_ref().map_or(VERSION, |_| PAGE_VERSION);
    let mut text = format!("{version}\nname {}\n", view.name);
    if let Some(address) = &view.address {
        text += &format!("address {address}\n");
    }
    for site in &view.sites {
        text += &format!("site {site}\n");
    }
    if view.has_scripts {
        text += "scripts on\n";
    }
    if view.has_cookies {
        text += "cookies on\n";
    }
    if !view.icon.is_empty() {
        text += &format!("icon {}\n", view.icon);
    }
    if let Some(entry) = &view.entry {
        text += &format!("entry {entry}\n");
    }
    text += &format!("last {}\nopened", view.last);
    for (day, times) in &view.opened {
        text += &format!(" {day}:{times}");
    }
    text += "\n\n";
    text += &view.text;
    text.into_bytes()
}

/// Lines that this version does not know are left out.
pub(super) fn read(data: &[u8]) -> Option<Kept> {
    let text = core::str::from_utf8(data).ok()?;
    let (head, text) = text.split_once("\n\n")?;
    let mut lines = head.lines();
    let is_page = match lines.next()? {
        VERSION => false,
        PAGE_VERSION => true,
        _ => return None,
    };
    let mut view = Kept {
        text: text.into(),
        is_saved: true,
        ..Kept::default()
    };
    for line in lines {
        let (key, value) = line.split_once(' ').unwrap_or((line, ""));
        match key {
            "name" => view.name = one_line(value),
            "icon" => view.icon = one_line(value),
            "entry" => view.entry = Some(one_line(value)),
            "address" if is_page => view.address = Some(value.into()),
            "site" if is_page && is_site(value) => view.sites.push(value.into()),
            "scripts" if is_page => view.has_scripts = value == "on",
            "cookies" if is_page => view.has_cookies = value == "on",
            "last" => view.last = value.parse().ok()?,
            "opened" => view.opened = value.split(' ').filter_map(day).collect(),
            _ => {}
        }
    }
    let is_good = view.address.as_ref().map_or(!is_page, |address| {
        secure(address).as_ref() == Some(address) && is_on(address, &view.sites)
    });
    (is_good && !view.name.is_empty()).then_some(view)
}

fn day(text: &str) -> Option<(u64, u32)> {
    let (day, times) = text.split_once(':')?;
    Some((day.parse().ok()?, times.parse().ok()?))
}

pub(crate) fn one_line(text: &str) -> String {
    let blank = |letter: char| if letter.is_control() { ' ' } else { letter };
    let text: String = text.chars().map(blank).collect();
    text.trim().into()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_view_reads_as_it_was_written() {
        let view = Kept {
            name: "Shopping list".into(),
            icon: "🛒".into(),
            entry: Some("list".into()),
            text: "{\"title\":\"Shopping list\"}\n\nmore".into(),
            last: 1_798_124_640_000,
            opened: [(20_811, 3), (20_812, 1)].into(),
            is_saved: true,
            ..Kept::default()
        };
        assert_eq!(read(&write(&view)), Some(view));
        let page = Kept {
            name: "Example".into(),
            address: Some("https://www.example.com/a?b".into()),
            sites: ["example.com".into(), "files.example".into()].into(),
            has_scripts: true,
            has_cookies: true,
            is_saved: true,
            ..Kept::default()
        };
        assert_eq!(read(&write(&page)), Some(page));
    }

    #[test]
    fn a_page_opens_only_what_a_person_agreed_to() {
        let read = |lines: &str| {
            read(
                format!(
                    "evolos page 1
name A
{lines}

"
                )
                .as_bytes(),
            )
        };
        let page = read(
            "address https://a.example/
site a.example
site 10.0.0.1",
        )
        .unwrap();
        assert_eq!(page.sites, ["a.example"]);
        assert!(
            !page.has_scripts && !page.has_cookies,
            "an older EvolOS says nothing about them"
        );
        for lines in [
            "site a.example",
            "address https://a.example/",
            "address https://a.example/
site b.example",
            "address http://a.example/
site a.example",
            "address https://10.0.0.1/
site 10.0.0.1",
            "address a.example
site a.example",
        ] {
            assert_eq!(read(lines), None, "{lines}");
        }
        let old = b"evolos view 1
name A
address https://a.example/

{}";
        assert_eq!(super::read(old).unwrap().address, None);
    }

    #[test]
    fn nothing_on_the_stick_can_do_harm() {
        let broken: [&[u8]; 6] = [
            b"",
            b"evolos view 1",
            b"evolos view 1\n\n{}",
            b"evolos view 2\nname A\n\n{}",
            b"evolos view 1\nname A\nlast soon\n\n{}",
            &[0xFF; 40],
        ];
        for data in broken {
            assert_eq!(read(data), None);
        }
        let odd = b"evolos view 1\nname A\x07B\ncolor red\nopened 1:2 x 3: :4 9\n\n{}";
        let view = read(odd).unwrap();
        assert_eq!((&view.name[..], &view.text[..]), ("A B", "{}"));
        assert_eq!(view.opened, [(1, 2)]);
    }
}
