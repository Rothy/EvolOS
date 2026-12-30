//! The pointer of the other computer. It is not in the picture that comes from there.

use evolos_protocol::Area;

const WIDTH: u32 = 12;
const HEIGHT: u32 = 17;
const EDGE: u32 = 0x10_1014;
const INSIDE: u32 = 0xF5_F5F7;

/// Where it is drawn. Its tip is at the given place.
pub fn area((x, y): (u32, u32)) -> Area {
    Area {
        x,
        y,
        width: WIDTH,
        height: HEIGHT,
    }
}

/// An arrow to the upper left, without what is outside of `clip`.
pub fn draw(place: (u32, u32), window: &mut [u32], width: usize, clip: Area) {
    let area = area(place);
    for y in area.y.max(clip.y)..area.bottom().min(clip.bottom()) {
        let row = y - area.y;
        // It becomes wider with each line, and narrower again below.
        let last = if row < WIDTH {
            row
        } else {
            (HEIGHT - 1 - row) * 5 / 2
        };
        for x in area.x.max(clip.x)..(area.x + last + 1).min(clip.right()) {
            let column = x - area.x;
            let is_edge = column == 0 || column == last || row + 1 == HEIGHT;
            let color = if is_edge { EDGE } else { INSIDE };
            window[y as usize * width + x as usize] = color;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn it_is_an_arrow_and_stays_inside() {
        let whole = Area {
            x: 0,
            y: 0,
            width: 30,
            height: 30,
        };
        let mut window = vec![7; 30 * 30];
        draw((3, 5), &mut window, 30, whole);
        assert_eq!(window[5 * 30 + 3], EDGE, "the tip");
        assert_eq!(window[8 * 30 + 4], INSIDE);
        for (index, color) in window.iter().enumerate() {
            let (x, y) = ((index % 30) as u32, (index / 30) as u32);
            let is_inside = (3..3 + WIDTH).contains(&x) && (5..5 + HEIGHT).contains(&y);
            assert!(is_inside || *color == 7, "{x} {y}");
        }
        let clip = Area {
            x: 5,
            y: 6,
            width: 4,
            height: 3,
        };
        for place in [(0, 0), (3, 5), (8, 8), (29, 29), (4095, 2303)] {
            let mut window = vec![7; 30 * 30];
            draw(place, &mut window, 30, clip);
            for (index, color) in window.iter().enumerate() {
                let (x, y) = ((index % 30) as u32, (index / 30) as u32);
                let is_inside = (5..9).contains(&x) && (6..9).contains(&y);
                assert!(is_inside || *color == 7, "{place:?} {x} {y}");
            }
        }
    }
}
