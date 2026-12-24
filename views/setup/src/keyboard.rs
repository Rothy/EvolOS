//! What a key writes or changes in a text.

use evolos_actions::Layout;
use evolos_elements::editor::Edit;
use evolos_protocol::{Key, keys};

/// Keys whose letters need no table: usage of the first one, then the letters
/// alone, with Shift and with the right Alt key.
type Row = (u8, &'static str, &'static str, &'static str);

const US: &[Row] = &[
    (
        keys::A,
        "abcdefghijklmnopqrstuvwxyz",
        "ABCDEFGHIJKLMNOPQRSTUVWXYZ",
        "",
    ),
    (keys::DIGIT_1, "1234567890", "!@#$%^&*()", ""),
    (0x2D, "-=[]\\\\;'`,./", "_+{}||:\"~<>?", ""),
    (0x64, "\\", "|", ""),
];

/// Without dead keys: every key writes at once.
const GERMAN: &[Row] = &[
    (
        keys::A,
        "abcdefghijklmnopqrstuvwxzy",
        "ABCDEFGHIJKLMNOPQRSTUVWXZY",
        "    €           @         ",
    ),
    (keys::DIGIT_1, "1234567890", "!\"§$%&/()=", " ²³   {[]}"),
    (0x2D, "ß´ü+##öä^,.-", "?`Ü*''ÖÄ°;:_", "\\  ~        "),
    (0x64, "<", ">", "|"),
];

const KEYPAD: Row = (0x54, "/*-+\n1234567890", "/*-+\n1234567890", "");

/// What a key does in a text field.
pub fn edit(layout: Layout, key: Key) -> Option<Edit> {
    let word = key.control;
    Some(match key.usage {
        keys::BACKSPACE => Edit::Backspace { word },
        keys::DELETE => Edit::Delete { word },
        keys::LEFT => Edit::Left { word },
        keys::RIGHT => Edit::Right { word },
        keys::UP => Edit::Up,
        keys::DOWN => Edit::Down,
        keys::HOME => Edit::Home,
        keys::END => Edit::End,
        _ => Edit::Insert(letter(layout, key)?),
    })
}

pub fn letter(layout: Layout, key: Key) -> Option<char> {
    const DECIMAL_KEY: u8 = 0x63;
    // Control and the left Alt key together mean the right one on Windows.
    let third = key.alt_graph || key.control && key.alt;
    if (key.control || key.alt) && !third {
        return None;
    }
    if key.usage == keys::SPACE {
        return Some(' ');
    }
    let (rows, decimal) = match layout {
        Layout::Us => (US, '.'),
        Layout::German => (GERMAN, ','),
    };
    if key.usage == DECIMAL_KEY {
        return Some(decimal);
    }
    rows.iter().chain([&KEYPAD]).find_map(|row| {
        let (first, plain, shifted, alternative) = *row;
        let index = usize::from(key.usage.checked_sub(first)?);
        if third && !alternative.is_empty() {
            return alternative
                .chars()
                .nth(index)
                .filter(|&letter| letter != ' ');
        }
        let letter = plain.chars().nth(index)?;
        let caps_lock = key.caps_lock && letter.is_alphabetic() && letter != 'ß';
        if key.shift != caps_lock {
            shifted.chars().nth(index)
        } else {
            Some(letter)
        }
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::string::String;

    fn write(layout: Layout, usages: &[u8], key: Key) -> String {
        usages
            .iter()
            .filter_map(|&usage| letter(layout, Key { usage, ..key }))
            .collect()
    }

    const PLAIN: Key = Key {
        usage: 0,
        shift: false,
        control: false,
        alt: false,
        alt_graph: false,
        caps_lock: false,
    };
    const SHIFT: Key = Key {
        shift: true,
        ..PLAIN
    };
    const ALT_GRAPH: Key = Key {
        alt_graph: true,
        ..PLAIN
    };

    #[test]
    fn rows_have_a_letter_for_every_key() {
        for (_, plain, shifted, alternative) in US.iter().chain(GERMAN) {
            let count = plain.chars().count();
            assert_eq!(shifted.chars().count(), count, "{plain}");
            assert!([0, count].contains(&alternative.chars().count()), "{plain}");
        }
    }

    #[test]
    fn german_keyboards_differ() {
        let usages = [keys::Z, 0x1C, 0x2F, 0x2D, 0x64];
        assert_eq!(write(Layout::Us, &usages, PLAIN), "zy[-\\");
        assert_eq!(write(Layout::German, &usages, PLAIN), "yzüß<");
        assert_eq!(write(Layout::German, &usages, SHIFT), "YZÜ?>");
        assert_eq!(
            write(Layout::German, &[0x14, 0x08, 0x24, 0x64], ALT_GRAPH),
            "@€{|"
        );
        assert_eq!(write(Layout::German, &[keys::A], ALT_GRAPH), "");
    }

    #[test]
    fn caps_lock_only_changes_letters() {
        let caps = Key {
            caps_lock: true,
            ..PLAIN
        };
        let usages = [keys::A, 0x33, keys::DIGIT_1, 0x2D];
        assert_eq!(write(Layout::German, &usages, caps), "AÖ1ß");
        let both = Key {
            shift: true,
            ..caps
        };
        assert_eq!(write(Layout::German, &usages, both), "aö!?");
    }

    #[test]
    fn shortcuts_write_nothing() {
        for key in [
            Key {
                control: true,
                ..PLAIN
            },
            Key { alt: true, ..PLAIN },
        ] {
            assert_eq!(write(Layout::Us, &[keys::A, keys::SPACE], key), "");
        }
        assert_eq!(write(Layout::Us, &[keys::F1, keys::UP, 0xFF, 0], PLAIN), "");
    }

    #[test]
    fn the_keypad_writes_digits() {
        let all: [u8; 16] = core::array::from_fn(|index| 0x54 + index as u8);
        assert_eq!(write(Layout::Us, &all, PLAIN), "/*-+\n1234567890.");
        assert_eq!(write(Layout::German, &all[15..], SHIFT), ",");
    }
}
