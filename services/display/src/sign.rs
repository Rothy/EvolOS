//! The frame and the tab that everybody sees here while somebody sees this screen from
//! another computer. They are on top of everything but the pointer.

use evolos_protocol::{Area, SIGN_SIZE as TAB};

use crate::compose::draw_shape;

/// Points at each edge of the screen.
const FRAME: u32 = 4;
const COLOR: u32 = 0xF2_C14E;
const INK: u32 = 0x2A_1016;

const EYE: [&[u8; 22]; 12] = [
    b"        XXXXXX        ",
    b"     XXXX    XXXX     ",
    b"   XXX   XXXX   XXX   ",
    b"  XX    XXXXXX    XX  ",
    b" XX    XXX  XXX    XX ",
    b"XX     XX    XX     XX",
    b"XX     XX    XX     XX",
    b" XX    XXX  XXX    XX ",
    b"  XX    XXXXXX    XX  ",
    b"   XXX   XXXX   XXX   ",
    b"     XXXX    XXXX     ",
    b"        XXXXXX        ",
];
const HAND: [&[u8; 22]; 16] = [
    b"       XX             ",
    b"      X  X            ",
    b"      X  X            ",
    b"      X  X            ",
    b"      X  XXX          ",
    b"      X  X  XXX       ",
    b"      X  X  X  XX     ",
    b"   XX X        X X    ",
    b"  X  XX          X    ",
    b"  X   X          X    ",
    b"   X             X    ",
    b"    X            X    ",
    b"    X           X     ",
    b"     X          X     ",
    b"      X        X      ",
    b"      XXXXXXXXXX      ",
];
const CROSS: [&[u8; 12]; 12] = [
    b"XX        XX",
    b"XXX      XXX",
    b" XXX    XXX ",
    b"  XXX  XXX  ",
    b"   XXXXXX   ",
    b"    XXXX    ",
    b"    XXXX    ",
    b"   XXXXXX   ",
    b"  XXX  XXX  ",
    b" XXX    XXX ",
    b"XXX      XXX",
    b"XX        XX",
];

/// For a screen with this many points.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Sign {
    pub width: u32,
    pub height: u32,
    /// Somebody may use mouse and keyboard too, so it shows a hand and not an eye.
    pub is_operated: bool,
}

impl Sign {
    /// A click here ends what the sign stands for. It lies in the bar of the chat, so it
    /// covers no button of a view.
    pub fn tab(self) -> Area {
        Area {
            x: self.width.saturating_sub(TAB.0),
            y: self.height.saturating_sub(TAB.1),
            width: TAB.0,
            height: TAB.1,
        }
    }

    /// Whether a click here is one on the tab.
    pub fn is_on_tab(self, x: u32, y: u32) -> bool {
        let point = Area {
            x,
            y,
            width: 1,
            height: 1,
        };
        !self.tab().intersection(point).is_empty()
    }

    /// Everything that it covers.
    pub fn areas(self) -> [Area; 5] {
        let Sign { width, height, .. } = self;
        let area = |x, y, width, height| Area {
            x,
            y,
            width,
            height,
        };
        [
            area(0, 0, width, FRAME),
            area(0, height.saturating_sub(FRAME), width, FRAME),
            area(0, 0, FRAME, height),
            area(width.saturating_sub(FRAME), 0, FRAME, height),
            self.tab(),
        ]
    }

    /// Draws what of it lies in this piece of a line.
    pub fn draw(self, x: u32, y: u32, line: &mut [u32]) {
        let piece = Area {
            x,
            y,
            width: line.len() as u32,
            height: 1,
        };
        for area in self.areas() {
            let part = area.intersection(piece);
            if !part.is_empty() {
                line[(part.x - x) as usize..(part.right() - x) as usize].fill(COLOR);
            }
        }
        let Area {
            x: left, y: top, ..
        } = self.tab();
        if self.is_operated {
            draw_shape(&HAND, [INK; 2], (left + 10, top + 6), x, y, line);
        } else {
            draw_shape(&EYE, [INK; 2], (left + 10, top + 7), x, y, line);
        }
        draw_shape(&CROSS, [INK; 2], (left + 46, top + 7), x, y, line);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const SIGN: Sign = Sign {
        width: 200,
        height: 100,
        is_operated: false,
    };

    fn drawn(sign: Sign) -> Vec<u32> {
        let mut points = vec![0; (sign.width * sign.height) as usize];
        for (y, line) in (0..).zip(points.chunks_mut(sign.width as usize)) {
            sign.draw(0, y, line);
        }
        points
    }

    fn is_inside(area: Area, x: u32, y: u32) -> bool {
        let point = Area {
            x,
            y,
            width: 1,
            height: 1,
        };
        !area.intersection(point).is_empty()
    }

    #[test]
    fn it_covers_its_areas_and_nothing_else() {
        let points = drawn(SIGN);
        for (index, point) in (0..).zip(&points) {
            let (x, y) = (index % SIGN.width, index / SIGN.width);
            let is_covered = SIGN.areas().iter().any(|&area| is_inside(area, x, y));
            assert_eq!(*point != 0, is_covered, "{x} {y}");
        }
        assert!((0..4).all(|y| points[y * 200] == COLOR && points[y * 200 + 199] == COLOR));
        assert!(points.contains(&INK));
    }

    #[test]
    fn it_looks_the_same_in_pieces() {
        let whole = drawn(SIGN);
        for y in 0..SIGN.height {
            for (x, width) in [(0, 3), (3, 130), (133, 17), (150, 50)] {
                let mut line = vec![0; width];
                SIGN.draw(x, y, &mut line);
                let start = (y * SIGN.width + x) as usize;
                assert_eq!(line, whole[start..start + width], "{x} {y}");
            }
        }
    }

    #[test]
    fn the_smallest_screen_is_no_problem() {
        for (width, height) in [(1, 1), (30, 2), (69, 5)] {
            assert!(
                drawn(Sign {
                    width,
                    height,
                    is_operated: true
                })
                .iter()
                .all(|&point| point != 0)
            );
        }
    }

    #[test]
    fn it_shows_a_hand_to_whoever_is_operated() {
        let is_operated = true;
        let hand = Sign {
            is_operated,
            ..SIGN
        };
        let (eye, hand) = (drawn(SIGN), drawn(hand));
        assert_ne!(eye, hand);
        // The way out is the same.
        let tab = SIGN.tab();
        for (at, (eye, hand)) in (0..).zip(eye.iter().zip(&hand)) {
            let is_eye = SIGN.is_on_tab(at % 200, at / 200) && at % 200 < tab.x + 34;
            assert!(is_eye || eye == hand, "{at}");
        }
    }
}
