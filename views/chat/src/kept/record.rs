//! What the stick holds about one view.

use super::Kept;
use alloc::{format, string::String, vec::Vec};

/// Another version gets another number and is left alone.
const VERSION: &str = "evolos view 1";

pub(super) fn write(view: &Kept) -> Vec<u8> {
    let mut text = format!("{VERSION}\nname {}\n", view.name);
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
    if lines.next()? != VERSION {
        return None;
    }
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
            "last" => view.last = value.parse().ok()?,
            "opened" => view.opened = value.split(' ').filter_map(day).collect(),
            _ => {}
        }
    }
    (!view.name.is_empty()).then_some(view)
}

fn day(text: &str) -> Option<(u64, u32)> {
    let (day, times) = text.split_once(':')?;
    Some((day.parse().ok()?, times.parse().ok()?))
}

pub(super) fn one_line(text: &str) -> String {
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
