//! Turns the things of a board into shapes.

use alloc::{
    collections::BTreeMap,
    format,
    rc::Rc,
    string::{String, ToString},
    vec::Vec,
};
use evolos_elements::{
    content::Align,
    font::wrap,
    outline::{Bounds, Outline},
    paint::faded,
    style::{RAISED_MORE, TEXT},
};
use evolos_script::Value;
use evolos_view_parts::description::{self, Numbers, Paint, Shape, Thing};

use super::{
    act::Deed,
    look::{Look, mixed, source},
};
use crate::{
    Id,
    board::{
        self, Board, Form, LINE, Limit, Piece, Point, Use, Writing, moved, together, work::Sight,
    },
};

const FARTHEST: f64 = 1e6;
const LARGEST_BOARD: f64 = 20_000.0;
const LETTERS: f32 = 18.0;
/// The part of the size that a letter is wide, on average.
const LETTER_WIDTH: f32 = 0.55;
const SHADOW: u32 = 0x9C00_0000;
/// Where a shadow without a soft edge lies.
const BELOW: Point = (2.0, 3.0);
const MOST_PATHS: usize = 500;
const TOO_MUCH_WORK: &str = "Drawing this takes too long. Use fewer or smaller shapes, shadows and lines, above all large ones that lie over each other.";

/// Paths are long, and most of them stay the same.
#[derive(Debug, Default)]
pub struct Paths(BTreeMap<String, Result<Rc<Outline>, String>>);

impl Paths {
    fn get(&mut self, data: String) -> Result<Rc<Outline>, String> {
        if self.0.len() >= MOST_PATHS && !self.0.contains_key(&data) {
            self.0.clear();
        }
        let new = |data: &String| Outline::path(data).map(Rc::new);
        let path = self.0.entry(data);
        path.or_insert_with_key(new).clone()
    }
}

/// What is on a board so far, and what applies to the next thing.
struct Canvas {
    pieces: Vec<Piece>,
    things: Vec<board::Thing>,
    uses: Vec<Use>,
    parent: Option<usize>,
    by: Point,
    opacity: f32,
}

/// How a shape is painted.
struct Colors {
    fill: Option<u32>,
    line: Option<(u32, f32)>,
    has_shadow: bool,
}

