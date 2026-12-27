//! Shapes and how they become pixels.

use alloc::{rc::Rc, string::String, vec, vec::Vec};
use core::ops::DerefMut;
use libm::{ceilf, fabsf, floorf, hypotf, roundf, sqrtf};

use crate::{
    emoji,
    font::{Fonts, Style},
    icon::{GRID, Icon},
    outline::Outline,
    pixels::Pixels,
};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Rect {
    pub x: i32,
    pub y: i32,
    pub width: i32,
    pub height: i32,
}

impl Rect {
    pub const fn new(x: i32, y: i32, width: i32, height: i32) -> Self {
        Rect {
            x,
            y,
            width,
            height,
        }
    }

    pub fn right(self) -> i32 {
        self.x.saturating_add(self.width)
    }

    pub fn bottom(self) -> i32 {
        self.y.saturating_add(self.height)
    }

    pub fn is_empty(self) -> bool {
        self.width <= 0 || self.height <= 0
    }

    pub fn contains(self, (x, y): (i32, i32)) -> bool {
        (self.x..self.right()).contains(&x) && (self.y..self.bottom()).contains(&y)
    }

    pub fn grown(self, by: i32) -> Self {
        let twice = by.saturating_mul(2);
        Rect::new(
            self.x.saturating_sub(by),
            self.y.saturating_sub(by),
            self.width.saturating_add(twice),
            self.height.saturating_add(twice),
        )
    }

    pub fn intersection(self, other: Rect) -> Rect {
        let x = self.x.max(other.x);
        let y = self.y.max(other.y);
        Rect {
            x,
            y,
            width: self.right().min(other.right()).saturating_sub(x).max(0),
            height: self.bottom().min(other.bottom()).saturating_sub(y).max(0),
        }
    }

