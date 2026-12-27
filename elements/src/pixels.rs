//! A picture that another cell draws into shared memory.

use core::{
    fmt,
    ops::DerefMut,
    sync::atomic::{AtomicU32, Ordering::Relaxed},
};

use crate::paint::{Picture, Rect};

/// The other cell can write at any time, so nothing here trusts what it reads.
#[derive(Clone, Copy)]
pub struct Pixels {
    points: &'static [AtomicU32],
    width: i32,
    height: i32,
    /// Another number means that something in it is new.
    pub change: u32,
}

impl Pixels {
    /// Nothing if the memory is too small for this size.
    pub fn new(points: &'static [AtomicU32], width: i32, height: i32) -> Option<Pixels> {
        let (columns, rows) = (usize::try_from(width).ok()?, usize::try_from(height).ok()?);
        (columns.checked_mul(rows)? <= points.len()).then_some(Pixels {
            points,
            width,
            height,
            change: 0,
        })
    }

    pub fn size(&self) -> (i32, i32) {
        (self.width, self.height)
    }
}

impl PartialEq for Pixels {
    fn eq(&self, other: &Self) -> bool {
        core::ptr::eq(self.points, other.points)
            && self.size() == other.size()
            && self.change == other.change
    }
}

impl fmt::Debug for Pixels {
    fn fmt(&self, form: &mut fmt::Formatter) -> fmt::Result {
        let Pixels {
            width,
            height,
            change,
            ..
        } = self;
        write!(form, "{width} x {height}, change {change}")
    }
}

impl<P: DerefMut<Target = [u32]>> Picture<P> {
    pub(crate) fn draw_pixels(&mut self, clip: Rect, place: (i32, i32), pixels: &Pixels) {
        let clip = clip.intersection(Rect::new(place.0, place.1, pixels.width, pixels.height));
        for y in clip.y..clip.bottom() {
            let start = ((y - place.1) * pixels.width + clip.x - place.0) as usize;
            let points = &pixels.points[start..];
            let row = self.row(y, clip.x, clip.right());
            for (below, point) in row.iter_mut().zip(points) {
                *below = point.load(Relaxed) & 0xFF_FFFF;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        font::Fonts,
        paint::{Item, Shape, damage},
    };

    #[test]
    fn a_picture_of_another_cell_stays_in_its_place() {
        let points: Vec<AtomicU32> = (0..12).map(|point| (0xFF00_0100 + point).into()).collect();
        let points = points.leak();
        assert_eq!(Pixels::new(points, 4, 4), None, "too little memory");
        assert_eq!(Pixels::new(points, -4, -1), None);
        let pixels = Pixels::new(points, 4, 3).unwrap();
        let shape = Shape::Picture {
            place: (2, -1),
            pixels,
        };
        assert_eq!(shape.area(&mut Fonts::new()), Rect::new(2, -1, 4, 3));
        let mut picture = Picture::new(5, 3);
        let whole = picture.whole();
        let base = Item {
            shape,
            visible: Rect::new(3, 0, 9, 9),
        };
        picture.paint(core::slice::from_ref(&base), whole, &mut Fonts::new());
        let expected = [
            [0, 0, 0, 0x105, 0x106],
            [0, 0, 0, 0x109, 0x10A],
            [0, 0, 0, 0, 0],
        ];
        assert_eq!(picture.pixels, expected.concat());

        let news = |change, visible| Item {
            shape: Shape::Picture {
                place: (2, -1),
                pixels: Pixels { change, ..pixels },
            },
            visible,
        };
        let (first, second) = (Rect::new(2, 0, 1, 1), Rect::new(3, 1, 1, 1));
        let old = [base.clone(), news(1, first)];
        assert_eq!(damage(&old, &old), Rect::default());
        let new = [base, news(2, second)];
        assert_eq!(damage(&old, &new), Rect::new(2, 0, 2, 2));
    }
}
