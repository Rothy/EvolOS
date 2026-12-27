//! The font for symbols and emojis. `assets/symbols.py` builds it.
//!
//! Only the letters that are needed are read. All of them would take 20 MiB.

use alloc::vec::Vec;
use libm::floorf;
use ttf_parser::{Face, GlyphId, OutlineBuilder};

use crate::{
    font::Glyph,
    outline::{Outline, Point, Step},
    paint::Picture,
};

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

/// A symbol with its number in the font.
pub fn draw(index: u16, size: u16) -> Glyph {
    let Ok(face) = Face::parse(FILE, 0) else {
        return Glyph::default();
    };
    let scale = f32::from(size) / f32::from(face.units_per_em());
    let mut drawing = Drawing::default();
    face.outline_glyph(GlyphId(index), &mut drawing);
    let outline = Outline::new(drawing.steps).scaled(scale);
    let advance = face.glyph_hor_advance(GlyphId(index)).unwrap_or(0);
    let mut glyph = Glyph {
        advance: f32::from(advance) * scale,
        ..Glyph::default()
    };
    let Some(bounds) = outline.bounds() else {
        return glyph;
    };
    let (left, top) = (floorf(bounds.left), floorf(bounds.top));
    let area = outline.area(0.0);
    (glyph.left, glyph.top) = (left as i32, -top as i32);
    glyph.width = area.right() - 1 - glyph.left;
    glyph.height = area.bottom() - 1 + glyph.top;
    let mut picture = Picture::new(glyph.width, glyph.height);
    let outline = outline.moved((-left, -top));
    picture.fill_outline(picture.whole(), &outline, 0xFF);
    glyph.coverage = picture.pixels.iter().map(|pixel| *pixel as u8).collect();
    glyph
}

/// In a font, larger numbers are further up.
#[derive(Default)]
struct Drawing {
    steps: Vec<Step>,
    here: Point,
}

impl Drawing {
    fn add(&mut self, step: Step, to: Point) {
        self.steps.push(step);
        self.here = to;
    }
}

impl OutlineBuilder for Drawing {
    fn move_to(&mut self, x: f32, y: f32) {
        self.add(Step::Move((x, -y)), (x, -y));
    }

    fn line_to(&mut self, x: f32, y: f32) {
        self.add(Step::Line((x, -y)), (x, -y));
    }

    fn quad_to(&mut self, x: f32, y: f32, to_x: f32, to_y: f32) {
        let towards = |from: f32, pull: f32| from + (pull - from) * 2.0 / 3.0;
        let (from, to) = (self.here, (to_x, -to_y));
        let a = (towards(from.0, x), towards(from.1, -y));
        let b = (towards(to.0, x), towards(to.1, -y));
        self.add(Step::Curve(a, b, to), to);
    }

    fn curve_to(&mut self, ax: f32, ay: f32, bx: f32, by: f32, x: f32, y: f32) {
        let to = (x, -y);
        self.add(Step::Curve((ax, -ay), (bx, -by), to), to);
    }

    fn close(&mut self) {
        self.steps.push(Step::Close);
    }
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
