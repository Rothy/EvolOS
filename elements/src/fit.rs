//! Brings a picture such as that of a camera to the size of a window, without changing
//! its shape.

use alloc::vec::Vec;
use evolos_protocol::Area;

const ONE: usize = 1 << 16;

/// Where a point comes from: this one, the next one and how much of it, of 256.
struct Place {
    first: usize,
    second: usize,
    part: u32,
}

/// The largest area with this shape in the middle: left, top, width and height.
pub fn place(picture: (usize, usize), window: (usize, usize)) -> (usize, usize, usize, usize) {
    let is_wide = picture.0 * window.1 > window.0 * picture.1;
    let (width, height) = if is_wide {
        (window.0, (window.0 * picture.1 / picture.0).max(1))
    } else {
        ((window.1 * picture.0 / picture.1).max(1), window.1)
    };
    let (left, top) = ((window.0 - width) / 2, (window.1 - height) / 2);
    (left, top, width, height)
}

/// Fills the window around this area with this color.
pub fn surround(area: Area, window: &mut [u32], width: usize, ground: u32) {
    for (y, line) in (0..).zip(window.chunks_exact_mut(width)) {
        if (area.y..area.bottom()).contains(&y) {
            line[..area.x as usize].fill(ground);
            line[area.right() as usize..].fill(ground);
        } else {
            line.fill(ground);
        }
    }
}

/// The middle of each new point lies between two old ones.
fn places(from: usize, to: usize) -> Vec<Place> {
    let step = from * ONE / to;
    let place = |index: usize| {
        let at = (index * step + step / 2).saturating_sub(ONE / 2);
        let first = (at / ONE).min(from - 1);
        Place {
            first,
            second: (first + 1).min(from - 1),
            part: ((at % ONE) >> 8) as u32,
        }
    };
    (0..to).map(place).collect()
}

/// Red and blue at once, because there is room for a byte between them.
fn between(one: u32, other: u32, part: u32) -> u32 {
    const OUTER: u32 = 0xFF_00FF;
    const INNER: u32 = 0x00_FF00;
    let mix = |mask: u32| ((one & mask) * (256 - part) + (other & mask) * part) >> 8 & mask;
    mix(OUTER) | mix(INNER)
}

/// A picture in a window: where it is, and which of its points belong to each of there.
pub struct Fit {
    left: usize,
    top: usize,
    columns: Vec<Place>,
    rows: Vec<Place>,
}

impl Fit {
    /// The picture fills this area of the window, as from [`place`].
    pub fn new(picture: (usize, usize), area: (usize, usize, usize, usize)) -> Fit {
        let (left, top, width, height) = area;
        Fit {
            left,
            top,
            columns: places(picture.0, width),
            rows: places(picture.1, height),
        }
    }

    /// Where the picture is in the window.
    pub fn area(&self) -> Area {
        Area {
            x: self.left as u32,
            y: self.top as u32,
            width: self.columns.len() as u32,
            height: self.rows.len() as u32,
        }
    }

    /// Where a change in this part of the picture shows up in the window.
    pub fn reached(&self, part: Area) -> Area {
        let span = |places: &[Place], start: u32, end: u32| {
            let from = places.partition_point(|place| place.second < start as usize);
            let to = places.partition_point(|place| place.first < end as usize);
            (from as u32, to.saturating_sub(from) as u32)
        };
        let (x, width) = span(&self.columns, part.x, part.right());
        let (y, height) = span(&self.rows, part.y, part.bottom());
        Area {
            x: self.left as u32 + x,
            y: self.top as u32 + y,
            width,
            height,
        }
    }

