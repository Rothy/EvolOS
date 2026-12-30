//! Which part of the other screen is in the window, and how large: all of it, or in real
//! size the part around the pointer. It never becomes larger than it is.

use evolos_elements::fit::{Fit, place};
use evolos_protocol::Area;
use evolos_remote_sdk::{Point, Screen};

/// Between the pointer of the other computer and the edge of the part, if possible.
const AROUND: usize = 48;

/// What is shown in this window.
pub enum Part {
    /// All of it, made smaller.
    Whole(Fit),
    /// Each point is one point here.
    Real {
        /// The first point of the other screen that is in the window.
        corner: (usize, usize),
        area: Area,
    },
}

/// Whether the person can choose between both.
pub fn is_too_large(screen: (usize, usize), window: (usize, usize)) -> bool {
    screen.0 > window.0 || screen.1 > window.1
}

/// Real size comes first if less than a tenth is missing.
pub fn is_nearly_whole(screen: (usize, usize), window: (usize, usize)) -> bool {
    let is_near = |size: usize, room: usize| size.saturating_sub(room) * 10 < size;
    is_near(screen.0, window.0) && is_near(screen.1, window.1)
}

/// The part that belongs to this place of the pointer in the window. At one edge of the
/// window it shows that edge of the screen, so every point can be reached.
pub fn corner_at(
    pointer: (usize, usize),
    screen: (usize, usize),
    window: (usize, usize),
) -> (usize, usize) {
    let along = |place: usize, size: usize, room: usize| {
        let last = room.saturating_sub(1).max(1);
        size.saturating_sub(room) * place.min(last) / last
    };
    (
        along(pointer.0, screen.0, window.0),
        along(pointer.1, screen.1, window.1),
    )
}

/// Moves the part just as far that this point of the other screen is in it.
pub fn corner_around(
    corner: (usize, usize),
    point: (usize, usize),
    screen: (usize, usize),
    window: (usize, usize),
) -> (usize, usize) {
    let along = |corner: usize, point: usize, size: usize, room: usize| {
        let around = AROUND.min(room.saturating_sub(1) / 2);
        let least = (point + around + 1).saturating_sub(room);
        let most = point.saturating_sub(around);
        corner
            .max(least)
            .min(most.max(least))
            .min(size.saturating_sub(room))
    };
    (
        along(corner.0, point.0, screen.0, window.0),
        along(corner.1, point.1, screen.1, window.1),
    )
}

impl Part {
    pub fn whole(screen: (usize, usize), window: (usize, usize)) -> Part {
        Part::Whole(Fit::new(screen, place(screen, window)))
    }

    pub fn real(screen: (usize, usize), window: (usize, usize), corner: (usize, usize)) -> Part {
        let (width, height) = (screen.0.min(window.0), screen.1.min(window.1));
        let (left, top) = ((window.0 - width) / 2, (window.1 - height) / 2);
        Part::Real {
            corner,
            area: area(left, top, width, height),
        }
    }

    /// Where it is in the window. Around it is nothing.
    pub fn area(&self) -> Area {
        match self {
            Part::Whole(fit) => fit.area(),
            Part::Real { area, .. } => *area,
        }
    }

    /// Where a change in this part of the other screen shows up in the window.
    pub fn reached(&self, change: Area) -> Area {
        match self {
            Part::Whole(fit) => fit.reached(change),
            Part::Real { corner, area } => {
                let along = |start: u32, end: u32, corner: usize, first: u32, count: u32| {
                    let at = |place: u32| place.saturating_sub(corner as u32).min(count);
                    (first + at(start), at(end) - at(start))
                };
                let (x, width) = along(change.x, change.right(), corner.0, area.x, area.width);
                let (y, height) = along(change.y, change.bottom(), corner.1, area.y, area.height);
                Area {
                    x,
                    y,
                    width,
                    height,
                }
            }
        }
    }

