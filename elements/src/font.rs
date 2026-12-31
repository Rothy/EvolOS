//! Letters as pictures, and where lines of text break.

use alloc::{collections::BTreeMap, string::String, vec::Vec};
use core::ops::Range;
use fontdue::{Font, FontSettings};
use libm::roundf;

use crate::{content::Align, emoji::AS_PICTURE, paint::Shape, style::CLOCK, symbols};

const FILES: [&[u8]; 3] = [
    include_bytes!("../assets/AtkinsonHyperlegibleNext-Regular.ttf"),
    include_bytes!("../assets/AtkinsonHyperlegibleNext-Bold.ttf"),
    include_bytes!("../assets/AtkinsonHyperlegibleMono-Regular.ttf"),
];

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

/// Larger letters would only cost memory.
const LARGEST: u16 = 1000;
/// From this size on, text needs finer curves.
const LARGE: u16 = 40;
/// Bytes of drawn letters that are kept.
const MOST_DRAWN: usize = 4 << 20;

#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
enum Source {
    Face,
    Symbols,
    /// Takes no place.
    Nothing,
}

/// The default has no faces and only fills a gap.
#[derive(Default)]
pub struct Fonts {
    faces: Vec<Font>,
    /// The same with finer curves, as soon as large text needs them.
    large: [Option<Font>; 3],
    glyphs: BTreeMap<(Style, Source, u16), Glyph>,
    /// Bytes in `glyphs`.
    drawn: usize,
}

impl Fonts {
    pub fn new() -> Self {
        Fonts {
            faces: FILES.iter().map(|file| load(file, 20)).collect(),
            ..Fonts::default()
        }
    }

    /// Letters that no font knows become a box, but emojis disappear.
    pub fn glyph(&mut self, style: Style, letter: char) -> &Glyph {
        let style = Style {
            size: style.size.clamp(1, LARGEST),
            ..style
        };
        let (source, index) = self.find(style.face, letter);
        let key = (style, source, index);
        if !self.glyphs.contains_key(&key) {
            let glyph = self.draw(style, source, index);
            if self.drawn > MOST_DRAWN {
                self.glyphs.clear();
                self.drawn = 0;
            }
            self.drawn += glyph.coverage.len();
            self.glyphs.insert(key, glyph);
        }
        &self.glyphs[&key]
    }

    fn find(&self, face: Face, letter: char) -> (Source, u16) {
        match self.faces[face as usize].lookup_glyph_index(letter) {
            0 => match symbols::index(letter) {
                Some(index) => (Source::Symbols, index),
                None if is_silent(letter) => (Source::Nothing, 0),
                None => (Source::Face, 0),
            },
            index => (Source::Face, index),
        }
    }

    fn draw(&mut self, style: Style, source: Source, index: u16) -> Glyph {
        let face = style.face as usize;
        let font = match source {
            Source::Nothing => return Glyph::default(),
            Source::Symbols => return symbols::draw(index, style.size),
            Source::Face if style.size > LARGE => {
                self.large[face].get_or_insert_with(|| load(FILES[face], CLOCK))
            }
            Source::Face => &self.faces[face],
        };
        let (metrics, coverage) = font.rasterize_indexed(index, style.size.into());
        Glyph {
            advance: metrics.advance_width,
            left: metrics.xmin,
            top: metrics.ymin + metrics.height as i32,
            width: metrics.width as i32,
            height: metrics.height as i32,
            coverage,
        }
    }