impl Look<'_> {
    pub fn board(&mut self, board: &description::Board, line: u32) -> Board {
        let mut side = |calc| {
            let side = self.number(calc, line).unwrap_or(100.0);
            side.clamp(1.0, LARGEST_BOARD) as f32
        };
        let size = (side(&board.size[0]), side(&board.size[1]));
        let background = board.background.as_ref();
        let background = background.and_then(|paint| self.color(paint, 1.0, line));
        let mut canvas = Canvas {
            pieces: Vec::new(),
            things: Vec::new(),
            uses: Vec::new(),
            parent: None,
            by: (0.0, 0.0),
            opacity: 1.0,
        };
        self.things(&mut canvas, &board.content);
        self.limit(&mut canvas.pieces, Sight::new(size, board.is_element), line);
        let listeners = [&board.down, &board.moved, &board.up];
        Board {
            size,
            background,
            is_element: board.is_element,
            pieces: canvas.pieces,
            things: canvas.things,
            uses: canvas.uses,
            hears_pointer: listeners.into_iter().any(Option::is_some),
        }
    }

    /// Leaves out what a picture has no time for.
    fn limit(&mut self, pieces: &mut [Piece], sight: Sight, line: u32) {
        for piece in pieces {
            let left = self.work.checked_sub(sight.work(piece));
            self.work = left.unwrap_or(0);
            if left.is_none() {
                (piece.fill, piece.line) = (None, None);
                self.wrong(line, TOO_MUCH_WORK);
            }
        }
    }

    fn things(&mut self, to: &mut Canvas, content: &[Thing]) {
        for thing in content {
            self.thing(to, thing);
        }
    }

    fn thing(&mut self, to: &mut Canvas, thing: &Thing) {
        if self.is_over() || !self.is_true(thing.condition.as_ref()) {
            return;
        }
        if let Shape::Each { each, content } = &thing.shape {
            let first = to.things.len();
            self.each(thing.number, thing.line, each, |look| {
                look.things(to, content);
            });
            let end = to.pieces.len();
            for thing in &mut to.things[first..] {
                if thing.parent == to.parent && thing.rest == 0 {
                    thing.rest = end;
                }
            }
            return;
        }
        let can_be_touched = thing.press.is_some()
            || thing.drag.is_some()
            || thing.drop.is_some()
            || thing.key.is_some();
        if !can_be_touched {
            self.shape(to, thing, false);
            return;
        }
        let first = to.pieces.len();
        let place = to.things.len();
        let named = self.touch(thing, to.parent, first);
        to.things.push(named);
        let parent = to.parent.replace(place);
        let anchor = self.shape(to, thing, true);
        to.parent = parent;
        let new = &to.pieces[first..];
        let visible = new.iter().filter(|piece| piece.is_visible());
        let bounds = together(visible.map(|piece| piece.bounds));
        let bounds = bounds.or_else(|| together(new.iter().map(|piece| piece.bounds)));
        let end = to.pieces.len();
        let named = &mut to.things[place];
        named.pieces = first..end;
        named.bounds = bounds.unwrap_or(point(anchor.unwrap_or_default()));
        named.anchor = anchor.unwrap_or((named.bounds.left, named.bounds.top));
    }

    fn touch(&mut self, thing: &Thing, parent: Option<usize>, first: usize) -> board::Thing {
        let drag = thing.drag.as_ref().map(|drag| self.calc(drag));
        let drag = drag.filter(|value| {
            let is_empty = value.as_text().is_some_and(str::is_empty);
            !value.is_nothing() && value.as_flag() != Some(false) && !is_empty
        });
        let key = thing.key.as_ref().map(|key| self.calc(key));
        let key = key.filter(|key| !key.is_nothing()).map(|key| key.text());
        // The same name twice would be two places for one thing.
        let key = key.filter(|key| self.names.insert(key.clone()));
        let id = match &key {
            Some(key) => Id {
                element: u16::MAX,
                row: key.bytes().fold(1, |hash, byte| mixed(hash, byte.into())),
                part: 1,
            },
            None => Id {
                element: thing.number,
                row: self.row,
                part: 1,
            },
        };
        let is_draggable = drag.is_some();
        let deed = Deed::Thing {
            press: thing.press.clone(),
            drop: thing.drop.clone(),
            drag,
        };
        board::Thing {
            id: self.act(id, deed),
            parent,
            pieces: first..first,
            rest: 0,
            has_press: thing.press.is_some(),
            has_drag: thing.drag.is_some(),
            is_draggable,
            takes_rest: thing.takes_rest,
            has_drop: thing.drop.is_some(),
            is_named: key.is_some(),
            bounds: point((0.0, 0.0)),
            anchor: (0.0, 0.0),
        }
    }

    /// Adds the shapes, and returns where the author placed them.
    fn shape(&mut self, to: &mut Canvas, thing: &Thing, can_be_touched: bool) -> Option<Point> {
        let line = thing.line;
        if !self.take(line, 0) {
            return None;
        }
        let opacity = thing.look.opacity.as_ref();
        let opacity = opacity.and_then(|opacity| self.number(opacity, line));
        let opacity = to.opacity * opacity.unwrap_or(1.0).clamp(0.0, 1.0) as f32;
        match &thing.shape {
            Shape::Rect { place, round } => {
                let [x, y, width, height] = self.numbers(place, line)?;
                let round = round.as_ref().and_then(|round| self.number(round, line));
                let least = width.abs().min(height.abs());
                let radius = (round.unwrap_or(0.0).max(0.0) as f32).min(least / 2.0);
                let bounds = Bounds {
                    left: x.min(x + width),
                    top: y.min(y + height),
                    right: x.max(x + width),
                    bottom: y.max(y + height),
                };
                let colors = self.colors(thing, opacity, can_be_touched);
                to.shape(Form::Rect { radius }, bounds, colors, Some(radius));
                Some(to.placed((x, y)))
            }
            Shape::Circle(place) => {
                let [x, y, radius] = self.numbers(place, line)?;
                let colors = self.colors(thing, opacity, can_be_touched);
                let radius = radius.abs();
                to.path(
                    Outline::circle((0.0, 0.0), radius),
                    (x, y),
                    colors,
                    Some(radius),
                );
                Some(to.placed((x, y)))
            }
            Shape::Ellipse(place) => {
                let [x, y, wide, high] = self.numbers(place, line)?;
                let colors = self.colors(thing, opacity, can_be_touched);
                let (wide, high) = (wide.abs(), high.abs());
                let outline = Outline::ellipse((0.0, 0.0), wide, high);
                to.path(outline, (x, y), colors, Some(wide.min(high)));
                Some(to.placed((x, y)))
            }
            Shape::Line(place) => {
                let [x, y, right, bottom] = self.numbers(place, line)?;
                let colors = self.colors(thing, opacity, can_be_touched);
                let stroke = colors.fill.map(|fill| (fill, 2.0));
                let colors = Colors {
                    line: colors.line.or(stroke),
                    fill: None,
                    ..colors
                };
                let (from, end) = (to.placed((x, y)), to.placed((right, bottom)));
                let bounds = together([point(from), point(end)])?;
                let bounds = moved(bounds, (-to.by.0, -to.by.1));
                to.shape(Form::Line(from, end), bounds, colors, None);
                Some(from)
            }
            Shape::Polygon(corners) => {
                let corners = self.corners(corners, line)?;
                let colors = self.colors(thing, opacity, can_be_touched);
                to.path(Outline::polygon(&corners), (0.0, 0.0), colors, None);
                None
            }
            Shape::Path { data, at } => {
                let data = self.text(data);
                let at = self.place(at.as_ref(), line)?;
                if !self.take(line, data.len()) {
                    return None;
                }
                match self.paths.get(data) {
                    Ok(outline) => {
                        let colors = self.colors(thing, opacity, can_be_touched);
                        to.known_path(outline, at, colors, None);
                    }
                    Err(text) => self.hint(line, format!("This path cannot be drawn. {text}")),
                }
                Some(to.placed(at))
            }
            Shape::Text(writing) => {
                let at = self.place(writing.at.as_ref(), line)?;
                self.writing(to, thing, writing, at, opacity)?;
                Some(to.placed(at))
            }
            Shape::Element { element, with, at } => {
                let at = self.place(at.as_ref(), line)?;
                let with = with.iter().map(|calc| self.calc(calc)).collect();
                let view = self.view;
                let own = &view.elements()[*element];
                let first = to.pieces.len();
                let shadow = self.shadow(to, thing);
                let [width, height] = own.size.map(|side| side as f32);
                let area = Bounds {
                    left: at.0,
                    top: at.1,
                    right: at.0 + width,
                    bottom: at.1 + height,
                };
                if can_be_touched {
                    to.piece(Form::Rect { radius: 0.0 }, area, None, None);
                }
                let part = format!("element {}", own.name);
                self.inside(part, with, |look| {
                    look.nested(to, &own.content, at, opacity);
                });
                to.cast(shadow);
                to.uses.push(Use {
                    element: *element,
                    pieces: first..to.pieces.len(),
                    area: moved(area, to.by),
                });
                Some(to.placed(at))
            }
            Shape::Group { content, at } => {
                let at = self.place(at.as_ref(), line)?;
                let shadow = self.shadow(to, thing);
                self.nested(to, content, at, opacity);
                to.cast(shadow);
                Some(to.placed(at))
            }
            Shape::Each { .. } => None,
        }
    }

    fn nested(&mut self, to: &mut Canvas, content: &[Thing], at: Point, opacity: f32) {
        let before = (to.by, to.opacity);
        (to.by, to.opacity) = (to.placed(at), opacity);
        self.things(to, content);
        (to.by, to.opacity) = before;
    }

    fn writing(
        &mut self,
        to: &mut Canvas,
        thing: &Thing,
        writing: &description::Writing,
        (x, y): Point,
        opacity: f32,
    ) -> Option<()> {
        let line = thing.line;
        let text = self.text(&writing.text);
        if !self.take(line, text.len()) {
            return None;
        }
        let size = writing.size.as_ref();
        let size = size.map(|size| self.number(size, line));
        let size = size.flatten().map_or(LETTERS, |size| size as f32);
        let align = match &*self.text(&writing.align) {
            "center" => Align::Center,
            "right" => Align::End,
            _ => Align::Start,
        };
        let is_bold = writing.is_bold.is_some() && self.is_true(writing.is_bold.as_ref());
        let mut colors = self.colors(thing, opacity, true);
        let fill = thing.look.fill.is_none();
        let fill = fill.then(|| faded(TEXT, opacity));
        // Letters have no outline of their own.
        let stroke = colors.line.take().map(|(color, _)| color);
        colors.fill = colors.fill.or(stroke).or(fill);
        let limit = writing.width.as_ref();
        let limit = limit.and_then(|width| self.number(width, line));
        let limit = limit.filter(|width| *width > 0.0).map(near);
        let lines = writing.lines.as_ref();
        let lines = lines.and_then(|lines| self.number(lines, line));
        let lines = lines.map_or(usize::MAX, |lines| lines.max(1.0) as usize);
        let limit = limit.map(|width| Limit { width, lines });
        // With a width, only the fonts know where the lines end.
        let rows: Vec<&str> = match limit {
            Some(_) => Vec::from([&*text]),
            None => text.split('\n').take(lines).collect(),
        };
        for (row, text) in rows.into_iter().enumerate() {
            let y = y + row as f32 * LINE * size;
            let letter = LETTER_WIDTH * size;
            let mut width = letter * text.chars().count() as f32;
            let mut below = 0.0;
            if let Some(limit) = limit {
                let letters: Vec<(char, f32)> = text.chars().map(|one| (one, letter)).collect();
                let count = wrap(&letters, limit.width).len().min(limit.lines);
                below = (count - 1) as f32 * LINE * size;
                if count > 1 {
                    width = limit.width;
                }
                width = width.min(limit.width);
            }
            let left = match align {
                Align::Start => x,
                Align::Center => x - width / 2.0,
                Align::End => x - width,
            };
            let bounds = Bounds {
                left,
                top: y - size / 2.0,
                right: left + width,
                bottom: y + below + size / 2.0,
            };
            let writing = Writing {
                text: text.to_string(),
                at: to.placed((x, y)),
                size,
                align,
                is_bold,
                limit,
            };
            let colors = Colors { ..colors };
            to.shape(Form::Text(writing), bounds, colors, None);
        }
        Some(())
    }

    /// A place for the shadow of several shapes, below them.
    fn shadow(&mut self, to: &mut Canvas, thing: &Thing) -> Option<usize> {
        let shadow = thing.look.shadow.as_ref();
        if shadow.is_none() || !self.is_true(shadow) {
            return None;
        }
        to.piece(Form::Shadow { radius: 0.0 }, point((0.0, 0.0)), None, None);
        Some(to.pieces.len() - 1)
    }

    fn colors(&mut self, thing: &Thing, opacity: f32, has_reason: bool) -> Colors {
        let (look, line) = (&thing.look, thing.line);
        let fill = look.fill.as_ref();
        let fill = fill.and_then(|fill| self.color(fill, opacity, line));
        let stroke = look.stroke.as_ref();
        let stroke = stroke.and_then(|stroke| self.color(stroke, opacity, line));
        let thick = look.thick.as_ref();
        let thick = thick.and_then(|thick| self.number(thick, line));
        let thick = thick.unwrap_or(2.0).clamp(0.0, 1000.0) as f32;
        let is_plain = look.fill.is_none() && look.stroke.is_none() && !has_reason;
        let default = is_plain.then(|| match thing.shape {
            Shape::Line(_) => faded(TEXT, opacity),
            _ => faded(RAISED_MORE, opacity),
        });
        let shadow = look.shadow.as_ref();
        Colors {
            fill: fill.or(default),
            line: stroke.filter(|_| thick > 0.0).map(|color| (color, thick)),
            has_shadow: shadow.is_some() && self.is_true(shadow),
        }
    }

    fn color(&mut self, paint: &Paint, opacity: f32, line: u32) -> Option<u32> {
        let color = match paint {
            Paint::Color(color) => *color,
            Paint::Calc(calc) => {
                let value = self.calc(calc);
                match value.as_text().map(str::trim) {
                    Some("") => return None,
                    Some(name) => match evolos_view_parts::color(name) {
                        Some(color) => color,
                        None => {
                            let text = format!("`{name}` is no color. It is {}.", source(calc));
                            self.hint(line, text);
                            return None;
                        }
                    },
                    None => {
                        let is_nothing = value.is_nothing() || value.as_flag().is_some();
                        if !is_nothing && !self.is_over() {
                            self.hint(line, format!("This gives no color: {}.", source(calc)));
                        }
                        return None;
                    }
                }
            }
        };
        Some(faded(color, opacity))
    }

    fn place(&mut self, at: Option<&Numbers>, line: u32) -> Option<Point> {
        let Some(at) = at else {
            return Some((0.0, 0.0));
        };
        let [x, y] = self.numbers(at, line)?;
        Some((x, y))
    }

    fn numbers<const N: usize>(&mut self, numbers: &Numbers, line: u32) -> Option<[f32; N]> {
        let mut found = [0.0; N];
        match numbers {
            Numbers::Each(calcs) => {
                for (number, calc) in found.iter_mut().zip(calcs) {
                    *number = near(self.number(calc, line)?);
                }
            }
            Numbers::List(calc) => {
                let list = self.flat(calc);
                if list.len() < N || !list.iter().all(|number| number.is_finite()) {
                    let text = format!("This does not give {N} numbers: {}.", source(calc));
                    self.hint(line, text);
                    return None;
                }
                for (number, value) in found.iter_mut().zip(list) {
                    *number = near(value);
                }
            }
        }
        Some(found)
    }

    fn corners(&mut self, corners: &Numbers, line: u32) -> Option<Vec<Point>> {
        let numbers = match corners {
            Numbers::Each(calcs) => {
                let numbers = calcs.iter().map(|calc| self.number(calc, line));
                numbers.collect::<Option<Vec<f64>>>()?
            }
            Numbers::List(calc) => {
                let list = self.flat(calc);
                if !list.iter().all(|number| number.is_finite()) {
                    let text = format!("This gives no list of numbers: {}.", source(calc));
                    self.hint(line, text);
                    return None;
                }
                list
            }
        };
        if !self.take(line, numbers.len()) {
            return None;
        }
        let corners = numbers.as_chunks::<2>().0.iter();
        Some(corners.map(|&[x, y]| (near(x), near(y))).collect())
    }

    /// The numbers of a list, also of one with a list for each corner.
    fn flat(&mut self, calc: &description::Calc) -> Vec<f64> {
        let value = self.calc(calc);
        let Value::List(list) = &value else {
            return Vec::from([f64::NAN]);
        };
        let mut numbers = Vec::new();
        for item in list.items() {
            match &item {
                Value::List(list) => numbers.extend(list.items().iter().map(Value::number)),
                Value::Object(at) => {
                    let side = |name| at.get(name).map_or(f64::NAN, |side| side.number());
                    numbers.extend([side("x"), side("y")]);
                }
                item => numbers.push(item.number()),
            }
        }
        numbers
    }
}

