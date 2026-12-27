//! Where a board stands on the screen.

use evolos_elements::{flow::At, outline::Bounds, paint::Rect};
use libm::roundf;

use super::{Board, Point};

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Spot {
    pub rect: Rect,
    /// Pixels for one step on the board.
    pub scale: f32,
}

/// A board takes all the space that its shape allows. An own element only
/// becomes smaller.
pub fn spot(board: &Board, at: At, most_height: i32) -> Spot {
    let (width, height) = board.size;
    let fits = at.width.max(1) as f32 / width;
    let scale = if board.is_element {
        fits.min(1.0)
    } else {
        fits.min(most_height.max(1) as f32 / height)
    };
    let pixels = |length: f32| roundf(length * scale).max(1.0) as i32;
    let (width, height) = (pixels(width), pixels(height));
    let x = if board.is_element {
        at.x
    } else {
        at.x + (at.width - width) / 2
    };
    Spot {
        rect: Rect::new(x, at.y, width, height),
        scale,
    }
}

impl Spot {
    pub fn to_board(self, (x, y): (i32, i32)) -> Point {
        (
            (x.saturating_sub(self.rect.x)) as f32 / self.scale,
            (y.saturating_sub(self.rect.y)) as f32 / self.scale,
        )
    }

    pub fn to_screen(self, (x, y): Point, by: Point) -> Point {
        (
            (x + by.0) * self.scale + self.rect.x as f32,
            (y + by.1) * self.scale + self.rect.y as f32,
        )
    }

    /// Edges on whole pixels are sharp.
    pub fn area(self, bounds: Bounds, by: Point) -> Rect {
        let (left, top) = self.to_screen((bounds.left, bounds.top), by);
        let (right, bottom) = self.to_screen((bounds.right, bounds.bottom), by);
        let (x, y) = (roundf(left) as i32, roundf(top) as i32);
        let width = (roundf(right) as i32).saturating_sub(x);
        let height = (roundf(bottom) as i32).saturating_sub(y);
        Rect::new(x, y, width.max(1), height.max(1))
    }
}
