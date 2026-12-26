//! Letters as pictures, and where lines of text break.

use alloc::{collections::BTreeMap, string::ToString, vec::Vec};
use core::ops::Range;
use fontdue::{Font, FontSettings};
use libm::roundf;

use crate::{content::Align, paint::Shape, style::CLOCK};

const MONO: &[u8] = include_bytes!("../assets/AtkinsonHyperlegibleMono-Regular.ttf");

/// Height of a capital letter, as a part of the font size.
const CAPITAL: f32 = 0.67;

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Face {
    Regular,
    Bold,
    Mono,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct Style {
    pub face: Face,
    /// In pixels.
    pub size: u16,
}

#[derive(Default)]
pub struct Glyph {
    pub advance: f32,
    pub left: i32,
    /// Distance from the baseline to the upper edge.
    pub top: i32,
    pub width: i32,
    pub height: i32,
    /// From 0 to 255 for each pixel.
    pub coverage: Vec<u8>,
}

/// The default has no faces and only fills a gap.
#[derive(Default)]
pub struct Fonts {
    faces: Vec<Font>,
    /// The monospaced face with finer curves, as soon as large text needs it.
    large: Option<Font>,
    glyphs: BTreeMap<(Style, u16), Glyph>,
}

impl Fonts {
    pub fn new() -> Self {
        let files: [&[u8]; 3] = [
            include_bytes!("../assets/AtkinsonHyperlegibleNext-Regular.ttf"),
            include_bytes!("../assets/AtkinsonHyperlegibleNext-Bold.ttf"),
            MONO,
        ];
        Fonts {
            faces: files.iter().map(|file| load(file, 20)).collect(),
            ..Fonts::default()
        }
    }

    /// Letters the font does not know become a box, but emojis disappear.
    pub fn glyph(&mut self, style: Style, letter: char) -> &Glyph {
        const NOTHING: u16 = u16::MAX;
        let font = &self.faces[style.face as usize];
        let index = match font.lookup_glyph_index(letter) {
            0 if is_silent(letter) => NOTHING,
            index => index,
        };
        let is_large = style.face == Face::Mono && style.size > 40;
        let font = if is_large && index != NOTHING {
            self.large.get_or_insert_with(|| load(MONO, CLOCK))
        } else {
            font
        };
        self.glyphs.entry((style, index)).or_insert_with(|| {
            if index == NOTHING {
                return Glyph::default();
            }
            let (metrics, coverage) = font.rasterize_indexed(index, style.size.into());
            Glyph {
                advance: metrics.advance_width,
                left: metrics.xmin,
                top: metrics.ymin + metrics.height as i32,
                width: metrics.width as i32,
                height: metrics.height as i32,
                coverage,
            }
        })
    }

    /// Text for a letter that cannot be shown as it is.
    pub fn replacement(&self, face: Face, letter: char) -> Option<&'static str> {
        match letter {
            '\t' => return Some("    "),
            '\r' => return Some(""),
            _ if self.faces[face as usize].lookup_glyph_index(letter) != 0 => return None,
            _ => {}
        }
        Some(match letter {
            '✅' | '✓' | '✔' | '☑' => "[yes]",
            '❌' | '✗' | '✘' | '✖' | '❎' => "[no]",
            '⚠' => "[!]",
            '→' | '➜' | '➡' | '➔' | '⟶' => "->",
            '←' | '⬅' => "<-",
            '↔' => "<->",
            '⇒' => "=>",
            '≤' => "<=",
            '≥' => ">=",
            '≠' => "!=",
            '≈' => "~",
            '−' | '‐' | '‑' | '─' => "-",
            '│' => "|",
            '├' | '└' | '┌' | '┐' | '┘' | '┼' => "+",
            '●' | '○' | '■' | '□' | '▪' | '◦' | '‣' => "•",
            '★' | '☆' | '⭐' => "*",
            '\u{2000}'..='\u{200A}' | '\u{202F}' | '\u{205F}' => " ",
            _ if is_silent(letter) => "",
            _ => return None,
        })
    }

    pub fn width(&mut self, style: Style, text: &str) -> f32 {
        text.chars()
            .map(|letter| self.glyph(style, letter).advance)
            .sum()
    }

    /// How far the baseline is below the middle of a text.
    pub fn below_middle(&mut self, style: Style, _text: &str) -> i32 {
        roundf(f32::from(style.size) * CAPITAL / 2.0) as i32
    }

    /// A text that begins, ends or has its center at `x`, with the middle of
    /// its letters at `y`.
    pub fn line(
        &mut self,
        (x, y): (f32, f32),
        align: Align,
        style: Style,
        color: u32,
        text: &str,
    ) -> Shape {
        let width = self.width(style, text);
        let left = match align {
            Align::Start => x,
            Align::Center => x - width / 2.0,
            Align::End => x - width,
        };
        Shape::Text {
            x: roundf(left) as i32,
            baseline: roundf(y) as i32 + self.below_middle(style, text),
            style,
            color,
            text: text.to_string(),
        }
    }
}

