//! Brings a picture to the size of the window, without changing its shape.

use alloc::vec::Vec;

use crate::picture::Picture;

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

/// Fills the window, with this color around the picture.
pub fn draw(picture: &Picture, window: &mut [u32], width: usize, ground: u32) {
    let height = window.len() / width;
    let (left, top, wide, high) = place((picture.width, picture.height), (width, height));
    let columns = places(picture.width, wide);
    let rows = places(picture.height, high);
    window[..top * width].fill(ground);
    window[(top + high) * width..].fill(ground);
    let lines = window[top * width..].chunks_exact_mut(width);
    for (row, line) in rows.iter().zip(lines) {
        line[..left].fill(ground);
        line[left + wide..].fill(ground);
        let (upper, lower) = (picture.line(row.first), picture.line(row.second));
        for (column, point) in columns.iter().zip(&mut line[left..]) {
            let along = |line: &[[u8; 4]]| {
                let color = |index: usize| u32::from_le_bytes(line[index]);
                between(color(column.first), color(column.second), column.part)
            };
            *point = between(along(upper), along(lower), row.part);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const GROUND: u32 = 0x12_3456;
    const WHITE: u32 = 0xFF_FFFF;

    fn drawn(size: (usize, usize), colors: &[u32], window: (usize, usize)) -> Vec<u32> {
        let picture = Picture {
            width: size.0,
            height: size.1,
            points: colors.iter().map(|color| color.to_le_bytes()).collect(),
        };
        let mut all = vec![0xBAD; window.0 * window.1];
        draw(&picture, &mut all, window.0, GROUND);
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
}