fn near(number: f64) -> f32 {
    number.clamp(-FARTHEST, FARTHEST) as f32
}

fn point((x, y): Point) -> Bounds {
    Bounds {
        left: x,
        top: y,
        right: x,
        bottom: y,
    }
}

impl Canvas {
    fn placed(&self, (x, y): Point) -> Point {
        (x + self.by.0, y + self.by.1)
    }

    fn path(&mut self, outline: Outline, at: Point, colors: Colors, round: Option<f32>) {
        self.known_path(Rc::new(outline), at, colors, round);
    }

    fn known_path(&mut self, outline: Rc<Outline>, at: Point, colors: Colors, round: Option<f32>) {
        if let Some(bounds) = outline.bounds() {
            let form = Form::Path(outline, self.placed(at));
            self.shape(form, moved(bounds, at), colors, round);
        }
    }

    /// With a soft shadow for `round` shapes, and a dark copy for others.
    fn shape(&mut self, form: Form, bounds: Bounds, colors: Colors, round: Option<f32>) {
        if colors.has_shadow {
            match round {
                Some(radius) => {
                    self.piece(Form::Shadow { radius }, bounds, Some(SHADOW), None);
                }
                None => {
                    let place = |at: Point| (at.0 + BELOW.0, at.1 + BELOW.1);
                    let form = match form.clone() {
                        Form::Path(outline, at) => Form::Path(outline, place(at)),
                        Form::Line(from, to) => Form::Line(place(from), place(to)),
                        Form::Text(text) => Form::Text(Writing {
                            at: place(text.at),
                            ..text
                        }),
                        other => other,
                    };
                    let fill = colors.fill.map(|_| SHADOW);
                    let line = colors.line.map(|(_, width)| (SHADOW, width));
                    self.piece(form, moved(bounds, BELOW), fill, line);
                }
            }
        }
        self.piece(form, bounds, colors.fill, colors.line);
    }

    /// `form` already has its place, `bounds` have not.
    fn piece(&mut self, form: Form, bounds: Bounds, fill: Option<u32>, line: Option<(u32, f32)>) {
        self.pieces.push(Piece {
            form,
            fill,
            line,
            bounds: moved(bounds, self.by),
            thing: self.parent,
        });
    }

    /// Gives a shadow its size, now that everything above it is there.
    fn cast(&mut self, shadow: Option<usize>) {
        let Some(shadow) = shadow else {
            return;
        };
        let mut radius = None;
        let above = self.pieces[shadow + 1..].iter();
        let above = above.filter(|piece| piece.is_visible());
        let bounds = together(above.map(|piece| {
            if let Form::Rect { radius: own } = piece.form {
                radius = radius.or(Some(own));
            }
            piece.bounds
        }));
        if let Some(bounds) = bounds {
            let piece = &mut self.pieces[shadow];
            let radius = radius.unwrap_or(8.0);
            (piece.form, piece.bounds, piece.fill) =
                (Form::Shadow { radius }, bounds, Some(SHADOW));
        }
    }
}