    pub fn union(self, other: Rect) -> Rect {
        if self.is_empty() {
            return other;
        }
        if other.is_empty() {
            return self;
        }
        let x = self.x.min(other.x);
        let y = self.y.min(other.y);
        Rect {
            x,
            y,
            width: self.right().max(other.right()).saturating_sub(x),
            height: self.bottom().max(other.bottom()).saturating_sub(y),
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub enum Shape {
    Box {
        rect: Rect,
        radius: i32,
        /// The highest byte is the transparency.
        color: u32,
        /// Draws only a line of this width along the edge.
        border: Option<i32>,
    },
    Line {
        from: (i32, i32),
        to: (i32, i32),
        width: i32,
        color: u32,
    },
    Text {
        x: i32,
        baseline: i32,
        style: Style,
        color: u32,
        text: String,
    },
    Icon {
        icon: Icon,
        rect: Rect,
        color: u32,
    },
    /// The line lies on the edge, half inside and half outside.
    Path {
        outline: Rc<Outline>,
        fill: Option<u32>,
        /// Its color and its width.
        line: Option<(u32, f32)>,
    },
    /// What a thing with this place and these corners throws on the ground.
    Shadow {
        rect: Rect,
        radius: i32,
        blur: i32,
        color: u32,
    },
    /// Covers everything below it.
    Picture {
        place: (i32, i32),
        pixels: Pixels,
    },
}

impl Shape {
    /// The pixels it can change.
    pub fn area(&self, fonts: &mut Fonts) -> Rect {
        match self {
            Shape::Box { rect, .. } | Shape::Icon { rect, .. } => *rect,
            &Shape::Line {
                from, to, width, ..
            } => line_area(from, to, width),
            Shape::Text {
                x,
                baseline,
                style,
                text,
                ..
            } => text_area(*x, *baseline, *style, fonts.width(*style, text)),
            Shape::Path { outline, line, .. } => outline.area(line.map_or(0.0, |line| line.1)),
            Shape::Shadow { rect, blur, .. } => rect.grown((*blur).max(0)),
            Shape::Picture { place, pixels } => {
                let (width, height) = pixels.size();
                Rect::new(place.0, place.1, width, height)
            }
        }
    }

    /// With 0, nothing of it is left. With 1, it stays as it is.
    pub fn faded(mut self, opacity: f32) -> Self {
        match &mut self {
            Shape::Box { color, .. }
            | Shape::Line { color, .. }
            | Shape::Text { color, .. }
            | Shape::Icon { color, .. }
            | Shape::Shadow { color, .. } => *color = faded(*color, opacity),
            Shape::Path { fill, line, .. } => {
                *fill = fill.map(|color| faded(color, opacity));
                *line = line.map(|(color, width)| (faded(color, opacity), width));
            }
            Shape::Picture { .. } => {}
        }
        self
    }
}

/// A color with less of it. Its own transparency counts too.
pub fn faded(color: u32, opacity: f32) -> u32 {
    let opaque = (255 - (color >> 24)) as f32;
    let left = roundf(opaque * opacity.clamp(0.0, 1.0)) as u32;
    (255 - left) << 24 | color & 0xFF_FFFF
}

#[derive(Clone, Debug, PartialEq)]
pub struct Item {
    pub shape: Shape,
    /// Nothing outside of this is drawn.
    pub visible: Rect,
}

/// The area that looks different after `new` has replaced `old`.
pub fn damage(old: &[Item], new: &[Item]) -> Rect {
    let same = old.iter().zip(new).take_while(|(a, b)| a == b).count();
    let (old, new) = (&old[same..], &new[same..]);
    let same = old
        .iter()
        .rev()
        .zip(new.iter().rev())
        .take_while(|(a, b)| a == b)
        .count();
    old[..old.len() - same]
        .iter()
        .chain(&new[..new.len() - same])
        .fold(Rect::default(), |area, item| area.union(item.visible))
}

pub struct Picture<P = Vec<u32>> {
    pub width: i32,
    pub height: i32,
    pub pixels: P,
}

impl Picture {
    pub fn new(width: i32, height: i32) -> Self {
        Picture {
            width,
            height,
            pixels: vec![0; (width * height) as usize],
        }
    }
}

impl<P: DerefMut<Target = [u32]>> Picture<P> {
    pub fn whole(&self) -> Rect {
        Rect::new(0, 0, self.width, self.height)
    }

    /// Draws everything inside of an area again.
    pub fn paint(&mut self, items: &[Item], area: Rect, fonts: &mut Fonts) {
        let area = area.intersection(self.whole());
        for item in items {
            let clip = item.visible.intersection(area);
            if clip.is_empty() {
                continue;
            }
            match &item.shape {
                &Shape::Box {
                    rect,
                    radius,
                    color,
                    border,
                } => self.draw_box(clip, rect, radius, color, border),
                &Shape::Line {
                    from,
                    to,
                    width,
                    color,
                } => self.draw_line(clip, from, to, width, color),
                Shape::Text {
                    x,
                    baseline,
                    style,
                    color,
                    text,
                } => self.draw_text(clip, (*x, *baseline), *style, *color, text, fonts),
                &Shape::Icon { icon, rect, color } => self.draw_icon(clip, rect, icon, color),
                Shape::Path {
                    outline,
                    fill,
                    line,
                } => {
                    if let Some(color) = *fill {
                        self.fill_outline(clip, outline, color);
                    }
                    if let Some((color, width)) = *line {
                        self.draw_outline(clip, outline, color, width);
                    }
                }
                &Shape::Shadow {
                    rect,
                    radius,
                    blur,
                    color,
                } => self.draw_shadow(clip, rect, radius, blur, color),
                Shape::Picture { place, pixels } => self.draw_pixels(clip, *place, pixels),
            }
        }
    }

    /// Colors a part of a row that is covered equally, from 0 to 255.
    pub(crate) fn span(&mut self, y: i32, from: i32, to: i32, color: u32, coverage: u32) {
        if coverage == 0 || from >= to {
            return;
        }
        let row = self.row(y, from, to);
        if coverage == 255 && color >> 24 == 0 {
            row.fill(color);
        } else {
            mix_row(row, color, coverage);
        }
    }

    pub(crate) fn row(&mut self, y: i32, from: i32, to: i32) -> &mut [u32] {
        let start = (y * self.width) as usize;
        &mut self.pixels[start + from as usize..start + to as usize]
    }

    fn draw_box(&mut self, clip: Rect, rect: Rect, radius: i32, color: u32, border: Option<i32>) {
        let clip = clip.intersection(rect);
        let half = (rect.width as f32 / 2.0, rect.height as f32 / 2.0);
        let radius = (radius as f32).min(half.0).min(half.1);
        // As far as here, all pixels are alike: full, or free inside of a border.
        let alike = radius - border.unwrap_or(0) as f32 - 0.5;
        for y in clip.y..clip.bottom() {
            let down = fabsf((y - rect.y) as f32 + 0.5 - half.1) - half.1 + radius;
            // The columns that are at most so far from the middle of the corners.
            let columns = |limit: f32, spare: f32| {
                let across = if down > limit {
                    return (clip.right(), clip.right());
                } else if limit > 0.0 && down > 0.0 {
                    sqrtf(limit * limit - down * down)
                } else {
                    limit
                };
                let reach = half.0 - radius + across + spare;
                let middle = rect.x as f32 + half.0 - 0.5;
                let from = (ceilf(middle - reach) as i32).clamp(clip.x, clip.right());
                let to = (floorf(middle + reach) as i32).saturating_add(1);
                (from, to.clamp(from, clip.right()))
            };
            let (left, right) = columns(radius + 0.5, 0.01);
            let (from, to) = columns(alike, -0.01);
            let (from, to) = (from.clamp(left, right), to.clamp(left, right));
            if border.is_none() {
                self.span(y, from, to, color, 255);
            }
            for x in (left..from).chain(to..right) {
                let across = fabsf((x - rect.x) as f32 + 0.5 - half.0) - half.0 + radius;
                let outside = if across > 0.0 && down > 0.0 {
                    hypotf(across, down)
                } else {
                    across.max(down)
                };
                let distance = outside - radius;
                let mut coverage = (0.5 - distance).clamp(0.0, 1.0);
                if let Some(width) = border {
                    coverage -= (0.5 - distance - width as f32).clamp(0.0, 1.0);
                }
                self.blend(x, y, color, coverage);
            }
        }
    }

    fn draw_line(&mut self, clip: Rect, from: (i32, i32), to: (i32, i32), width: i32, color: u32) {
        let clip = clip.intersection(line_area(from, to, width));
        let along = ((to.0 - from.0) as f32, (to.1 - from.1) as f32);
        let length = (along.0 * along.0 + along.1 * along.1).max(1.0);
        for y in clip.y..clip.bottom() {
            for x in clip.x..clip.right() {
                let here = ((x - from.0) as f32 + 0.5, (y - from.1) as f32 + 0.5);
                let part = ((here.0 * along.0 + here.1 * along.1) / length).clamp(0.0, 1.0);
                let distance = hypotf(here.0 - part * along.0, here.1 - part * along.1);
                let coverage = (width as f32 / 2.0 + 0.5 - distance).clamp(0.0, 1.0);
                self.blend(x, y, color, coverage);
            }
        }
    }

    fn draw_text(
        &mut self,
        clip: Rect,
        (x, baseline): (i32, i32),
        style: Style,
        color: u32,
        text: &str,
        fonts: &mut Fonts,
    ) {
        let mut position = x as f32;
        let mut letters = text.chars().peekable();
        while let Some(letter) = letters.next() {
            let own = emoji::color(letter, letters.peek().copied());
            let color = own.map_or(color, |own| own | color & 0xFF00_0000);
            let glyph = fonts.glyph(style, letter);
            let place = Rect::new(
                roundf(position) as i32 + glyph.left,
                baseline - glyph.top,
                glyph.width,
                glyph.height,
            );
            position += glyph.advance;
            let part = place.intersection(clip);
            if part.is_empty() {
                continue;
            }
            for y in part.y..part.bottom() {
                let start = ((y - place.y) * place.width + part.x - place.x) as usize;
                let coverage = &glyph.coverage[start..start + part.width as usize];
                let row = (y * self.width + part.x) as usize;
                let target = &mut self.pixels[row..row + part.width as usize];
                for (pixel, &coverage) in target.iter_mut().zip(coverage) {
                    *pixel = mix(*pixel, color, coverage.into());
                }
            }
        }
    }

    fn draw_icon(&mut self, clip: Rect, rect: Rect, icon: Icon, color: u32) {
        let clip = clip.intersection(rect);
        let scale = rect.width as f32 / GRID;
        for y in clip.y..clip.bottom() {
            for x in clip.x..clip.right() {
                let here = ((x - rect.x) as f32 + 0.5, (y - rect.y) as f32 + 0.5);
                let distance = icon.distance((here.0 / scale, here.1 / scale)) * scale;
                self.blend(x, y, color, (0.5 - distance).clamp(0.0, 1.0));
            }
        }
    }

    fn blend(&mut self, x: i32, y: i32, color: u32, coverage: f32) {
        let pixel = &mut self.pixels[(y * self.width + x) as usize];
        *pixel = mix(*pixel, color, (coverage * 255.0) as u32);
    }
}

pub fn line_area(from: (i32, i32), to: (i32, i32), width: i32) -> Rect {
    let x = from.0.min(to.0);
    let y = from.1.min(to.1);
    let size = ((from.0 - to.0).abs(), (from.1 - to.1).abs());
    Rect::new(x, y, size.0, size.1).grown(width / 2 + 1)
}

/// Pixels a text covers at most.
pub fn text_area(x: i32, baseline: i32, style: Style, width: f32) -> Rect {
    let size = style.size as i32;
    Rect::new(
        x - size / 4,
        baseline - floorf(size as f32 * 1.1) as i32,
        ceilf(width) as i32 + size / 2,
        size * 3 / 2,
    )
}

pub(crate) fn mix(below: u32, above: u32, coverage: u32) -> u32 {
    let mut pixel = [below];
    mix_row(&mut pixel, above, coverage);
    pixel[0]
}

fn mix_row(row: &mut [u32], above: u32, coverage: u32) {
    let coverage = coverage * (255 - (above >> 24)) / 255;
    let rest = 255 - coverage;
    // Two channels at once. The shifts divide by 255 without any difference.
    let red_blue = (above & 0xFF_00FF) * coverage + 0x7F_007F;
    let green = (above >> 8 & 0xFF) * coverage + 0x7F;
    let divided = |sum: u32| (sum + 0x1_0001 + (sum >> 8 & 0xFF_00FF)) >> 8 & 0xFF_00FF;
    for pixel in row {
        *pixel = divided((*pixel & 0xFF_00FF) * rest + red_blue)
            | divided((*pixel >> 8 & 0xFF) * rest + green) << 8;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::font::Face;

    fn filled(x: i32, color: u32) -> Item {
        let rect = Rect::new(x, 0, 10, 10);
        Item {
            shape: Shape::Box {
                rect,
                radius: 0,
                color,
                border: None,
            },
            visible: rect,
        }
    }

    /// How a box looks if every pixel is calculated alone.
    fn slow_box(picture: &mut Picture, rect: Rect, radius: i32, color: u32, border: Option<i32>) {
        let half = (rect.width as f32 / 2.0, rect.height as f32 / 2.0);
        let radius = (radius as f32).min(half.0).min(half.1);
        for y in rect.y..rect.bottom() {
            for x in rect.x..rect.right() {
                let across = fabsf((x - rect.x) as f32 + 0.5 - half.0) - half.0 + radius;
                let down = fabsf((y - rect.y) as f32 + 0.5 - half.1) - half.1 + radius;
                let outside = hypotf(across.max(0.0), down.max(0.0)) + across.max(down).min(0.0);
                let distance = outside - radius;
                let mut coverage = (0.5 - distance).clamp(0.0, 1.0);
                if let Some(width) = border {
                    coverage -= (0.5 - distance - width as f32).clamp(0.0, 1.0);
                }
                picture.blend(x, y, color, coverage);
            }
        }
    }

    #[test]
    fn the_middle_of_a_box_is_only_faster() {
        for (width, height) in [(1, 1), (1, 9), (9, 1), (2, 5), (12, 7), (31, 30)] {
            for radius in [0, 1, 3, 8, 40] {
                for border in [None, Some(1), Some(2), Some(6)] {
                    let rect = Rect::new(2, 3, width, height);
                    let mut fast = Picture::new(40, 40);
                    let mut slow = Picture::new(40, 40);
                    let color = 0x40_FF_C0_20;
                    fast.draw_box(fast.whole(), rect, radius, color, border);
                    slow_box(&mut slow, rect, radius, color, border);
                    assert!(fast.pixels == slow.pixels, "{rect:?} {radius} {border:?}");
                }
            }
        }
    }

    #[test]
    fn only_differences_are_damage() {
        let old = [filled(0, 1), filled(20, 1), filled(40, 1)];
        assert!(damage(&old, &old).is_empty());
        let changed = [filled(0, 1), filled(20, 2), filled(40, 1)];
        assert_eq!(damage(&old, &changed), Rect::new(20, 0, 10, 10));
        let removed = [filled(0, 1), filled(40, 1)];
        assert_eq!(damage(&old, &removed), Rect::new(20, 0, 10, 10));
        assert_eq!(damage(&[], &old), Rect::new(0, 0, 50, 10));
    }

    #[test]
    fn colors_are_mixed_exactly() {
        for coverage in 0..=255 {
            for below in 0..=255 {
                for above in (0..=255).step_by(5).chain([1, 254]) {
                    let one = (below * (255 - coverage) + above * coverage + 127) / 255;
                    let all = mix(below * 0x1_0101, above * 0x1_0101, coverage);
                    assert_eq!(all & 0xFF_FFFF, one * 0x1_0101);
                }
            }
        }
        assert_eq!(mix(0x12_3456, 0x80_FEDCBA, 255) >> 24, 0);
    }

    #[test]
    fn a_row_is_mixed_like_its_pixels() {
        for coverage in 0..=255 {
            for color in [0x00_FF8001, 0x40_12FE7F, 0xF0_FFFFFF, 0] {
                let below = |at: u32| at.wrapping_mul(0x9E_3779B1) >> 8;
                let mut row: Vec<u32> = (0..263).map(below).collect();
                mix_row(&mut row, color, coverage);
                for (at, pixel) in (0..).zip(row) {
                    assert_eq!(pixel, mix(below(at), color, coverage));
                }
            }
        }
    }

    #[test]
    fn a_repaired_area_equals_a_new_picture() {
        let mut fonts = Fonts::new();
        let style = Style {
            face: Face::Regular,
            size: 17,
        };
        let scene = |text: &str, x| {
            let ring = Rect::new(x, 5, 30, 30);
            let shapes = [
                (Rect::new(0, 0, 200, 60), 0, 0x10_2030, None),
                (ring, 15, 0xFF_FFFF, Some(2)),
                (ring.grown(-6), 9, 0x80_FF80, None),
            ];
            let mut items: Vec<Item> = shapes
                .into_iter()
                .map(|(rect, radius, color, border)| Item {
                    shape: Shape::Box {
                        rect,
                        radius,
                        color,
                        border,
                    },
                    visible: rect,
                })
                .collect();
            items.push(Item {
                shape: Shape::Text {
                    x: 60,
                    baseline: 30,
                    style,
                    color: 0xFF_FFFF,
                    text: text.into(),
                },
                visible: text_area(60, 30, style, 130.0),
            });
            let (from, to) = ((10, 50), (x + 40, 20));
            items.push(Item {
                shape: Shape::Line {
                    from,
                    to,
                    width: 3,
                    color: 0xFF_0000,
                },
                visible: line_area(from, to, 3),
            });
            let rect = Rect::new(170, 5 + x, 20, 20);
            items.push(Item {
                shape: Shape::Icon {
                    icon: Icon::Gear,
                    rect,
                    color: 0x80_FFFF,
                },
                visible: rect,
            });
            items
        };
        let (old, new) = (scene("Before", 5), scene("Later gÄ|", 9));
        let mut repaired = Picture::new(200, 60);
        repaired.paint(&old, repaired.whole(), &mut fonts);
        repaired.paint(&new, damage(&old, &new), &mut fonts);
        let mut fresh = Picture::new(200, 60);
        fresh.paint(&new, fresh.whole(), &mut fonts);
        assert!(repaired.pixels == fresh.pixels);

        for place in 0..200 * 60 {
            let area = Rect::new(place % 200, place / 200, 1 + place % 7, 1 + place % 5);
            repaired.paint(&new, area, &mut fonts);
        }
        assert!(repaired.pixels == fresh.pixels);
    }

    #[test]
    fn shapes_outside_of_the_picture_are_harmless() {
        let mut picture = Picture::new(20, 20);
        for place in [-1000, -15, 15, 1000] {
            let rect = Rect::new(place, place, 30, 30);
            let item = Item {
                shape: Shape::Box {
                    rect,
                    radius: 8,
                    color: 0xFF_FFFF,
                    border: Some(1),
                },
                visible: rect,
            };
            let whole = picture.whole();
            picture.paint(&[item], whole.grown(50), &mut Fonts::new());
        }
        assert_eq!(picture.pixels[0], 0);
    }
}
