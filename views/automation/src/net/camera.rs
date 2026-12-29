//! Which part of the whole net is on the screen, and how large.

use evolos_elements::{paint::Rect, style::MARGIN};

/// Zoom in thousandths. Here, one unit of the net is one pixel.
pub(super) const NATURAL: i32 = 1000;
const CLOSEST: i32 = 2000;
/// What a person sees next to the one that the picture goes to.
const AROUND: i32 = 60;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(super) struct Camera {
    pub zoom: i32,
    /// Where the net begins on the screen.
    x: i32,
    y: i32,
    /// The person has moved it, so it does not follow the size of the window.
    is_moved: bool,
    world: (i32, i32),
    area: Rect,
}

impl Camera {
    /// Has to come before each picture. Until a person moves it, all is shown.
    pub fn settle(&mut self, world: (i32, i32), area: Rect) {
        (self.world, self.area) = (world, area);
        if self.is_moved {
            self.zoom = self.zoom.clamp(self.farthest(), CLOSEST);
            self.keep_inside();
        } else {
            self.show_all();
        }
    }

    pub fn show_all(&mut self) {
        self.is_moved = false;
        self.zoom = self.farthest();
        self.keep_inside();
    }

    pub fn is_moved(&self) -> bool {
        self.is_moved
    }

    pub fn can_come_closer(&self) -> bool {
        self.zoom < CLOSEST
    }

    pub fn can_go_farther(&self) -> bool {
        self.zoom > self.farthest()
    }

    /// Where a part of the net is on the screen.
    pub fn place(&self, part: Rect) -> Rect {
        let (left, top) = self.point((part.x, part.y));
        let (right, bottom) = self.point((part.right(), part.bottom()));
        Rect::new(left, top, right - left, bottom - top)
    }

    pub fn point(&self, (x, y): (i32, i32)) -> (i32, i32) {
        (self.x + self.scaled(x), self.y + self.scaled(y))
    }

    pub fn scaled(&self, length: i32) -> i32 {
        scale(length, self.zoom, NATURAL)
    }

    /// Comes closer in steps, or goes away if they are negative. What is at this
    /// place on the screen stays there.
    pub fn closer(&mut self, steps: i32, (x, y): (i32, i32)) {
        let old = self.zoom.max(1);
        for _ in 0..steps.unsigned_abs().min(20) {
            let next = if steps > 0 {
                self.zoom * 5 / 4
            } else {
                self.zoom * 4 / 5
            };
            self.zoom = next.clamp(self.farthest(), CLOSEST);
        }
        self.x = x - scale(x - self.x, self.zoom, old);
        self.y = y - scale(y - self.y, self.zoom, old);
        self.is_moved = self.zoom != self.farthest();
        self.keep_inside();
    }

    pub fn drag(&mut self, right: i32, down: i32) {
        self.x += right;
        self.y += down;
        self.is_moved = true;
        self.keep_inside();
    }

    /// Goes to a part of the net, at least so close.
    pub fn go_to(&mut self, part: Rect, least: i32) {
        self.zoom = self.fitting(part).max(least).max(self.farthest());
        self.is_moved = true;
        let place = self.place(part);
        let room = self.area.grown(-MARGIN);
        // What is larger than the screen begins at its start.
        let shift =
            |place: i32, size: i32, from: i32, room: i32| from + ((room - size) / 2).max(0) - place;
        self.x += shift(place.x, place.width, room.x, room.width);
        self.y += shift(place.y, place.height, room.y, room.height);
        self.keep_inside();
    }

    /// Moves only as far as needed to see this part of the screen.
    pub fn show(&mut self, place: Rect) {
        let area = self.area;
        let missing = |from: i32, to: i32, start: i32, end: i32| {
            if from - AROUND < start {
                start - (from - AROUND)
            } else {
                (end - (to + AROUND)).min(0)
            }
        };
        let right = missing(place.x, place.right(), area.x, area.right());
        let down = missing(place.y, place.bottom(), area.y, area.bottom());
        if (right, down) != (0, 0) {
            self.drag(right, down);
        }
    }

    /// All of the net fits, but it is never larger than natural.
    fn farthest(&self) -> i32 {
        self.fitting(Rect::new(0, 0, self.world.0, self.world.1))
    }

    fn fitting(&self, part: Rect) -> i32 {
        let zoom = |room: i32, size: i32| scale(NATURAL, (room - 2 * MARGIN).max(1), size.max(1));
        let across = zoom(self.area.width, part.width);
        across
            .min(zoom(self.area.height, part.height))
            .clamp(1, NATURAL)
    }

    /// Nobody can lose the net: it stays in the middle, or at the edges if it is
    /// larger than the screen.
    fn keep_inside(&mut self) {
        let keep = |at: i32, size: i32, start: i32, room: i32| {
            let spare = room - size;
            if spare >= 2 * MARGIN {
                start + spare / 2
            } else {
                at.clamp(start + spare - MARGIN, start + MARGIN)
            }
        };
        let (width, height) = (self.scaled(self.world.0), self.scaled(self.world.1));
        self.x = keep(self.x, width, self.area.x, self.area.width);
        self.y = keep(self.y, height, self.area.y, self.area.height);
    }
}

fn scale(length: i32, by: i32, of: i32) -> i32 {
    let scaled = i64::from(length) * i64::from(by) / i64::from(of.max(1));
    scaled.clamp(i32::MIN.into(), i32::MAX.into()) as i32
}
