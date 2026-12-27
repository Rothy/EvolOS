//! Fills outlines and draws their lines with smooth edges.
//!
//! A pixel must not depend on how much around it is drawn again. So coverage
//! is added up in whole numbers, and only from what a row really contains.

use alloc::{vec, vec::Vec};
use core::{mem::swap, ops::DerefMut};
use libm::{floorf, sqrtf};

use crate::{
    outline::{Outline, Point, sound},
    paint::{Picture, Rect, faded},
};

/// A completely covered pixel.
const FULL: i32 = 1 << 16;

/// Part of an outline that is not level, from its upper to its lower end.
struct Edge {
    top: Point,
    bottom: Point,
    /// How far it goes to the right for each pixel down.
    slope: f32,
    is_down: bool,
}

impl Edge {
    fn new(from: Point, to: Point) -> Option<Self> {
        let is_down = from.1 < to.1;
        let (top, bottom) = if is_down { (from, to) } else { (to, from) };
        (top.1 < bottom.1).then(|| Edge {
            top,
            bottom,
            slope: (bottom.0 - top.0) / (bottom.1 - top.1),
            is_down,
        })
    }

    fn across(&self, y: f32) -> f32 {
        if y >= self.bottom.1 {
            self.bottom.0
        } else {
            self.top.0 + (y - self.top.1) * self.slope
        }
    }
}

/// How much of each pixel in a row is covered.
struct Row {
    x: i32,
    /// Counts for one pixel.
    here: Vec<i32>,
    /// Counts for a pixel and all to the right of it.
    onwards: Vec<i32>,
}

impl Row {
    /// Adds the part of an edge that is in the row with this upper end.
    fn add(&mut self, edge: &Edge, y: i32) {
        let from = edge.top.1.max(y as f32);
        let to = edge.bottom.1.min(y as f32 + 1.0);
        let height = to - from;
        if height <= 0.0 {
            return;
        }
        let (mut left, mut right) = (edge.across(from), edge.across(to));
        if left > right {
            swap(&mut left, &mut right);
        }
        let turn = if edge.is_down { 1 } else { -1 };
        let count = |part: f32| (part * FULL as f32 + 0.5) as i32 * turn;
        let first = floorf(left) as i32;
        let last = floorf(right) as i32;
        let end = self.x + self.here.len() as i32;
        for x in first.max(self.x)..(last + 1).min(end) {
            let part = if right - left < 1e-3 {
                ((x + 1) as f32 - left).clamp(0.0, 1.0)
            } else {
                (ramp((x + 1) as f32 - left) - ramp((x + 1) as f32 - right)) / (right - left)
            };
            self.here[(x - self.x) as usize] += count(part * height);
        }
        let next = (last + 1).max(self.x);
        if next < end {
            self.onwards[(next - self.x) as usize] += count(height);
        }
    }
}

/// The area below a line that rises from 0 to 1 within a pixel and then stays.
fn ramp(to: f32) -> f32 {
    if to <= 0.0 {
        0.0
    } else if to < 1.0 {
        to * to / 2.0
    } else {
        to - 0.5
    }
}