    /// Text for a letter that cannot be shown as it is.
    pub fn replacement(&self, face: Face, letter: char) -> Option<&'static str> {
        match letter {
            '\t' => return Some("    "),
            '\r' => return Some(""),
            _ => {}
        }
        match self.find(face, letter) {
            (Source::Face, 0) | (Source::Nothing, _) => instead(letter),
            _ => None,
        }
    }

    /// The letters that are drawn for a text.
    pub fn shown(&self, face: Face, text: &str) -> String {
        let mut shown = String::with_capacity(text.len());
        for letter in text.chars() {
            if letter == AS_PICTURE && shown.ends_with('❤') {
                shown.push(letter);
                continue;
            }
            match self.replacement(face, letter) {
                Some(instead) => shown.push_str(instead),
                None => shown.push(letter),
            }
        }
        shown
    }

    /// Splits a text into at most so many lines. The last one ends with `…`
    /// if there is more.
    pub fn lines(&mut self, style: Style, text: &str, limit: f32, most: usize) -> Vec<String> {
        let text = self.shown(style.face, text);
        let letters = text.chars();
        let letters: Vec<(char, f32)> = letters
            .map(|letter| (letter, self.glyph(style, letter).advance))
            .collect();
        let written = |range: Range<usize>| -> String {
            let letters = letters[range].iter();
            letters.map(|(letter, _)| letter).collect()
        };
        let ranges = wrap(&letters, limit);
        let mut lines: Vec<String> = Vec::new();
        for (index, range) in ranges.iter().take(most).enumerate() {
            if index + 1 < most || ranges.len() == most {
                lines.push(written(range.clone()));
                continue;
            }
            let mut width = self.glyph(style, '…').advance;
            let rest = letters[range.start..].iter();
            let fitting = rest.take_while(|(letter, advance)| {
                width += advance;
                *letter != '\n' && width <= limit
            });
            let line = written(range.start..range.start + fitting.count());
            lines.push([line.trim_end(), "…"].concat());
        }
        lines
    }

    pub fn width(&mut self, style: Style, text: &str) -> f32 {
        text.chars()
            .map(|letter| self.glyph(style, letter).advance)
            .sum()
    }

    /// How far the baseline is below the middle of a text.
    pub fn below_middle(&mut self, style: Style, text: &str) -> i32 {
        let is_symbol = |letter| self.find(style.face, letter).0 != Source::Face;
        if !is_visible(text) || !text.chars().all(is_symbol) {
            return roundf(f32::from(style.size) * CAPITAL / 2.0) as i32;
        }
        // Symbols have different heights, so what is seen counts.
        let mut edges = (i32::MIN, i32::MAX);
        for letter in text.chars() {
            let glyph = self.glyph(style, letter);
            if glyph.height > 0 {
                edges = (
                    edges.0.max(glyph.top),
                    edges.1.min(glyph.top - glyph.height),
                );
            }
        }
        (edges.0 + edges.1) / 2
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
        let shown = self.shown(style.face, text);
        let text = &*shown;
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
            text: shown,
        }
    }
}

/// What is drawn if no font has a letter.
fn instead(letter: char) -> Option<&'static str> {
    Some(match letter {
        '➡' => "→",
        '⬅' => "←",
        '⬆' => "↑",
        '⬇' => "↓",
        '−' | '‐' | '‑' => "-",
        '‣' => "•",
        '⋯' => "…",
        // Handles to drag something, and menus.
        '⠿' | '⣿' | '≡' => "☰",
        '⋮' | '︙' => "┇",
        '\u{2000}'..='\u{200A}' | '\u{202F}' | '\u{205F}' => " ",
        _ if is_silent(letter) => "",
        _ => return None,
    })
}

/// The symbols of a text that no font has.
pub fn missing(text: &str) -> Vec<char> {
    let mut missing = Vec::new();
    let Ok(face) = ttf_parser::Face::parse(FILES[0], 0) else {
        return missing;
    };
    for letter in text.chars() {
        let is_symbol = matches!(
            u32::from(letter),
            0x2010..=0x2BFF | 0x3000..=0x303F | 0x1F000..=0x1FAFF
        );
        if is_symbol
            && instead(letter).is_none_or(str::is_empty)
            && !is_control(letter)
            && face.glyph_index(letter).is_none()
            && symbols::index(letter).is_none()
            && !missing.contains(&letter)
        {
            missing.push(letter);
        }
    }
    missing
}