    /// Draws what is in this part of the window. `line` gives a line of the picture, and
    /// `color` turns one of its points into 0x00RRGGBB.
    pub fn draw<'a, P: 'a>(
        &self,
        line: impl Fn(usize) -> &'a [P],
        color: impl Fn(&P) -> u32,
        window: &mut [u32],
        width: usize,
        part: Area,
    ) {
        let inside = |start: u32, end: u32, first: usize, count: usize| {
            let at = |place: u32| (place as usize).saturating_sub(first).min(count);
            at(start)..at(end)
        };
        let columns = inside(part.x, part.right(), self.left, self.columns.len());
        let rows = inside(part.y, part.bottom(), self.top, self.rows.len());
        let (left, top) = (self.left + columns.start, self.top + rows.start);
        let columns = &self.columns[columns];
        let targets = window.chunks_exact_mut(width).skip(top);
        for (row, target) in self.rows[rows].iter().zip(targets) {
            let (upper, lower) = (line(row.first), line(row.second));
            for (column, point) in columns.iter().zip(&mut target[left..]) {
                let along = |line: &[P]| {
                    let color = |index: usize| color(&line[index]);
                    between(color(column.first), color(column.second), column.part)
                };
                *point = between(along(upper), along(lower), row.part);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const GROUND: u32 = 0x12_3456;
    const WHITE: u32 = 0xFF_FFFF;

    fn whole(size: (usize, usize)) -> Area {
        Area {
            x: 0,
            y: 0,
            width: size.0 as u32,
            height: size.1 as u32,
        }
    }

    fn drawn(size: (usize, usize), colors: &[u32], window: (usize, usize)) -> Vec<u32> {
        let mut all = vec![0xBAD; window.0 * window.1];
        let fit = Fit::new(size, place(size, window));
        surround(fit.area(), &mut all, window.0, GROUND);
        let line = |y: usize| &colors[y * size.0..][..size.0];
        fit.draw(line, |color| *color, &mut all, window.0, whole(window));
        all
    }

    #[test]
    fn the_picture_keeps_its_shape() {
        assert_eq!(place((640, 480), (1280, 800)), (107, 0, 1066, 800));
        assert_eq!(place((1280, 720), (800, 600)), (0, 75, 800, 450));
        assert_eq!(place((1920, 2), (100, 100)), (0, 49, 100, 1));
        assert_eq!(place((2, 1920), (100, 100)), (49, 0, 1, 100));
    }

    #[test]
    fn the_same_size_changes_nothing() {
        let colors = [0xFF_0000, 0x00_FF00, 0x00_00FF, WHITE, 0, 0x80_4020];
        assert_eq!(drawn((3, 2), &colors, (3, 2)), colors);
        let around = drawn((1, 1), &[WHITE], (3, 1));
        assert_eq!(around, [GROUND, WHITE, GROUND]);
        let around = drawn((1, 1), &[WHITE], (1, 3));
        assert_eq!(around, [GROUND, WHITE, GROUND]);
    }

    #[test]
    fn colors_go_over_into_each_other() {
        let wider = drawn((2, 1), &[0, 0xFF_8040], (4, 2));
        assert_eq!(wider[..4], [0, 0x3F_2010, 0xBF_6030, 0xFF_8040]);
        assert_eq!(wider[..4], wider[4..]);
        let lines = [0, WHITE, 0, WHITE].repeat(2);
        assert_eq!(drawn((4, 2), &lines, (2, 1)), [0x7F_7F7F; 2]);
    }

    #[test]
    fn every_size_can_be_drawn() {
        for size in [(1, 1), (7, 3), (3, 7)] {
            for window in [(1, 1), (1, 9), (9, 1), (5, 5), (20, 13)] {
                let all = drawn(size, &vec![WHITE; size.0 * size.1], window);
                let is_right = |color: &u32| [GROUND, WHITE].contains(color);
                assert!(all.iter().all(is_right), "{size:?} {window:?}");
            }
        }
    }

    /// Drawing only what a change reaches gives the same as drawing everything.
    #[test]
    fn a_small_change_needs_only_a_part_of_the_window() {
        let size = (13, 9);
        for window in [(13, 9), (30, 11), (7, 20), (5, 3), (90, 70)] {
            for index in 0..size.0 * size.1 {
                let mut colors = vec![0x40_8020; size.0 * size.1];
                let mut window_now = drawn(size, &colors, window);
                colors[index] = WHITE;
                let part = Area {
                    x: (index % size.0) as u32,
                    y: (index / size.0) as u32,
                    width: 1,
                    height: 1,
                };
                let fit = Fit::new(size, place(size, window));
                let line = |y: usize| &colors[y * size.0..][..size.0];
                let reached = fit.reached(part);
                assert!(reached.right() <= window.0 as u32 && reached.bottom() <= window.1 as u32);
                fit.draw(line, |color| *color, &mut window_now, window.0, reached);
                assert!(
                    window_now == drawn(size, &colors, window),
                    "{window:?} {index}"
                );
            }
        }
    }
}
