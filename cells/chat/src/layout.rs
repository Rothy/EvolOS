//! Places text on lines.

use alloc::{string::String, vec::Vec};
use libm::ceilf;

use crate::{
    font::{Face, Fonts, Style, wrap},
    markdown,
    paint::Rect,
};

/// Font size and height of a line.
#[derive(Clone, Copy)]
pub struct Size(pub u16, pub i32);

pub const SMALL: Size = Size(14, 21);
pub const BODY: Size = Size(17, 26);
pub const TITLE: Size = Size(30, 38);

const PARAGRAPH_GAP: i32 = 12;
const INDENT: i32 = 26;
const CODE_PADDING: i32 = 12;

impl Size {
    pub fn style(self, face: Face) -> Style {
        Style { face, size: self.0 }
    }

    /// Distance from the upper edge of a line to the baseline.
    pub fn baseline(self) -> i32 {
        (self.1 + i32::from(self.0) * 7 / 10) / 2
    }
}

pub struct Piece {
    pub x: i32,
    pub baseline: i32,
    pub style: Style,
    pub width: f32,
    pub text: String,
}

#[derive(Default)]
pub struct Page {
    pub pieces: Vec<Piece>,
    /// Backgrounds of code.
    pub boxes: Vec<Rect>,
    pub width: i32,
    pub height: i32,
}

pub fn plain(fonts: &mut Fonts, text: &str, size: Size, face: Face, limit: i32) -> Page {
    let mut page = Page::default();
    page.add(fonts, &[(face, text)], size, 0, limit);
    page
}

pub fn rich(fonts: &mut Fonts, text: &str, limit: i32) -> Page {
    let mut page = Page::default();
    let mut code_from = None;
    let mut blocks = markdown::parse(text).into_iter().peekable();
    while let Some(block) = blocks.next() {
        if block.gap {
            page.height += PARAGRAPH_GAP;
        }
        let spans: Vec<(Face, &str)> = block
            .spans
            .iter()
            .map(|(face, text)| (*face, text.as_str()))
            .collect();
        if block.code {
            let from = *code_from.get_or_insert_with(|| {
                page.height += CODE_PADDING;
                page.height - CODE_PADDING
            });
            page.add(fonts, &spans, SMALL, CODE_PADDING, limit - CODE_PADDING);
            if !blocks.peek().is_some_and(|next| next.code && !next.gap) {
                page.height += CODE_PADDING;
                page.boxes
                    .push(Rect::new(0, from, limit, page.height - from));
                page.width = limit;
                code_from = None;
            }
            continue;
        }
        let Some(marker) = block.marker else {
            page.add(fonts, &spans, BODY, 0, limit);
            continue;
        };
        let left = (block.level.min(3) as i32 * INDENT).min(limit / 2);
        let height = page.height;
        page.add(fonts, &[(Face::Regular, &marker)], BODY, left, limit);
        page.height = height;
        page.add(fonts, &spans, BODY, left + INDENT, limit);
    }
    page
}

impl Page {
    /// Adds a paragraph below everything else, between two vertical edges.
    fn add(
        &mut self,
        fonts: &mut Fonts,
        spans: &[(Face, &str)],
        size: Size,
        left: i32,
        right: i32,
    ) {
        let mut faces = Vec::new();
        let mut letters = Vec::new();
        for &(face, text) in spans {
            for letter in text.chars() {
                let mut own = [0; 4];
                let text = fonts
                    .replacement(face, letter)
                    .unwrap_or_else(|| letter.encode_utf8(&mut own));
                for letter in text.chars() {
                    faces.push(face);
                    letters.push((letter, fonts.glyph(size.style(face), letter).advance));
                }
            }
        }
        for line in wrap(&letters, (right - left) as f32) {
            let mut x = left as f32;
            let mut start = line.start;
            while start < line.end {
                let face = faces[start];
                let count = faces[start..line.end]
                    .iter()
                    .take_while(|&&other| other == face)
                    .count();
                let part = &letters[start..start + count];
                let width: f32 = part.iter().map(|(_, width)| width).sum();
                self.pieces.push(Piece {
                    x: x as i32,
                    baseline: self.height + size.baseline(),
                    style: size.style(face),
                    width,
                    text: part.iter().map(|(letter, _)| letter).collect(),
                });
                x += width;
                start += count;
            }
            self.width = self.width.max((ceilf(x) as i32).min(right));
            self.height += size.1;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn text_stays_inside() {
        let mut fonts = Fonts::new();
        let text = "Some **bold words** and a list:\n\n1. one two three four five six\n   - deep and long enough to wrap\n\n```\nlet code = \"which is far too long\";\n```\nEnd";
        for limit in [120, 300, 700] {
            let page = rich(&mut fonts, text, limit);
            assert!(page.width <= limit);
            let mut last = 0;
            for piece in &page.pieces {
                let visible = fonts.width(piece.style, piece.text.trim_end());
                assert!(piece.x as f32 + visible <= limit as f32 + 1.0, "{limit}");
                assert!(piece.baseline >= last && piece.baseline < page.height);
                last = piece.baseline;
            }
            let code = page.boxes[0];
            assert_eq!(page.boxes.len(), 1);
            assert!(code.y > 0 && code.bottom() < page.height);
        }
    }

    #[test]
    fn symbols_without_a_picture_become_text() {
        let mut fonts = Fonts::new();
        let mut shown = |text| {
            let page = plain(&mut fonts, text, BODY, Face::Mono, 500);
            let texts: Vec<&str> = page.pieces.iter().map(|piece| &*piece.text).collect();
            texts.concat()
        };
        assert_eq!(shown("✅ a\u{200B}b\t😀\r"), "[yes] ab    ");
        assert_eq!(shown("❌⚠️"), "[no][!]");
        assert_eq!(shown("ä €"), "ä €");
    }

    #[test]
    fn no_text_has_one_line() {
        let page = plain(&mut Fonts::new(), "", BODY, Face::Regular, 100);
        assert_eq!((page.height, page.pieces.len()), (26, 0));
        assert_eq!(rich(&mut Fonts::new(), "", 100).height, 0);
    }
}