impl<P: DerefMut<Target = [u32]>> Picture<P> {
    /// What lies inside of several parts with the same direction stays full.
    /// A part with the other direction is a hole.
    pub(crate) fn fill_outline(&mut self, clip: Rect, outline: &Outline, color: u32) {
        let clip = clip.intersection(outline.area(0.0));
        if clip.is_empty() || color >> 24 == 255 {
            return;
        }
        let mut edges = Vec::new();
        let (start, end) = (clip.y as f32, clip.bottom() as f32);
        outline.pieces(true, |from, to| {
            let edge = Edge::new(from, to);
            edges.extend(edge.filter(|edge| edge.top.1 < end && edge.bottom.1 > start));
        });
        edges.sort_unstable_by(|a, b| a.top.1.total_cmp(&b.top.1));
        let width = clip.width as usize;
        let mut row = Row {
            x: clip.x,
            here: vec![0; width],
            onwards: vec![0; width],
        };
        let mut waiting = edges.iter().peekable();
        let mut active: Vec<&Edge> = Vec::new();
        for y in clip.y..clip.bottom() {
            while let Some(edge) = waiting.next_if(|edge| edge.top.1 < (y + 1) as f32) {
                active.push(edge);
            }
            active.retain(|edge| edge.bottom.1 > y as f32);
            if active.is_empty() {
                continue;
            }
            for edge in &active {
                row.add(edge, y);
            }
            let mut sum = 0;
            let mut x = 0;
            while x < width {
                sum += row.onwards[x];
                let single = row.here[x];
                (row.here[x], row.onwards[x]) = (0, 0);
                let begin = x;
                x += 1;
                if single == 0 {
                    while x < width && row.here[x] == 0 && row.onwards[x] == 0 {
                        x += 1;
                    }
                }
                let covered = i64::from((sum + single).abs().min(FULL));
                let coverage = (covered * 255 + i64::from(FULL) / 2) / i64::from(FULL);
                let (from, to) = (clip.x + begin as i32, clip.x + x as i32);
                self.span(y, from, to, color, coverage as u32);
            }
        }
    }

