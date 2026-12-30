//! Puts the pointer on top of the window, line by line.

use evolos_protocol::Area;

/// X is the edge, a dot the inside.
const POINTER: [&[u8; 12]; 19] = [
    b"X           ",
    b"XX          ",
    b"X.X         ",
    b"X..X        ",
    b"X...X       ",
    b"X....X      ",
    b"X.....X     ",
    b"X......X    ",
    b"X.......X   ",
    b"X........X  ",
    b"X.........X ",
    b"X..........X",
    b"X......XXXXX",
    b"X...X..X    ",
    b"X..X X..X   ",
    b"X.X  X..X   ",
    b"XX    X..X  ",
    b"X     X..X  ",
    b"       XX   ",
];
const EDGE: u32 = 0x10_1014;
const INSIDE: u32 = 0xF5_F5F7;

/// Where the pointer is drawn. Its tip is at the given place.
pub fn pointer_area((x, y): (u32, u32)) -> Area {
    Area {
        x,
        y,
        width: POINTER[0].len() as u32,
        height: POINTER.len() as u32,
    }
}

/// Draws the part of the pointer that lies in this piece of a line.
pub fn draw_pointer(place: (u32, u32), x: u32, y: u32, line: &mut [u32]) {
    draw_shape(&POINTER, [EDGE, INSIDE], place, x, y, line);
}

/// Draws the part of a shape that lies in this piece of a line. The first color is for
/// each X, the second one for each dot.
pub fn draw_shape<const WIDTH: usize>(
    shape: &[&[u8; WIDTH]],
    colors: [u32; 2],
    place: (u32, u32),
    x: u32,
    y: u32,
    line: &mut [u32],
) {
    let Some(row) = y
        .checked_sub(place.1)
        .and_then(|row| shape.get(row as usize))
    else {
        return;
    };
    for (column, &kind) in (place.0..).zip(*row) {
        let color = match kind {
            b'X' => colors[0],
            b'.' => colors[1],
            _ => continue,
        };
        if let Some(index) = column.checked_sub(x)
            && let Some(pixel) = line.get_mut(index as usize)
        {
            *pixel = color;
        }
    }
}

/// Exchanges red and blue for screens that want red first.
pub fn swap_colors(line: &mut [u32]) {
    for pixel in line {
        *pixel = pixel.swap_bytes() >> 8;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_pointer_is_cut_at_the_edges() {
        let mut line = [7; 4];
        draw_pointer((2, 5), 0, 5, &mut line);
        assert_eq!(line, [7, 7, EDGE, 7]);
        let mut line = [7; 3];
        draw_pointer((2, 5), 3, 8, &mut line);
        assert_eq!(line, [INSIDE, INSIDE, EDGE]);
        for row in [4, 24] {
            draw_pointer((0, 5), 0, row, &mut line);
            assert_eq!(line, [INSIDE, INSIDE, EDGE]);
        }
    }

    #[test]
    fn colors_change_places() {
        let mut line = [0x11_2233];
        swap_colors(&mut line);
        assert_eq!(line, [0x33_2211]);
    }
}