    /// Where a point of the other screen is in the window, if it is there.
    pub fn place(&self, (x, y): (u16, u16), screen: (usize, usize)) -> Option<(u32, u32)> {
        let (x, y) = (usize::from(x), usize::from(y));
        match self {
            Part::Whole(fit) => {
                let area = fit.area();
                let along =
                    |place: usize, size: usize, room: u32| (place * room as usize / size) as u32;
                let x = area.x + along(x, screen.0, area.width);
                Some((x, area.y + along(y, screen.1, area.height)))
            }
            Part::Real { corner, area } => {
                let x = x.checked_sub(corner.0)? as u32;
                let y = y.checked_sub(corner.1)? as u32;
                (x < area.width && y < area.height).then_some((area.x + x, area.y + y))
            }
        }
    }

    /// The point of the other screen that the person sees at this place of the window. If
    /// there is none, it is the nearest one, and the second value is `false`.
    pub fn there(&self, (x, y): (i32, i32), screen: (usize, usize)) -> ((u32, u32), bool) {
        let along = |place: i32, first: u32, count: u32| {
            let last = i64::from(count) - 1;
            let place = i64::from(place) - i64::from(first);
            let is_inside = (0..=last).contains(&place);
            (place.clamp(0, last.max(0)) as usize, is_inside)
        };
        let area = self.area();
        let (column, is_in_width) = along(x, area.x, area.width);
        let (row, is_in_height) = along(y, area.y, area.height);
        let (x, y) = match self {
            // The middle of the point, because it stands for several.
            Part::Whole(_) => (
                (2 * column + 1) * screen.0 / (2 * area.width.max(1) as usize),
                (2 * row + 1) * screen.1 / (2 * area.height.max(1) as usize),
            ),
            Part::Real { corner, .. } => (corner.0 + column, corner.1 + row),
        };
        let place = (x.min(screen.0 - 1) as u32, y.min(screen.1 - 1) as u32);
        (place, is_in_width && is_in_height)
    }

    /// Draws what is in this part of the window.
    pub fn draw(&self, screen: &Screen, window: &mut [u32], width: usize, clip: Area) {
        match self {
            Part::Whole(fit) => {
                fit.draw(|y| screen.line(y), color, window, width, clip);
            }
            Part::Real { corner, area } => {
                let (left, right) = (clip.x.max(area.x), clip.right().min(area.right()));
                if left >= right {
                    return;
                }
                let first = corner.0 + (left - area.x) as usize;
                for y in clip.y.max(area.y)..clip.bottom().min(area.bottom()) {
                    let line = &screen.line(corner.1 + (y - area.y) as usize)[first..];
                    let start = y as usize * width;
                    let target = &mut window[start + left as usize..start + right as usize];
                    for (point, there) in target.iter_mut().zip(line) {
                        *point = color(there);
                    }
                }
            }
        }
    }
}

fn color([red, green, blue]: &Point) -> u32 {
    u32::from_be_bytes([0, *red, *green, *blue])
}

