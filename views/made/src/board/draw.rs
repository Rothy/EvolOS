//! Draws a board at its place.

use alloc::{rc::Rc, vec, vec::Vec};
use core::ops::Range;
use evolos_elements::{
    flow::At,
    font::{Face, Style},
    outline::Outline,
    paint::{Rect, Shape, faded},
    scene::Scene,
    style::CARD_RADIUS,
};
use libm::{ceilf, floorf, roundf};

use super::{Board, Form, LINE, Piece, Point, Spot, Use, together};

/// The ground below something that throws a shadow.
const SHADOW: u32 = 0x9C00_0000;
/// How far a shadow reaches, and how far it lies below.
const LYING: (f32, f32) = (8.0, 3.0);
/// The same for something in the hand of the user.
const LIFTED: (f32, f32) = (24.0, 12.0);
/// An own element between others may throw its shadow around itself.
const AROUND: i32 = 12;
const LARGEST_LETTERS: f32 = 600.0;

/// Pieces that are not in their place right now.
#[derive(Clone, Debug, PartialEq)]
pub struct Moved {
    pub pieces: Range<usize>,
    pub by: Point,
    /// In the hand of the user, so it is above everything else.
    pub is_lifted: bool,
}

/// Nothing leaves the board. A piece belongs to the last `moved` that has it.
pub fn draw<A: Copy + PartialEq>(scene: &mut Scene<A>, board: &Board, spot: Spot, moved: &[Moved]) {
    let around = scene.clip;
    let ground = if board.is_element {
        spot.rect.grown(AROUND)
    } else {
        spot.rect
    };
    scene.clip = around.intersection(ground);
    if scene.clip.is_empty() {
        scene.clip = around;
        return;
    }
    if let Some(color) = board.background {
        let radius = CARD_RADIUS.min(spot.rect.width.min(spot.rect.height) / 8);
        scene.fill(spot.rect, radius, color);
    }
    let mut pen = Pen { scene, spot };
    let mut owners: Vec<Option<usize>> = vec![None; board.pieces.len()];
    for (index, moved) in moved.iter().enumerate() {
        owners[moved.pieces.clone()].fill(Some(index));
    }
    for (piece, owner) in board.pieces.iter().zip(&owners) {
        if owner.is_none() {
            pen.piece(piece, (0.0, 0.0));
        }
    }
    for is_lifted in [false, true] {
        for (index, one) in moved.iter().enumerate() {
            if one.is_lifted != is_lifted {
                continue;
            }
            let pieces = one.pieces.clone();
            let pieces = pieces.filter(|&piece| owners[piece] == Some(index));
            let pieces: Vec<&Piece> = pieces.map(|piece| &board.pieces[piece]).collect();
            if is_lifted {
                pen.lift(&pieces, one.by);
            }
            for piece in pieces {
                pen.piece(piece, one.by);
            }
        }
    }
    scene.clip = around;
}

/// Draws a single own element of a board, at most as large as it is. Returns
/// its height.
pub fn draw_use<A: Copy + PartialEq>(
    scene: &mut Scene<A>,
    board: &Board,
    one: &Use,
    at: At,
    most_height: i32,
) -> i32 {
    let area = one.area;
    let (width, height) = (area.right - area.left, area.bottom - area.top);
    let fits = (at.width.max(1) as f32 / width).min(most_height.max(1) as f32 / height);
    let scale = fits.min(1.0);
    let spot = Spot {
        rect: Rect::new(
            at.x - roundf(area.left * scale) as i32,
            at.y - roundf(area.top * scale) as i32,
            1,
            1,
        ),
        scale,
    };
    let around = scene.clip;
    let ground = spot.area(area, (0.0, 0.0));
    scene.clip = around.intersection(ground.grown(AROUND));
    if !scene.clip.is_empty() {
        let mut pen = Pen { scene, spot };
        for piece in &board.pieces[one.pieces.clone()] {
            pen.piece(piece, (0.0, 0.0));
        }
    }
    scene.clip = around;
    ground.height
}

struct Pen<'a, 'b, A> {
    scene: &'a mut Scene<'b, A>,
    spot: Spot,
}

impl<A: Copy + PartialEq> Pen<'_, '_, A> {
    fn pixels(&self, length: f32) -> i32 {
        roundf(length * self.spot.scale) as i32
    }

    /// A line of less than a pixel would only look dirty.
    fn thin(&self, width: f32) -> f32 {
        (width * self.spot.scale).max(1.0)
    }