/// A name to which a person agrees, with a box for each picture that no font has. Elsewhere
/// such a picture leaves nothing, and then two names can look the same.
pub fn with_boxes(name: &str) -> String {
    let is_picture = |letter: &char| is_silent(*letter) && !is_control(*letter);
    if !name.chars().any(|letter| is_picture(&letter)) {
        return name.into();
    }
    let faces = FILES.map(|file| ttf_parser::Face::parse(file, 0));
    let has = |letter| {
        let mut faces = faces.iter().flatten();
        faces.all(|face| face.glyph_index(letter).is_some())
    };
    let letters = name.chars();
    let letters = letters.map(|letter| match is_picture(&letter) && !has(letter) {
        true => '□',
        false => letter,
    });
    letters.collect()
}

/// Curves are smooth up to `size`.
fn load(file: &[u8], size: u16) -> Font {
    let settings = FontSettings {
        scale: size.into(),
        ..FontSettings::default()
    };
    Font::from_bytes(file, settings).expect("a font file")
}

/// Emojis and pictures that no font knows, and letters that only control others.
fn is_silent(letter: char) -> bool {
    let is_silent = matches!(
        u32::from(letter),
        0x1F000..=0x1FAFF
            | 0x2300..=0x23FF
            | 0x2500..=0x27BF
            | 0x2800..=0x28FF
            | 0x2B00..=0x2BFF
    );
    is_control(letter) || is_silent && symbols::index(letter).is_none()
}