fn area(x: usize, y: usize, width: usize, height: usize) -> Area {
    Area {
        x: x as u32,
        y: y as u32,
        width: width as u32,
        height: height as u32,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const SCREEN: (usize, usize) = (1920, 1080);

    #[test]
    fn real_size_comes_first_if_little_is_missing() {
        assert!(!is_too_large(SCREEN, SCREEN) && is_too_large(SCREEN, (1920, 1079)));
        assert!(is_too_large(SCREEN, (1919, 5000)));
        assert!(is_nearly_whole(SCREEN, (1920, 1000)));
        assert!(is_nearly_whole(SCREEN, (1729, 973)));
        assert!(!is_nearly_whole(SCREEN, (1728, 1080)));
        assert!(!is_nearly_whole(SCREEN, (1920, 972)));
    }

    #[test]
    fn the_pointer_in_the_window_reaches_each_part() {
        let window = (800, 600);
        let at = |pointer| corner_at(pointer, SCREEN, window);
        assert_eq!(at((0, 0)), (0, 0));
        assert_eq!(at((799, 599)), (1120, 480));
        assert_eq!(at((9999, 0)), (1120, 0));
        // Where it fits, nothing moves.
        assert_eq!(corner_at((500, 1), (300, 10), window), (0, 0));
        assert_eq!(corner_at((0, 0), SCREEN, (1, 1)), (0, 0));
        assert_eq!(corner_at((1, 1), SCREEN, (1, 1)), (1919, 1079));
    }

    #[test]
    fn the_pointer_there_stays_in_the_part() {
        let window = (800, 600);
        let around = |corner, point| corner_around(corner, point, SCREEN, window);
        assert_eq!(around((100, 100), (400, 400)), (100, 100));
        assert_eq!(around((100, 100), (0, 0)), (0, 0));
        assert_eq!(around((0, 0), (1919, 1079)), (1120, 480));
        assert_eq!(around((0, 0), (900, 100)), (149, 0));
        for room in [(1, 1), (2, 3), (50, 97), (800, 600), (5000, 5000)] {
            for point in [(0, 0), (960, 540), (1919, 1079), (47, 1000)] {
                for corner in [(0, 0), (5000, 5000), (300, 200)] {
                    let (x, y) = corner_around(corner, point, SCREEN, room);
                    assert!((x..x + room.0).contains(&point.0), "{room:?} {point:?}");
                    assert!((y..y + room.1).contains(&point.1), "{room:?} {point:?}");
                    assert!(x + room.0.min(1920) <= 1920 && y + room.1.min(1080) <= 1080);
                }
            }
        }
    }

    #[test]
    fn each_place_of_the_window_is_one_of_the_other_screen() {
        // In real size, it is exactly this one.
        let part = Part::real(SCREEN, (800, 600), (300, 200));
        assert_eq!(part.there((5, 7), SCREEN), ((305, 207), true));
        assert_eq!(part.there((-1, 600), SCREEN), ((300, 799), false));
        // Made smaller, a point stands for several, and the pointer there is at most one
        // point away from here.
        for window in [(960, 1000), (1913, 1080), (77, 50)] {
            let part = Part::whole(SCREEN, window);
            let area = part.area();
            for x in (area.x..area.right()).step_by(7) {
                let y = area.y + x % area.height;
                let (there, is_inside) = part.there((x as i32, y as i32), SCREEN);
                assert!(is_inside);
                let there = (there.0 as u16, there.1 as u16);
                let back = part.place(there, SCREEN).unwrap();
                let is_near = back.0.abs_diff(x) <= 1 && back.1.abs_diff(y) <= 1;
                assert!(is_near, "{window:?} {x} {y} {back:?}");
            }
        }
        // Around it is nothing.
        let part = Part::whole((300, 200), (960, 1000));
        let beside = [(0, 0), (i32::MAX, i32::MAX), (i32::MIN, 500)];
        for (at, there) in beside.into_iter().zip([(0, 0), (299, 199), (0, 100)]) {
            assert_eq!(part.there(at, (300, 200)), (there, false));
        }
    }

    #[test]
    fn it_is_never_larger_than_it_is() {
        let part = Part::real((300, 200), (800, 600), (0, 0));
        assert_eq!(part.area(), area(250, 200, 300, 200));
        let part = Part::real(SCREEN, (800, 2000), (7, 0));
        assert_eq!(part.area(), area(0, 460, 800, 1080));
        assert_eq!(part.place((7, 0), SCREEN), Some((0, 460)));
        assert_eq!(part.place((6, 0), SCREEN), None);
        assert_eq!(part.place((807, 0), SCREEN), None);
        assert_eq!(part.reached(area(0, 0, 64, 64)), area(0, 460, 57, 64));
        assert!(part.reached(area(1000, 0, 64, 64)).is_empty());
        let part = Part::whole(SCREEN, (960, 1000));
        assert_eq!(part.area(), area(0, 230, 960, 540));
        assert_eq!(part.place((1919, 1079), SCREEN), Some((959, 769)));
    }
}