    fn piece(&mut self, piece: &Piece, by: Point) {
        if !piece.is_visible() {
            return;
        }
        match &piece.form {
            Form::Rect { radius } => {
                let rect = self.spot.area(piece.bounds, by);
                self.rect(piece, rect, self.pixels(*radius));
            }
            Form::Shadow { radius } => {
                let rect = self.spot.area(piece.bounds, by);
                let color = piece.fill.unwrap_or(SHADOW);
                self.shadow(rect, self.pixels(*radius), LYING, color);
            }
            Form::Path(outline, at) => {
                let place = self.spot.to_screen(*at, by);
                let outline = (**outline).clone().scaled(self.spot.scale).moved(place);
                self.scene.draw(Shape::Path {
                    outline: Rc::new(outline),
                    fill: piece.fill,
                    line: piece.line.map(|(color, width)| (color, self.thin(width))),
                });
            }
            Form::Line(from, to) => {
                let (from, to) = (self.spot.to_screen(*from, by), self.spot.to_screen(*to, by));
                if let Some((color, width)) = piece.line {
                    self.line(from, to, self.thin(width), color);
                }
            }
            Form::Text(text) => {
                let Some(color) = piece.fill else {
                    return;
                };
                let face = if text.is_bold {
                    Face::Bold
                } else {
                    Face::Regular
                };
                let size = roundf(text.size * self.spot.scale).clamp(1.0, LARGEST_LETTERS);
                let style = Style {
                    face,
                    size: size as u16,
                };
                let at = self.spot.to_screen(text.at, by);
                let fonts = &mut *self.scene.fonts;
                let Some(limit) = text.limit else {
                    let shape = fonts.line(at, text.align, style, color, &text.text);
                    self.scene.draw(shape);
                    return;
                };
                let width = limit.width * self.spot.scale;
                let lines = fonts.lines(style, &text.text, width, limit.lines);
                for (row, line) in lines.iter().enumerate() {
                    let at = (at.0, at.1 + row as f32 * LINE * size);
                    let fonts = &mut *self.scene.fonts;
                    let shape = fonts.line(at, text.align, style, color, line.trim_end());
                    self.scene.draw(shape);
                }
            }
        }
    }

    fn rect(&mut self, piece: &Piece, rect: Rect, radius: i32) {
        if let Some(color) = piece.fill {
            self.scene.fill(rect, radius, color);
        }
        if let Some((color, width)) = piece.line {
            let width = roundf(self.thin(width)) as i32;
            // Half of the line lies outside, as for all other shapes.
            let outside = width / 2;
            let radius = if radius > 0 { radius + outside } else { 0 };
            let rect = rect.grown(outside);
            self.scene.outline(rect, radius, color, width);
        }
    }

    /// Straight lines are as sharp as the edges of a box.
    fn line(&mut self, from: Point, to: Point, width: f32, color: u32) {
        let thick = roundf(width).max(1.0);
        let start = |middle: f32| roundf(middle - thick / 2.0) as i32;
        let along = |a: f32, b: f32| {
            let (a, b) = (floorf(a.min(b)) as i32, ceilf(a.max(b)) as i32);
            (a, b.saturating_sub(a))
        };
        if from.0 == to.0 {
            let (y, height) = along(from.1, to.1);
            let rect = Rect::new(start(from.0), y, thick as i32, height);
            self.scene.fill(rect, 0, color);
        } else if from.1 == to.1 {
            let (x, width) = along(from.0, to.0);
            let rect = Rect::new(x, start(from.1), width, thick as i32);
            self.scene.fill(rect, 0, color);
        } else {
            self.scene.draw(Shape::Path {
                outline: Rc::new(Outline::line(from, to)),
                fill: None,
                line: Some((color, width)),
            });
        }
    }

    fn shadow(&mut self, rect: Rect, radius: i32, (blur, depth): (f32, f32), color: u32) {
        let least = rect.width.min(rect.height).max(4);
        let blur = self.pixels(blur).clamp(3, 40).min(least);
        let depth = self.pixels(depth).clamp(1, 20).min(least);
        self.scene.draw(Shape::Shadow {
            rect: Rect::new(
                rect.x,
                rect.y.saturating_add(depth),
                rect.width,
                rect.height,
            ),
            radius,
            blur,
            color,
        });
    }

    /// What the user holds seems to be nearer.
    fn lift(&mut self, pieces: &[&Piece], by: Point) {
        let solid = pieces.iter().filter(|piece| {
            let is_shadow = matches!(piece.form, Form::Shadow { .. });
            piece.is_visible() && !is_shadow
        });
        let mut radius = None;
        let bounds = solid.map(|piece| {
            if let Form::Rect { radius: own } = piece.form {
                radius = radius.or(Some(own));
            }
            piece.bounds
        });
        if let Some(bounds) = together(bounds) {
            let rect = self.spot.area(bounds, by);
            let radius = self.pixels(radius.unwrap_or(LYING.0));
            self.shadow(rect, radius, LIFTED, faded(SHADOW, 0.9));
        }
    }
}