/// Letters that change others, such as the frame of a key.
fn is_control(letter: char) -> bool {
    matches!(
        u32::from(letter),
        0xAD
            | 0x200B..=0x200F
            | 0x202A..=0x202E
            | 0x2060..=0x2064
            | 0x20E3
            | 0xFE00..=0xFE0F
            | 0xFEFF
            | 0x1F3FB..=0x1F3FF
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
        assert_eq!(fonts.width(style, "🧿\u{FE0F}\u{200D}🏽🇩"), 0.0);
        assert_eq!(fonts.width(style, "❤\u{FE0F}"), fonts.width(style, "❤"));
        assert!(fonts.width(style, "漢") > 0.0);
    }

    #[test]
    fn pictures_that_are_missing_leave_no_box() {
        let mut fonts = Fonts::new();
        let style = Style {
            face: Face::Regular,
            size: 20,
        };
        assert_eq!(fonts.width(style, "\u{2825}\u{2BFF}"), 0.0);
        for letter in "⠿⣿≡⋮︙⋯".chars() {
            let instead = fonts.replacement(style.face, letter).unwrap();
            assert_eq!(
                fonts.replacement(style.face, instead.chars().next().unwrap()),
                None
            );
        }
        let handle = fonts.line((0.0, 0.0), Align::Start, style, 0, "⠿ a\tb");
        let Shape::Text { text, .. } = handle else {
            panic!("it is a text");
        };
        assert_eq!(text, "☰ a    b");
    }

    #[test]
    fn a_text_stays_in_its_width() {
        let mut fonts = Fonts::new();
        let style = Style {
            face: Face::Regular,
            size: 20,
        };
        let text = "Plan the weekend with Bartholomew\nAnd more";
        for limit in [60.0, 100.0, 300.0] {
            for most in 1..5 {
                let lines = fonts.lines(style, text, limit, most);
                assert!(lines.len() <= most);
                for line in &lines {
                    assert!(fonts.width(style, line.trim_end()) <= limit, "{line}");
                }
                let all = fonts.lines(style, text, limit, usize::MAX);
                let is_cut = lines.last().unwrap().ends_with('…');
                assert_eq!(is_cut, all.len() > most);
            }
        }
        assert_eq!(fonts.lines(style, "Short", 300.0, 1), ["Short"]);
        assert_eq!(fonts.lines(style, "Weekend", 0.0, 1), ["…"]);
        assert!(fonts.lines(style, "None", 9.0, 0).is_empty());
    }

    #[test]
    fn symbols_that_no_font_has_are_found() {
        let text = "Ä漢字 αβ ≤ ➡️ ⋮ 👍🏽 1️⃣ ❤️ – „“ ⭐ 🔴\t\u{200B}";
        assert_eq!(missing(text), []);
        assert_eq!(missing("🧿 ⅓ 🧿 🇩🇪"), ['🧿', '⅓', '🇩', '🇪']);
    }

    #[test]
    fn a_name_has_a_box_for_each_missing_picture() {
        assert_eq!(with_boxes("Nest 🪺🇩"), "Nest □□");
        for name in ["Caf\u{e9} \u{5bb6}", "🏆 ❤\u{FE0F}", "◊", "⋮"] {
            assert_eq!(with_boxes(name), name);
        }
    }

    #[test]
    fn symbols_can_be_seen() {
        let mut fonts = Fonts::new();
        let style = Style {
            face: Face::Bold,
            size: 60,
        };
        for letter in "♠♥♦♣♔♟←→↑↓↺↻★☆✓✗●○■□▲▼◆⚑⚐☀☁⚀⚅─│┌█🎮🏆💣🚩🍎🐍🔥⭐❤⏱🎲✏🗑🔍⚙📅📌♪☾①".chars()
        {
            assert!(is_visible(letter.encode_utf8(&mut [0; 4])), "{letter}");
            assert_eq!(fonts.replacement(style.face, letter), None, "{letter}");
            let glyph = fonts.glyph(style, letter);
            assert!(glyph.coverage.iter().any(|part| *part > 200), "{letter}");
        }
    }

    #[test]
    fn symbols_stay_where_text_is_drawn() {
        let mut fonts = Fonts::new();
        let style = Style {
            face: Face::Mono,
            size: 100,
        };
        for letter in (0x20..0x1_FB00).filter_map(char::from_u32) {
            if fonts.find(style.face, letter).0 != Source::Symbols {
                continue;
            }
            let glyph = fonts.glyph(style, letter);
            let area = crate::paint::text_area(0, 0, style, glyph.advance);
            let own = crate::paint::Rect::new(glyph.left, -glyph.top, glyph.width, glyph.height);
            assert_eq!(own.intersection(area), own, "{letter}");
        }
    }

    #[test]
    fn the_middle_of_a_symbol_is_what_is_seen() {
        let mut fonts = Fonts::new();
        let style = Style {
            face: Face::Regular,
            size: 80,
        };
        for text in ["♠", "🎲", "→", "●", "❤\u{FE0F}"] {
            let below = fonts.below_middle(style, text);
            let letter = text.chars().next().unwrap();
            let glyph = fonts.glyph(style, letter);
            assert!(
                (2 * (below - glyph.top) + glyph.height).abs() <= 2,
                "{text}"
            );
        }
        let letters = fonts.below_middle(style, "7♠");
        assert_eq!(letters, 27);
        assert_eq!(fonts.below_middle(style, ""), letters);
    }

    #[test]
    fn old_letters_make_room() {
        let mut fonts = Fonts::new();
        for size in (0..3000).step_by(7) {
            let style = Style {
                face: Face::Bold,
                size,
            };
            assert!(fonts.width(style, "W8") > 0.0);
            assert!(fonts.drawn < MOST_DRAWN + 2_000_000);
        }
    }

    #[test]
    fn all_letters_of_the_keyboards_exist() {
        let fonts = Fonts::new();
        for letter in "äöüÄÖÜß€§°²³´`~|\\{}[]@^'\"<>".chars() {
            assert_ne!(fonts.faces[0].lookup_glyph_index(letter), 0, "{letter}");
        }
    }
}
