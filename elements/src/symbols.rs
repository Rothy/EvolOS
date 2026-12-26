//! The font for symbols and emojis. `assets/symbols.py` builds it.

pub const FILE: &[u8] = include_bytes!("../assets/Symbols.ttf");

/// The number of a symbol in the font. Looks into the file itself, because
/// reading the whole font takes time and most texts have no symbols.
pub fn index(letter: char) -> Option<u16> {
    let letter = u32::from(letter);
    let mut tables = (0..usize::from(short(4)?)).map(|index| 12 + 16 * index);
    let letters = tables.find(|place| FILE.get(*place..place + 4) == Some(b"cmap"))?;
    let letters = long(letters + 8)? as usize;
    let table = letters + long(letters + 8)? as usize;
    // Each group has its first and last letter and the number of the first.
    let group = |index: usize, part: usize| long(table + 16 + 12 * index + 4 * part);
    let (mut from, mut to) = (0, long(table + 12)? as usize);
    while from < to {
        let middle = (from + to) / 2;
        let first = group(middle, 0)?;
        if letter < first {
            to = middle;
        } else if letter > group(middle, 1)? {
            from = middle + 1;
        } else {
            return u16::try_from(group(middle, 2)? + letter - first).ok();
        }
    }
    None
}

fn short(place: usize) -> Option<u16> {
    let bytes = FILE.get(place..place + 2)?;
    Some(u16::from_be_bytes(bytes.try_into().ok()?))
}

fn long(place: usize) -> Option<u32> {
    let bytes = FILE.get(place..place + 4)?;
    Some(u32::from_be_bytes(bytes.try_into().ok()?))
}

#[cfg(test)]
mod tests {
    use super::*;
    use fontdue::{Font, FontSettings};

    #[test]
    fn the_file_and_the_font_agree() {
        let font = Font::from_bytes(FILE, FontSettings::default()).unwrap();
        let mut count = 0;
        for letter in (0..0x2_0000).filter_map(char::from_u32) {
            let expected = font.lookup_glyph_index(letter);
            assert_eq!(index(letter).unwrap_or(0), expected, "{letter}");
            count += usize::from(expected != 0);
        }
        assert_eq!(count, font.chars().len());
        assert!(count > 1000);
    }
}