    /// The line has round ends and corners.
    pub(crate) fn draw_outline(&mut self, clip: Rect, outline: &Outline, color: u32, width: f32) {
        let width = sound(width).max(0.0);
        let clip = clip.intersection(outline.area(width));
        // A thinner line than a pixel is a weaker line.
        let color = faded(color, width);
        if clip.is_empty() || color >> 24 == 255 {
            return;
        }
        let half = width.max(1.0) / 2.0;
        let reach = half + 0.5;
        let (start, end) = (clip.y as f32 - reach, clip.bottom() as f32 + reach);
        let mut pieces = Vec::new();
        outline.pieces(false, |from, to| {
            if from.1.min(to.1) < end && from.1.max(to.1) > start {
                pieces.push((from, to));
            }
        });
        let top = |(from, to): &(Point, Point)| from.1.min(to.1) - reach;
        pieces.sort_unstable_by(|a, b| top(a).total_cmp(&top(b)));
        let mut waiting = pieces.iter().peekable();
        let mut active: Vec<&(Point, Point)> = Vec::new();
        let mut row = vec![0.0_f32; clip.width as usize];
        for y in clip.y..clip.bottom() {
            let (mut first, mut last) = (clip.right(), clip.x);
            let middle = y as f32 + 0.5;
            while let Some(piece) = waiting.next_if(|piece| top(piece) <= middle) {
                active.push(piece);
            }
            active.retain(|(from, to)| from.1.max(to.1) + reach >= middle);
            for &&(from, to) in &active {
                let along = (to.0 - from.0, to.1 - from.1);
                let length = along.0 * along.0 + along.1 * along.1;
                let (mut left, mut right) = (from.0.min(to.0) - reach, from.0.max(to.0) + reach);
                if along.1.abs() > 0.5 {
                    // Where a steep line crosses this row.
                    let center = from.0 + (middle - from.1) * along.0 / along.1;
                    let around = reach * sqrtf(length) / along.1.abs() + 1.0;
                    (left, right) = (left.max(center - around), right.min(center + around));
                }
                let begin = (floorf(left) as i32).max(clip.x);
                let end = (floorf(right) as i32 + 1).min(clip.right());
                if begin >= end {
                    continue;
                }
                (first, last) = (first.min(begin), last.max(end));
                for x in begin..end {
                    let here = (x as f32 + 0.5 - from.0, middle - from.1);
                    let part = (here.0 * along.0 + here.1 * along.1) / length.max(1e-6);
                    let part = part.clamp(0.0, 1.0);
                    let away = (here.0 - part * along.0, here.1 - part * along.1);
                    let square = away.0 * away.0 + away.1 * away.1;
                    if square < reach * reach {
                        let coverage = &mut row[(x - clip.x) as usize];
                        *coverage = coverage.max((reach - sqrtf(square)).min(1.0));
                    }
                }
            }
            for x in first..last {
                let coverage = &mut row[(x - clip.x) as usize];
                self.span(y, x, x + 1, color, (*coverage * 255.0 + 0.5) as u32);
                *coverage = 0.0;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        font::{Face, Fonts, Style},
        paint::{Item, Shape, damage},
    };
    use alloc::rc::Rc;

    const WHITE: u32 = 0xFF_FFFF;
    const NUMBERS: [f32; 9] = [
        f32::NAN,
        f32::INFINITY,
        f32::NEG_INFINITY,
        f32::MAX,
        -1e9,
        -7.5,
        0.0,
        1e-30,
        33.3,
    ];

    fn path(outline: Outline, fill: Option<u32>, line: Option<(u32, f32)>) -> Shape {
        let outline = Rc::new(outline);
        Shape::Path {
            outline,
            fill,
            line,
        }
    }

    fn shown(shapes: Vec<Shape>, fonts: &mut Fonts) -> Vec<Item> {
        let shapes = shapes.into_iter();
        shapes
            .map(|shape| Item {
                visible: shape.area(fonts),
                shape,
            })
            .collect()
    }

    /// How bright each pixel becomes, without any limit to a part.
    fn drawn(shape: Shape) -> Picture {
        let mut picture = Picture::new(100, 100);
        let visible = picture.whole();
        picture.paint(&[Item { shape, visible }], visible, &mut Fonts::default());
        picture
    }

    fn brightness(picture: &Picture, x: i32, y: i32) -> f32 {
        (picture.pixels[(y * picture.width + x) as usize] & 0xFF) as f32 / 255.0
    }

    fn sum(picture: &Picture) -> f32 {
        let pixels = picture.pixels.iter();
        pixels.map(|pixel| (pixel & 0xFF) as f32 / 255.0).sum()
    }

    fn is_near(is: f32, should: f32, by: f32) -> bool {
        (is - should).abs() <= by
    }

    #[test]
    fn edges_are_as_strong_as_they_cover() {
        let picture = drawn(path(
            Outline::rect((10.25, 20.5), 30.0, 10.0, 0.0),
            Some(WHITE),
            None,
        ));
        for (x, y, should) in [
            (20, 25, 1.0),
            (9, 25, 0.0),
            (10, 25, 0.75),
            (40, 25, 0.25),
            (41, 25, 0.0),
            (20, 20, 0.5),
            (20, 30, 0.5),
            (20, 31, 0.0),
            (10, 20, 0.375),
        ] {
            assert!(
                is_near(brightness(&picture, x, y), should, 0.004),
                "{x} {y}"
            );
        }
        assert!(is_near(sum(&picture), 300.0, 0.5));
    }

    #[test]
    fn shapes_have_the_right_size() {
        let circle = Outline::circle((50.0, 50.0), 30.25);
        let filled = sum(&drawn(path(circle.clone(), Some(WHITE), None)));
        assert!(is_near(filled, 2874.8, 8.0), "{filled}");
        let ring = sum(&drawn(path(circle, None, Some((WHITE, 3.0)))));
        assert!(is_near(ring, 570.2, 6.0), "{ring}");
        let corners = [(10.3, 10.7), (90.1, 30.2), (40.6, 80.9)];
        let triangle = sum(&drawn(path(Outline::polygon(&corners), Some(WHITE), None)));
        assert!(is_near(triangle, 2505.5, 3.0), "{triangle}");
    }

    #[test]
    fn parts_that_overlap_are_filled_once() {
        let twice = Outline::path("M10 10h40v40h-40z M30 30h40v40h-40z").unwrap();
        assert_eq!(sum(&drawn(path(twice, Some(WHITE), None))), 2800.0);
        let hole = Outline::path("M10 10h40v40h-40z M20 20v20h20v-20z").unwrap();
        assert_eq!(sum(&drawn(path(hole, Some(WHITE), None))), 1200.0);
        // A color that is half transparent must not become stronger there.
        let twice = Outline::path("M10 10h40v40h-40z M30 30h40v40h-40z").unwrap();
        let half = drawn(path(twice, Some(0x80 << 24 | WHITE), None));
        assert_eq!(brightness(&half, 40, 40), brightness(&half, 20, 20));
    }

    #[test]
    fn lines_have_round_ends() {
        let line = Outline::line((20.0, 50.0), (80.0, 50.0));
        let picture = drawn(path(line, None, Some((WHITE, 10.0))));
        assert_eq!(brightness(&picture, 50, 45), 1.0);
        assert_eq!(brightness(&picture, 50, 44), 0.0);
        assert_eq!(brightness(&picture, 16, 49), 1.0);
        assert_eq!(brightness(&picture, 16, 45), 0.0);
        assert!(is_near(sum(&picture), 678.5, 3.0));
        // Thin lines become weaker instead of vanishing.
        let line = Outline::line((20.0, 50.5), (80.0, 50.5));
        let picture = drawn(path(line, None, Some((WHITE, 0.25))));
        assert!(is_near(brightness(&picture, 50, 50), 0.25, 0.01));
    }

    #[test]
    fn everything_is_inside_of_its_area() {
        let star = Outline::path("M50 20 58 42 81 42 62 56 69 78 50 65 31 78 38 56 19 42 42 42z");
        let curve = Outline::path("M20 80C20 20 80 20 80 80S50 99 50 50A20 9 30 1 1 60 60");
        let shadow = Shape::Shadow {
            rect: Rect::new(30, 30, 40, 30),
            radius: 6,
            blur: 12,
            color: 0,
        };
        let mut fonts = Fonts::default();
        for shape in [
            path(star.unwrap(), Some(WHITE), Some((WHITE, 4.5))),
            path(curve.clone().unwrap(), Some(WHITE), None),
            path(curve.unwrap(), None, Some((WHITE, 1.0))),
            path(
                Outline::line((9.9, 80.0), (90.0, 10.1)),
                None,
                Some((WHITE, 7.0)),
            ),
            shadow,
        ] {
            let area = shape.area(&mut fonts);
            let picture = drawn(shape);
            for y in 0..100 {
                for x in 0..100 {
                    let is_empty = brightness(&picture, x, y) == 0.0;
                    assert!(is_empty || area.contains((x, y)), "{x} {y}");
                }
            }
        }
    }

    fn scene(at: f32, fonts: &mut Fonts) -> Vec<Item> {
        let place = Rect::new(at as i32 + 60, 20, 40, 60);
        let card = Outline::rect((at + 60.3, 20.2), 40.0, 60.0, 6.0);
        let style = Style {
            face: Face::Bold,
            size: 33,
        };
        let below = fonts.below_middle(style, "♠");
        let shapes = vec![
            path(
                Outline::rect((0.0, 0.0), 200.0, 100.0, 0.0),
                Some(0x20_6040),
                None,
            ),
            Shape::Shadow {
                rect: place,
                radius: 6,
                blur: 14,
                color: 0x60 << 24,
            },
            path(card, Some(0xF8_F8F0), Some((0x40 << 24 | 0x80_8080, 1.5))),
            Shape::Text {
                x: place.x + 8,
                baseline: 50 + below,
                style,
                color: 0x10_1010,
                text: "♠".into(),
            },
            path(
                Outline::circle((150.0, 50.0), 31.7),
                Some(0x80 << 24 | WHITE),
                None,
            ),
            path(
                Outline::ellipse((40.0, 60.0), 35.0, 12.3),
                None,
                Some((0xFF_8000, 3.3)),
            ),
        ];
        shown(shapes, fonts)
    }

    #[test]
    fn a_repaired_area_equals_a_new_picture() {
        let mut fonts = Fonts::new();
        let (old, new) = (scene(3.7, &mut fonts), scene(21.4, &mut fonts));
        let mut repaired = Picture::new(200, 100);
        repaired.paint(&old, repaired.whole(), &mut fonts);
        repaired.paint(&new, damage(&old, &new), &mut fonts);
        let mut fresh = Picture::new(200, 100);
        fresh.paint(&new, fresh.whole(), &mut fonts);
        assert!(repaired.pixels == fresh.pixels);
        for place in 0..200 * 100 {
            let area = Rect::new(place % 200, place / 200, 1 + place % 7, 1 + place % 5);
            repaired.paint(&new, area, &mut fonts);
        }
        assert!(repaired.pixels == fresh.pixels);
    }

    #[test]
    fn shadows_fade_to_all_sides() {
        let shadow = |rect, radius, blur| {
            drawn(Shape::Shadow {
                rect,
                radius,
                blur,
                color: WHITE,
            })
        };
        let picture = shadow(Rect::new(30, 20, 40, 60), 8, 12);
        assert_eq!(brightness(&picture, 50, 50), 1.0);
        for step in 0..29 {
            assert!(brightness(&picture, step, 50) <= brightness(&picture, step + 1, 50));
            assert!(brightness(&picture, 50, step) <= brightness(&picture, 50, step + 1));
        }
        for y in 0..100 {
            for x in 0..50 {
                let here = brightness(&picture, x, y);
                assert_eq!(here, brightness(&picture, 99 - x, y));
                assert_eq!(here, brightness(&picture, x, 99 - y));
                // Neighbors are similar, so no edge can be seen.
                assert!(
                    is_near(here, brightness(&picture, x + 1, y), 0.08),
                    "{x} {y}"
                );
            }
        }
        let hard = shadow(Rect::new(30, 20, 40, 60), 0, 0);
        assert_eq!(sum(&hard), 2400.0);
        // Smaller than its blur.
        assert!(sum(&shadow(Rect::new(45, 45, 10, 10), 5, 20)) > 10.0);
    }

    #[test]
    fn any_number_is_harmless() {
        let mut picture = Picture::new(50, 40);
        let mut fonts = Fonts::default();
        for a in NUMBERS {
            for b in NUMBERS {
                for c in NUMBERS {
                    let shapes = [
                        Outline::rect((a, b), c, a, b),
                        Outline::ellipse((a, b), c, 9.0),
                        Outline::line((a, b), (c, 9.0)),
                        Outline::polygon(&[(a, b), (b, c), (c, a)]).scaled(c),
                        Outline::circle((9.0, 9.0), a).moved((b, c)),
                    ];
                    let shapes = shapes.map(|outline| path(outline, Some(1), Some((1, c))));
                    let items = shown(shapes.into(), &mut fonts);
                    let whole = picture.whole();
                    picture.paint(&items, whole, &mut fonts);
                }
            }
        }
        let numbers = [i32::MIN, -100, 0, 7, i32::MAX];
        for x in numbers {
            for width in numbers {
                for blur in numbers {
                    let shape = Shape::Shadow {
                        rect: Rect::new(x, x, width, 20),
                        radius: blur,
                        blur,
                        color: 0,
                    };
                    let items = shown(vec![shape], &mut fonts);
                    let whole = picture.whole();
                    picture.paint(&items, whole, &mut fonts);
                }
            }
        }
    }

    #[test]
    fn nothing_visible_draws_nothing() {
        let mut fonts = Fonts::new();
        let mut picture = Picture::new(200, 100);
        let mut items = scene(5.0, &mut fonts);
        let whole = picture.whole();
        picture.paint(&items, Rect::new(500, 20, 10, 10), &mut fonts);
        for item in &mut items {
            item.visible = Rect::new(20, 20, 0, 30);
        }
        picture.paint(&items, whole, &mut fonts);
        for item in scene(5.0, &mut fonts) {
            let shape = item.shape.faded(0.0);
            let visible = whole;
            picture.paint(&[Item { shape, visible }], whole, &mut fonts);
        }
        assert!(picture.pixels.iter().all(|pixel| *pixel == 0));
    }

    #[test]
    fn half_the_opacity_is_half_as_strong() {
        let circle = || path(Outline::circle((50.0, 50.0), 20.0), Some(WHITE), None);
        let (full, half) = (drawn(circle()), drawn(circle().faded(0.5)));
        assert!(is_near(sum(&half), sum(&full) / 2.0, 5.0));
    }
}
