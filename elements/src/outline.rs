//! Free shapes: rectangles, circles, polygons and the paths of an SVG picture.

use alloc::{string::String, vec, vec::Vec};
use libm::{ceilf, floorf, hypotf, sqrtf};

use crate::{paint::Rect, svg};

/// Nothing sensible is further away, and larger numbers lose their precision.
const FARTHEST: f32 = 30_000.0;
/// How far straight pieces may be away from a curve, in pixels.
const TOLERANCE: f32 = 0.05;
const MOST_PIECES: f32 = 64.0;
/// How far the points of a curve pull for a quarter of a circle.
const ROUND: f32 = 0.552_284_8;

pub type Point = (f32, f32);

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Step {
    Move(Point),
    Line(Point),
    /// With two points that pull the curve towards them.
    Curve(Point, Point, Point),
    /// Back to the last `Move`.
    Close,
}

impl Step {
    fn map(self, change: impl Fn(Point) -> Point) -> Self {
        match self {
            Step::Move(to) => Step::Move(change(to)),
            Step::Line(to) => Step::Line(change(to)),
            Step::Curve(a, b, to) => Step::Curve(change(a), change(b), change(to)),
            Step::Close => Step::Close,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Bounds {
    pub left: f32,
    pub top: f32,
    pub right: f32,
    pub bottom: f32,
}

/// Coordinates are pixels with fractions. Curves stay smooth in every size,
/// because they become straight pieces only when they are drawn.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Outline {
    steps: Vec<Step>,
}

impl Outline {
    pub fn new(steps: Vec<Step>) -> Self {
        let mut outline = Outline { steps };
        outline.change(|point| point);
        outline
    }

    pub fn rect((x, y): Point, width: f32, height: f32, radius: f32) -> Self {
        let (x, y, width, height) = (sound(x), sound(y), sound(width), sound(height));
        let (x, width) = (x + width.min(0.0), width.abs());
        let (y, height) = (y + height.min(0.0), height.abs());
        let (right, bottom) = (x + width, y + height);
        let radius = sound(radius).max(0.0).min(width / 2.0).min(height / 2.0);
        if radius < 0.01 {
            return Outline::polygon(&[(x, y), (right, y), (right, bottom), (x, bottom)]);
        }
        let pull = radius * (1.0 - ROUND);
        Outline::new(vec![
            Step::Move((x + radius, y)),
            Step::Line((right - radius, y)),
            Step::Curve((right - pull, y), (right, y + pull), (right, y + radius)),
            Step::Line((right, bottom - radius)),
            Step::Curve(
                (right, bottom - pull),
                (right - pull, bottom),
                (right - radius, bottom),
            ),
            Step::Line((x + radius, bottom)),
            Step::Curve((x + pull, bottom), (x, bottom - pull), (x, bottom - radius)),
            Step::Line((x, y + radius)),
            Step::Curve((x, y + pull), (x + pull, y), (x + radius, y)),
            Step::Close,
        ])
    }

    pub fn circle(center: Point, radius: f32) -> Self {
        Outline::ellipse(center, radius, radius)
    }

    pub fn ellipse((x, y): Point, across: f32, down: f32) -> Self {
        let (across, down) = (sound(across).abs(), sound(down).abs());
        let (a, b) = (across * ROUND, down * ROUND);
        let (left, right, top, bottom) = (x - across, x + across, y - down, y + down);
        Outline::new(vec![
            Step::Move((right, y)),
            Step::Curve((right, y + b), (x + a, bottom), (x, bottom)),
            Step::Curve((x - a, bottom), (left, y + b), (left, y)),
            Step::Curve((left, y - b), (x - a, top), (x, top)),
            Step::Curve((x + a, top), (right, y - b), (right, y)),
            Step::Close,
        ])
    }

    pub fn line(from: Point, to: Point) -> Self {
        Outline::new(vec![Step::Move(from), Step::Line(to)])
    }

    pub fn polygon(corners: &[Point]) -> Self {
        let Some((first, others)) = corners.split_first() else {
            return Outline::default();
        };
        let mut steps = vec![Step::Move(*first)];
        steps.extend(others.iter().map(|corner| Step::Line(*corner)));
        steps.push(Step::Close);
        Outline::new(steps)
    }

    /// Reads the data of an SVG path. The error says what is wrong and where.
    pub fn path(data: &str) -> Result<Self, String> {
        svg::read(data).map(Outline::new)
    }

    pub fn is_empty(&self) -> bool {
        self.steps.is_empty()
    }

    pub fn scaled(mut self, factor: f32) -> Self {
        self.change(|(x, y)| (x * factor, y * factor));
        self
    }

    pub fn moved(mut self, (right, down): Point) -> Self {
        self.change(|(x, y)| (x + right, y + down));
        self
    }

    fn change(&mut self, change: impl Fn(Point) -> Point) {
        for step in &mut self.steps {
            *step = step.map(&change).map(|(x, y)| (sound(x), sound(y)));
        }
    }

    /// A little too large for some curves, because the points that pull at
    /// them count too.
    pub fn bounds(&self) -> Option<Bounds> {
        let points = self.steps.iter().flat_map(|step| match *step {
            Step::Move(to) | Step::Line(to) => [Some(to), None, None],
            Step::Curve(a, b, to) => [Some(a), Some(b), Some(to)],
            Step::Close => [None; 3],
        });
        points.flatten().fold(None, |bounds, (x, y)| {
            let old = bounds.unwrap_or(Bounds {
                left: x,
                top: y,
                right: x,
                bottom: y,
            });
            Some(Bounds {
                left: old.left.min(x),
                top: old.top.min(y),
                right: old.right.max(x),
                bottom: old.bottom.max(y),
            })
        })
    }

    /// The pixels it can touch with a line of this width.
    pub fn area(&self, width: f32) -> Rect {
        let Some(bounds) = self.bounds() else {
            return Rect::default();
        };
        let around = sound(width).max(0.0) / 2.0 + 1.0;
        let (x, y) = (floorf(bounds.left - around), floorf(bounds.top - around));
        Rect::new(
            x as i32,
            y as i32,
            (ceilf(bounds.right + around) - x) as i32,
            (ceilf(bounds.bottom + around) - y) as i32,
        )
    }

    /// Whether a point is inside. Open shapes count as closed.
    pub fn contains(&self, (x, y): Point) -> bool {
        let mut turns = 0;
        self.pieces(true, |from, to| {
            if (from.1 <= y) != (to.1 <= y) {
                let part = (y - from.1) / (to.1 - from.1);
                if from.0 + part * (to.0 - from.0) > x {
                    turns += if from.1 < to.1 { 1 } else { -1 };
                }
            }
        });
        turns != 0
    }

    /// The outline in straight pieces. With `closed`, every part ends where it
    /// began, as it is needed to fill it.
    pub(crate) fn pieces(&self, closed: bool, mut add: impl FnMut(Point, Point)) {
        let (mut start, mut here) = ((0.0, 0.0), (0.0, 0.0));
        for step in &self.steps {
            match *step {
                Step::Move(to) => {
                    if closed && here != start {
                        add(here, start);
                    }
                    (start, here) = (to, to);
                }
                Step::Line(to) => {
                    add(here, to);
                    here = to;
                }
                Step::Curve(a, b, to) => {
                    let from = here;
                    let count = count_of_pieces([from, a, b, to]);
                    for index in 1..=count {
                        let next = if index == count {
                            to
                        } else {
                            on_curve([from, a, b, to], index as f32 / count as f32)
                        };
                        add(here, next);
                        here = next;
                    }
                }
                Step::Close => {
                    if here != start {
                        add(here, start);
                    }
                    here = start;
                }
            }
        }
        if closed && here != start {
            add(here, start);
        }
    }
}

pub(crate) fn sound(number: f32) -> f32 {
    if number.is_nan() {
        0.0
    } else {
        number.clamp(-FARTHEST, FARTHEST)
    }
}

fn on_curve([from, a, b, to]: [Point; 4], part: f32) -> Point {
    let rest = 1.0 - part;
    let weights = [
        rest * rest * rest,
        3.0 * rest * rest * part,
        3.0 * rest * part * part,
        part * part * part,
    ];
    let sum =
        |[p, q, r, s]: [f32; 4]| p * weights[0] + q * weights[1] + r * weights[2] + s * weights[3];
    (sum([from.0, a.0, b.0, to.0]), sum([from.1, a.1, b.1, to.1]))
}

fn count_of_pieces([from, a, b, to]: [Point; 4]) -> u32 {
    let bend = |p: Point, q: Point, r: Point| hypotf(p.0 - 2.0 * q.0 + r.0, p.1 - 2.0 * q.1 + r.1);
    let bend = bend(from, a, b).max(bend(a, b, to));
    ceilf(sqrtf(0.75 * bend / TOLERANCE)).clamp(1.0, MOST_PIECES) as u32
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn shapes_contain_what_is_inside() {
        let card = Outline::rect((10.0, 10.0), 60.0, 80.0, 8.0);
        assert!(card.contains((40.0, 50.0)) && card.contains((10.5, 50.0)));
        assert!(!card.contains((10.5, 10.5)) && !card.contains((71.0, 50.0)));
        let ellipse = Outline::ellipse((0.0, 0.0), 20.0, 5.0);
        assert!(ellipse.contains((19.0, 0.0)) && !ellipse.contains((0.0, 6.0)));
        // The inner square turns the other way.
        let frame = Outline::path("M0 0h30v30h-30z M10 10v10h10v-10z").unwrap();
        assert!(frame.contains((5.0, 15.0)) && !frame.contains((15.0, 15.0)));
        assert!(!Outline::default().contains((0.0, 0.0)));
    }

    #[test]
    fn shapes_can_be_moved_and_scaled() {
        let triangle = Outline::polygon(&[(0.0, 0.0), (10.0, 0.0), (5.0, 8.0)]);
        let bounds = triangle.scaled(2.0).moved((5.0, -4.0)).bounds();
        let expected = Bounds {
            left: 5.0,
            top: -4.0,
            right: 25.0,
            bottom: 12.0,
        };
        assert_eq!(bounds, Some(expected));
        assert_eq!(Outline::polygon(&[]).bounds(), None);
    }

    #[test]
    fn a_negative_size_is_the_same_box() {
        let expected = Outline::rect((10.0, 10.0), 20.0, 30.0, 4.0);
        assert_eq!(Outline::rect((30.0, 40.0), -20.0, -30.0, 4.0), expected);
    }
}
