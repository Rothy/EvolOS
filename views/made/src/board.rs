//! What stands on a board, in the coordinates that its author chose.

mod draw;
mod place;
pub mod work;

use alloc::{rc::Rc, string::String, vec::Vec};
use core::ops::Range;
use evolos_elements::{
    content::Align,
    outline::{Bounds, Outline},
};

use crate::Id;
pub use draw::{Moved, draw, draw_use};
pub use place::{Spot, spot};

pub type Point = (f32, f32);

#[derive(Clone, Debug, PartialEq)]
pub struct Board {
    pub size: Point,
    pub background: Option<u32>,
    /// An own element between others. It keeps its size.
    pub is_element: bool,
    /// The later ones are above.
    pub pieces: Vec<Piece>,
    /// Whatever the user can touch or that has a name of its own. The ones
    /// inside of others come later.
    pub things: Vec<Thing>,
    /// Whether it wants to know where the pointer is.
    pub hears_pointer: bool,
    /// Where own elements stand on it.
    pub uses: Vec<Use>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Use {
    /// Its place in the list of own elements.
    pub element: usize,
    pub pieces: Range<usize>,
    pub area: Bounds,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Piece {
    pub form: Form,
    pub fill: Option<u32>,
    /// Its color and its width.
    pub line: Option<(u32, f32)>,
    pub bounds: Bounds,
    /// The innermost thing it belongs to.
    pub thing: Option<usize>,
}

/// The height of a line of text, as a part of the size of its letters.
pub const LINE: f32 = 1.25;

#[derive(Clone, Debug, PartialEq)]
pub enum Form {
    Rect { radius: f32 },
    Path(Rc<Outline>, Point),
    Line(Point, Point),
    Text(Writing),
    Shadow { radius: f32 },
}

/// `at` is the middle of the letters in the first line.
#[derive(Clone, Debug, PartialEq)]
pub struct Writing {
    pub text: String,
    pub at: Point,
    pub size: f32,
    pub align: Align,
    pub is_bold: bool,
    pub limit: Option<Limit>,
}

/// The room for a text.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Limit {
    pub width: f32,
    pub lines: usize,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Thing {
    pub id: Id,
    pub parent: Option<usize>,
    pub pieces: Range<usize>,
    /// Where the later entries of the same repetition end.
    pub rest: usize,
    pub has_press: bool,
    /// Whether it can be dragged at some time, and now.
    pub has_drag: bool,
    pub is_draggable: bool,
    pub takes_rest: bool,
    pub has_drop: bool,
    /// Whether it stays the same thing in another place.
    pub is_named: bool,
    pub bounds: Bounds,
    /// Tells where it is. Its size may change without a move.
    pub anchor: Point,
}

impl Thing {
    /// The pieces that move with it.
    pub fn moving(&self, with_rest: bool) -> Range<usize> {
        let end = if with_rest { self.rest } else { 0 };
        self.pieces.start..end.max(self.pieces.end)
    }

    pub fn is_usable(&self) -> bool {
        self.has_press || self.is_draggable
    }
}

impl Board {
    /// How much there is to see of an own element.
    pub fn visible(&self, one: &Use) -> usize {
        let pieces = self.pieces[one.pieces.clone()].iter();
        pieces.filter(|piece| piece.is_visible()).count()
    }

    pub fn find(&self, id: Id) -> Option<&Thing> {
        self.things.iter().find(|thing| thing.id == id)
    }

    /// The thing and everything it lies in, from the inside.
    fn around(&self, thing: Option<usize>) -> impl Iterator<Item = &Thing> {
        let first = thing.map(|thing| &self.things[thing]);
        core::iter::successors(first, |thing| {
            thing.parent.map(|parent| &self.things[parent])
        })
    }

    /// What the pointer means at a place. Whatever cannot be used lets it
    /// through.
    pub fn at(&self, place: Point, reach: f32) -> Option<&Thing> {
        let mut pieces = self.pieces.iter().rev();
        pieces.find_map(|piece| {
            let mut around = self.around(piece.thing);
            let thing = around.find(|thing| thing.has_press || thing.has_drag)?;
            piece.contains(place, reach).then_some(thing)
        })
    }

    /// The thing itself or the nearest one around it that fits.
    pub fn nearest(&self, id: Id, fits: impl Fn(&Thing) -> bool) -> Option<&Thing> {
        let first = self.things.iter().position(|thing| thing.id == id);
        self.around(first).find(|thing| fits(thing))
    }

    /// Where something that covers `area` can be dropped. What it covers most
    /// comes first.
    pub fn below(&self, area: Bounds, without: &Range<usize>) -> Vec<Id> {
        const SAMPLES: u16 = 12;
        let mut found: Vec<(Id, u32)> = Vec::new();
        let mut pieces = Vec::new();
        for (index, piece) in self.pieces.iter().enumerate().rev() {
            if without.contains(&index) || !overlap(piece.bounds, area) {
                continue;
            }
            if let Some(thing) = self.around(piece.thing).find(|thing| thing.has_drop) {
                pieces.push((piece, thing.id));
                if !found.iter().any(|(id, _)| *id == thing.id) {
                    found.push((thing.id, 0));
                }
            }
        }
        for sample in 0..SAMPLES * SAMPLES {
            let part = |step: u16| (f32::from(step) + 0.5) / f32::from(SAMPLES);
            let place = (
                area.left + (area.right - area.left) * part(sample % SAMPLES),
                area.top + (area.bottom - area.top) * part(sample / SAMPLES),
            );
            let mut pieces = pieces.iter();
            if let Some((_, top)) = pieces.find(|(piece, _)| piece.contains(place, 0.0))
                && let Some((_, count)) = found.iter_mut().find(|(id, _)| id == top)
            {
                *count += 1;
            }
        }
        // With the same area, the upper one stays first.
        found.sort_by_key(|(_, count)| core::cmp::Reverse(*count));
        found.into_iter().map(|(id, _)| id).collect()
    }
}

impl Piece {
    /// The inside counts too, even if only a line is drawn around it.
    fn contains(&self, place: Point, reach: f32) -> bool {
        let half = reach + self.line.map_or(0.0, |(_, width)| width / 2.0);
        if !contains(self.bounds, place, half) {
            return false;
        }
        match &self.form {
            Form::Rect { .. } | Form::Text(_) => true,
            Form::Path(outline, at) => outline.contains((place.0 - at.0, place.1 - at.1)),
            Form::Line(from, to) => distance(place, *from, *to) <= half + 2.0,
            Form::Shadow { .. } => false,
        }
    }

    pub fn is_visible(&self) -> bool {
        let shines = |color: u32| color >> 24 < 0xFF;
        self.fill.is_some_and(shines) || self.line.is_some_and(|(color, _)| shines(color))
    }
}

fn contains(bounds: Bounds, (x, y): Point, reach: f32) -> bool {
    (bounds.left - reach..=bounds.right + reach).contains(&x)
        && (bounds.top - reach..=bounds.bottom + reach).contains(&y)
}

/// From a place to the nearest point of a line.
fn distance((x, y): Point, from: Point, to: Point) -> f32 {
    let (across, down) = (to.0 - from.0, to.1 - from.1);
    let length = across * across + down * down;
    let part = if length > 0.0 {
        (((x - from.0) * across + (y - from.1) * down) / length).clamp(0.0, 1.0)
    } else {
        0.0
    };
    libm::hypotf(x - from.0 - part * across, y - from.1 - part * down)
}

pub fn moved(bounds: Bounds, (right, down): Point) -> Bounds {
    Bounds {
        left: bounds.left + right,
        top: bounds.top + down,
        right: bounds.right + right,
        bottom: bounds.bottom + down,
    }
}

fn overlap(one: Bounds, other: Bounds) -> bool {
    one.left < other.right
        && other.left < one.right
        && one.top < other.bottom
        && other.top < one.bottom
}

/// Everything together. `None` for nothing.
pub fn together(bounds: impl IntoIterator<Item = Bounds>) -> Option<Bounds> {
    bounds.into_iter().reduce(|one, other| Bounds {
        left: one.left.min(other.left),
        top: one.top.min(other.top),
        right: one.right.max(other.right),
        bottom: one.bottom.max(other.bottom),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn id(element: u16) -> Id {
        Id {
            element,
            row: 0,
            part: 1,
        }
    }

    fn rect(left: f32, top: f32, right: f32, bottom: f32, thing: Option<usize>) -> Piece {
        Piece {
            form: Form::Rect { radius: 0.0 },
            fill: Some(0),
            line: None,
            bounds: Bounds {
                left,
                top,
                right,
                bottom,
            },
            thing,
        }
    }

    fn thing(element: u16, pieces: Range<usize>, bounds: Bounds) -> Thing {
        Thing {
            id: id(element),
            parent: None,
            rest: pieces.end,
            pieces,
            has_press: false,
            has_drag: false,
            is_draggable: false,
            takes_rest: false,
            has_drop: false,
            is_named: false,
            anchor: (bounds.left, bounds.top),
            bounds,
        }
    }

    fn board(pieces: Vec<Piece>, things: Vec<Thing>) -> Board {
        Board {
            size: (100.0, 100.0),
            background: None,
            is_element: false,
            pieces,
            things,
            hears_pointer: false,
            uses: Vec::new(),
        }
    }

    #[test]
    fn the_topmost_usable_thing_gets_the_pointer() {
        let pieces = Vec::from([
            rect(0.0, 0.0, 50.0, 50.0, Some(0)),
            rect(20.0, 20.0, 70.0, 70.0, Some(1)),
            rect(0.0, 0.0, 100.0, 100.0, None),
        ]);
        let mut below = thing(1, 0..1, pieces[0].bounds);
        below.has_press = true;
        let mut above = thing(2, 1..2, pieces[1].bounds);
        above.has_press = true;
        let mut board = board(pieces, Vec::from([below, above]));
        assert_eq!(board.at((30.0, 30.0), 0.0).unwrap().id, id(2));
        assert_eq!(board.at((10.0, 10.0), 0.0).unwrap().id, id(1));
        assert!(board.at((90.0, 10.0), 0.0).is_none());
        board.things[1].has_press = false;
        board.things[1].has_drop = true;
        assert_eq!(board.at((30.0, 30.0), 0.0).unwrap().id, id(1));
    }

    #[test]
    fn a_line_is_easy_to_hit_and_its_corner_is_not() {
        let mut line = rect(0.0, 0.0, 100.0, 100.0, Some(0));
        line.form = Form::Line((0.0, 0.0), (100.0, 100.0));
        assert!(line.contains((50.0, 52.0), 0.0));
        assert!(!line.contains((90.0, 10.0), 0.0));
    }

    #[test]
    fn the_most_covered_place_is_the_first_choice() {
        let pieces = Vec::from([
            rect(0.0, 0.0, 40.0, 100.0, Some(0)),
            rect(40.0, 0.0, 80.0, 100.0, Some(1)),
            rect(40.0, 0.0, 80.0, 20.0, Some(2)),
        ]);
        let mut things: Vec<Thing> = (0..3)
            .map(|at| {
                let bounds = pieces[at].bounds;
                thing(at as u16, at..at + 1, bounds)
            })
            .collect();
        things.iter_mut().for_each(|thing| thing.has_drop = true);
        let board = board(pieces, things);
        let area = |left, right| Bounds {
            left,
            right,
            top: 5.0,
            bottom: 60.0,
        };
        assert_eq!(
            board.below(area(10.0, 60.0), &(0..0)),
            [id(0), id(1), id(2)]
        );
        assert_eq!(
            board.below(area(30.0, 80.0), &(0..0)),
            [id(1), id(2), id(0)]
        );
        assert_eq!(board.below(area(30.0, 80.0), &(1..2)), [id(2), id(0)]);
        assert_eq!(board.below(area(85.0, 95.0), &(0..0)), []);
    }
}