/// Curves are smooth up to `size`.
fn load(file: &[u8], size: u16) -> Font {
    let settings = FontSettings {
        scale: size.into(),
        ..FontSettings::default()
    };
    Font::from_bytes(file, settings).expect("a font file")
}

/// Emojis, and letters that only control others.
fn is_silent(letter: char) -> bool {
    matches!(
        u32::from(letter),
        0x1F000..=0x1FAFF
            | 0x2600..=0x27BF
            | 0xAD
            | 0x200B..=0x200F
            | 0x202A..=0x202E
            | 0x2060..=0x2064
            | 0xFE00..=0xFE0F
            | 0xFEFF
    )
}

pub fn is_visible(text: &str) -> bool {
    !text
        .chars()
        .all(|letter| letter.is_whitespace() || is_silent(letter))
}

/// Splits letters with their widths into lines. A line breaks after a space if
/// possible. Spaces at its end may stick out.
pub fn wrap(letters: &[(char, f32)], limit: f32) -> Vec<Range<usize>> {
    let mut lines = Vec::new();
    let mut start = 0;
    let mut space = None;
    let mut width = 0.0;
    for (index, &(letter, advance)) in letters.iter().enumerate() {
        if letter == '\n' {
            lines.push(start..index);
            (start, space, width) = (index + 1, None, 0.0);
            continue;
        }
        if letter != ' ' && width + advance > limit && index > start {
            let next = space.unwrap_or(index);
            lines.push(start..next);
            start = next;
            space = None;
            width = letters[start..index].iter().map(|(_, width)| width).sum();
        }
        width += advance;
        if letter == ' ' {
            space = Some(index + 1);
        }
    }
    lines.push(start..letters.len());
    lines
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::string::String;

    fn lines(text: &str, limit: f32) -> Vec<String> {
        let letters: Vec<(char, f32)> = text.chars().map(|letter| (letter, 1.0)).collect();
        wrap(&letters, limit)
            .into_iter()
            .map(|line| letters[line].iter().map(|(letter, _)| letter).collect())
            .collect()
    }

    #[test]
    fn lines_break_after_words() {
        assert_eq!(lines("one two three", 8.0), ["one two ", "three"]);
        assert_eq!(lines("one two", 7.0), ["one two"]);
        assert_eq!(lines("one\n\ntwo\n", 9.0), ["one", "", "two", ""]);
        assert_eq!(lines("", 9.0), [""]);
    }

    #[test]
    fn long_words_break_anywhere() {
        assert_eq!(lines("a bcdefgh", 4.0), ["a ", "bcde", "fgh"]);
        assert_eq!(lines("abc", 0.0), ["a", "b", "c"]);
    }

    #[test]
    fn emojis_take_no_place_but_other_missing_letters_do() {
        let mut fonts = Fonts::new();
        let style = Style {
            face: Face::Regular,
            size: 20,
        };
        assert_eq!(fonts.width(style, "😀❤️"), 0.0);
        assert!(fonts.width(style, "漢") > 0.0);
    }

    #[test]
    fn all_letters_of_the_keyboards_exist() {
        let fonts = Fonts::new();
        for letter in "äöüÄÖÜß€§°²³´`~|\\{}[]@^'\"<>".chars() {
            assert_ne!(fonts.faces[0].lookup_glyph_index(letter), 0, "{letter}");
        }
    }
}
