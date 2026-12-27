//! Estimates how long it takes to draw a piece.

use evolos_elements::outline::{Bounds, Outline};
use libm::roundf;

use super::{Form, Piece, Point};

/// Together for all boards of a view, about as many nanoseconds. A board can
/// still be painted completely more than a hundred times.
pub const MOST: u64 = 400_000_000;
/// The screen that counts, so that a view is too much everywhere or nowhere.
const SCREEN: Point = (1920.0, 1080.0);
/// For a pixel inside of a box, inside of another shape and in a soft edge.
const FLAT: f32 = 1.0;
const FILLED: f32 = 3.0;
const EDGE: f32 = 8.0;
/// For an edge in a row, and for a letter without its pixels.
const CROSSED: f32 = 15.0;
const LETTER: f32 = 30.0;
/// The widest soft edge of a shadow.
const BLUR: f32 = 16.0;

/// The part of a board that is seen, in pixels.
#[derive(Clone, Copy)]
pub struct Sight {
    size: Point,
    scale: f32,
}

impl Sight {
    pub fn new(size: Point, is_element: bool) -> Self {
        let fits = (SCREEN.0 / size.0).min(SCREEN.1 / size.1);
        let scale = if is_element { fits.min(1.0) } else { fits };
        Sight { size, scale }
    }

    /// The seen width and height of an area.
    fn seen(self, bounds: Bounds) -> Point {
        let side = |from: f32, to: f32, most: f32| {
            let length = to.clamp(0.0, most) - from.clamp(0.0, most);
            if to < 0.0 || from > most {
                0.0
            } else {
                length.max(0.0) * self.scale + 1.0
            }
        };
        (
            side(bounds.left, bounds.right, self.size.0),
            side(bounds.top, bounds.bottom, self.size.1),
        )
    }

    pub fn work(self, piece: &Piece) -> u64 {
        if !piece.is_visible() {
            return 0;
        }
        let thick = piece.line.map_or(0.0, |(_, width)| width);
        let bounds = Bounds {
            left: piece.bounds.left - thick / 2.0,
            top: piece.bounds.top - thick / 2.0,
            right: piece.bounds.right + thick / 2.0,
            bottom: piece.bounds.bottom + thick / 2.0,
        };
        let (width, height) = self.seen(bounds);
        if width == 0.0 || height == 0.0 {
            return 1;
        }
        let around = 2.0 * (width + height);
        let area = width * height;
        let thick = (thick * self.scale).max(1.0);
        let fill = piece.fill.map_or(0.0, |_| area);
        let work = match &piece.form {
            Form::Rect { .. } => {
                let line = piece.line.map_or(0.0, |_| (around * thick).min(area));
                (fill + line) * FLAT + around * EDGE
            }
            Form::Shadow { .. } => area * FLAT + around * BLUR * EDGE,
            Form::Line(from, to) => self.line(*from, *to, thick).min(area) * EDGE,
            Form::Path(outline, at) => self.path(outline, *at, piece.line.map(|_| thick), fill),
            Form::Text(text) => {
                let letters = text.text.len() as f32;
                letters * LETTER + area * FLAT
            }
        };
        roundf(work) as u64
    }

    /// The pixels that a line touches.
    fn line(self, from: Point, to: Point, thick: f32) -> f32 {
        let bounds = Bounds {
            left: from.0.min(to.0),
            top: from.1.min(to.1),
            right: from.0.max(to.0),
            bottom: from.1.max(to.1),
        };
        let (width, height) = self.seen(bounds);
        (width + height + thick) * thick
    }

    fn path(self, outline: &Outline, at: Point, thick: Option<f32>, fill: f32) -> f32 {
        let mut work = fill * FILLED;
        outline.pieces(true, |from, to| {
            let (from, to) = ((from.0 + at.0, from.1 + at.1), (to.0 + at.0, to.1 + at.1));
            if let Some(thick) = thick {
                work += self.line(from, to, thick) * EDGE;
            }
            if fill > 0.0 {
                work += self.line(from, to, 1.0) * CROSSED;
            }
        });
        work
    }
}
