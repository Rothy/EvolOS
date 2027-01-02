//! Finds places for the rooms and for what is around them. It depends on the names and the
//! window, never on a state, so that everything keeps its place while it is used.

use alloc::{vec, vec::Vec};
use evolos_elements::layout::Size;

/// Texts and circles that fit together, from large to small.
pub(super) struct Scale {
    pub thing: Size,
    pub state: Size,
    pub room: Size,
    pub value: Size,
    /// Of a room with one thing. More things make it larger.
    radius: i32,
    /// From a room to the middle of its things.
    ring: i32,
    pub dot: i32,
}

/// For whoever wants it larger, circles first become tighter, in percent. So the names are
/// larger and nobody has to scroll, as long as that is possible.
const TIGHT: [i32; 4] = [100, 85, 70, 55];

/// As large as a view can be by itself. Those before it are for whoever wants it larger, such
/// as on a wall.
const USUAL: usize = 2;

static SCALES: [Scale; 6] = [
    Scale {
        thing: Size(38, 47),
        state: Size(30, 38),
        room: Size(50, 62),
        value: Size(38, 48),
        radius: 184,
        ring: 88,
        dot: 30,
    },
    Scale {
        thing: Size(30, 37),
        state: Size(25, 32),
        room: Size(40, 50),
        value: Size(30, 38),
        radius: 144,
        ring: 70,
        dot: 24,
    },
    Scale {
        thing: Size(24, 30),
        state: Size(20, 26),
        room: Size(32, 40),
        value: Size(24, 31),
        radius: 112,
        ring: 56,
        dot: 19,
    },
    Scale {
        thing: Size(20, 25),
        state: Size(17, 22),
        room: Size(28, 35),
        value: Size(20, 27),
        radius: 88,
        ring: 46,
        dot: 16,
    },
    Scale {
        thing: Size(17, 22),
        state: Size(15, 19),
        room: Size(22, 28),
        value: Size(17, 23),
        radius: 62,
        ring: 34,
        dot: 12,
    },
    Scale {
        thing: Size(15, 20),
        state: Size(14, 18),
        room: Size(18, 24),
        value: Size(15, 20),
        radius: 46,
        ring: 26,
        dot: 9,
    },
];

/// Between a dot and its name.
pub(super) const TO_NAME: i32 = 9;
/// Between what belongs to two rooms.
const ASIDE: i32 = 24;
/// Between two rooms above each other.
const BETWEEN: i32 = 12;
/// So many rooms are beside each other at most.
const MOST_IN_ROW: usize = 7;
/// The width of a room with its things, for its height, in tenths.
const SHAPE: i32 = 17;
/// From the name of a room to its edge.
const NEAR_EDGE: i32 = 12;

/// What a room needs at one scale.
#[derive(Clone, Debug, Default)]
pub(super) struct Wanted {
    /// The width of its own name.
    pub title: i32,
    /// The height of everything that is written in it.
    pub inside: i32,
    /// The widths of the names around it.
    pub names: Vec<i32>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct Spot {
    pub at: (i32, i32),
    pub is_left: bool,
    /// For its name.
    pub width: i32,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct Placed {
    pub at: (i32, i32),
    pub radius: i32,
    pub spots: Vec<Spot>,
}

pub(super) struct Arranged {
    pub scale: &'static Scale,
    pub rooms: Vec<Placed>,
    pub height: i32,
}

/// A room around its own middle.
struct Around {
    radius: i32,
    half: i32,
    /// So far it goes to the left and to the right, with its names.
    wide: [i32; 2],
    spots: Vec<Spot>,
}

impl Scale {
    /// For each thing: its place from the middle of the room.
    fn around(&self, wanted: &Wanted, cell: i32, part: i32) -> Around {
        let count = wanted.names.len() as i32;
        let inside = (wanted.title / 2 + NEAR_EDGE).max(wanted.inside * 6 / 10);
        let (own, ring) = (self.radius * part / 100, self.ring * part / 100);
        let radius = (own + 3 * (count - 1).clamp(0, 20)).max(inside);
        // A long name does not make a room larger than its place.
        let radius = radius.min((cell / 2 - ring - self.dot).max(own));
        let reach = radius + ring;
        let least = self.thing.1 + self.state.1 + 4;
        let left = count / 2;
        let mut spots = Vec::with_capacity(wanted.names.len());
        let (mut wide, mut half) = ([radius; 2], radius);
        for (index, &width) in (0..).zip(&wanted.names) {
            let is_left = index < left;
            let (own, place) = if is_left {
                (left, index)
            } else {
                (count - left, index - left)
            };
            let gap = (reach * 2 / own.max(2)).clamp(least, least * 3 / 2);
            // Two sides that are the same look like a table.
            let shift = match (left == count - left, is_left) {
                (false, _) => 0,
                (_, true) => -gap / 4,
                (_, false) => gap / 4,
            };
            let down = (2 * place - own + 1) * gap / 2 + shift;
            // Many things stand on a high oval.
            let high = reach.max((own - 1) * gap * 11 / 20 + gap / 4);
            let part = 1000 * down / high.max(1);
            let across = reach * (1_000_000 - part * part).max(0).isqrt() / 1000;
            let side = &mut wide[usize::from(!is_left)];
            *side = (*side).max(across + self.dot + TO_NAME + width);
            half = half.max(down.abs() + least / 2);
            spots.push(Spot {
                at: (if is_left { -across } else { across }, down),
                is_left,
                width,
            });
        }
        Around {
            radius,
            half,
            wide,
            spots,
        }
    }
}

impl Around {
    fn width(&self) -> i32 {
        self.wide[0] + self.wide[1] + ASIDE
    }
}

fn width_of(row: &[Around]) -> i32 {
    row.iter().map(Around::width).sum()
}

fn half_of(row: &[Around]) -> i32 {
    row.iter().map(|one| one.half).max().unwrap_or_default()
}

/// One way to do it.
struct Try {
    scale: &'static Scale,
    in_row: usize,
    rooms: Vec<Around>,
    height: i32,
    /// So much of the names does not fit.
    cut: i32,
}

impl Try {
    fn new(scale: &'static Scale, in_row: usize, wanted: &[Wanted], width: i32, part: i32) -> Try {
        let cell = width / in_row as i32;
        let rooms = wanted.iter().map(|one| scale.around(one, cell, part));
        let rooms: Vec<Around> = rooms.collect();
        let rows = || rooms.chunks(in_row);
        Try {
            scale,
            in_row,
            height: rows().map(|row| 2 * half_of(row) + BETWEEN).sum(),
            cut: rows().map(|row| (width_of(row) - width).max(0)).sum(),
            rooms,
        }
    }

    /// How far the places are from a good shape, and how many of them are empty.
    fn odd(&self, (width, height): (i32, i32)) -> i32 {
        let (in_row, count) = (self.in_row as i32, self.rooms.len() as i32);
        let rows = (count + in_row - 1) / in_row;
        let high = (height / rows.max(1)).max(1);
        (width / in_row * 10 / high - SHAPE).abs() + 4 * (in_row * rows - count)
    }
}

/// `rooms` says how many things and values each room has, and `wanted` measures the names of
/// all rooms at a scale. `larger` is how many steps larger it should be than it would be by
/// itself. Then it scrolls if it has to.
pub(super) fn arrange(
    room: (i32, i32),
    rooms: &[(usize, usize)],
    larger: i8,
    mut wanted: impl FnMut(&Scale) -> Vec<Wanted>,
) -> Arranged {
    let (width, height) = room;
    let last = SCALES.len() - 1;
    let mut forced = None;
    let in_rows = || 1..=rooms.len().min(MOST_IN_ROW);
    let mut number = USUAL;
    while let Some(scale) = SCALES.get(number) {
        let is_forced = forced == Some(number);
        let inside = |values: usize| scale.room.1 + values as i32 * scale.value.1;
        // With hundreds of names, measuring them takes most of the time. What does not even
        // fit without any name needs no measuring.
        let bare = rooms.iter().map(|&(things, values)| Wanted {
            title: 0,
            inside: inside(values),
            names: vec![0; things],
        });
        let bare: Vec<Wanted> = bare.collect();
        let fits = |one: &Try| one.height <= height && one.cut == 0;
        let is_hopeless =
            !in_rows().any(|in_row| fits(&Try::new(scale, in_row, &bare, width, 100)));
        if is_hopeless && number != last && !is_forced {
            number += 1;
            continue;
        }
        let mut wanted = wanted(scale);
        for (one, &(_, values)) in wanted.iter_mut().zip(rooms) {
            one.inside = inside(values);
        }
        let parts = if is_forced { &TIGHT[..] } else { &TIGHT[..1] };
        let mut all: Vec<Try> = Vec::new();
        let mut found = None;
        for &part in parts {
            all = in_rows()
                .map(|in_row| Try::new(scale, in_row, &wanted, width, part))
                .collect();
            let fitting = all.iter().enumerate().filter(|(_, one)| fits(one));
            found = fitting.min_by_key(|(_, one)| one.odd(room));
            if found.is_some() {
                break;
            }
        }
        let mut found = found.map(|(_, one)| one);
        if number == last || is_forced {
            // Scrolling is better than names that nobody can read.
            let bad = |one: &&Try| (one.height - height).max(0) + 3 * one.cut;
            found = found.or_else(|| all.iter().min_by_key(bad));
        }
        let wanted = number.saturating_add_signed(-isize::from(larger)).min(last);
        match found {
            Some(found) if forced.is_some() || wanted == number => return place(found, room),
            Some(_) => (forced, number) = (Some(wanted), wanted),
            None => number += 1,
        }
    }
    Arranged {
        scale: &SCALES[0],
        rooms: Vec::new(),
        height: 0,
    }
}

/// Gives the rooms their places, with the same space between them.
fn place(found: &Try, (width, height): (i32, i32)) -> Arranged {
    let scale = found.scale;
    let count = found.rooms.len().div_ceil(found.in_row).max(1) as i32;
    let spare = (height - found.height).max(0) / count;
    let mut rooms = Vec::with_capacity(found.rooms.len());
    let mut top = 0;
    for row in found.rooms.chunks(found.in_row) {
        let own = row.len() as i32;
        let half = half_of(row);
        let beside = width - width_of(row);
        // What is missing, each name gives a part of.
        let less = ((-beside).max(0) + 2 * own - 1) / (2 * own);
        let beside = beside.max(0) / own;
        let mut left = 0;
        for (column, around) in row.iter().enumerate() {
            let wide = around.wide.map(|wide| (wide - less).max(around.radius));
            let whole = wide[0] + wide[1] + ASIDE + beside;
            // A little up and down, or it looks like a table.
            let shift = match (own, column % 2) {
                (1, _) => 0,
                (_, 0) => -spare.min(70) / 3,
                _ => spare.min(70) / 3,
            };
            let middle = (
                left + (ASIDE + beside) / 2 + wide[0],
                top + half + (BETWEEN + spare) / 2 + shift,
            );
            left += whole;
            let spots = around.spots.iter().map(|spot| {
                let side = wide[usize::from(!spot.is_left)];
                let most = side - spot.at.0.abs() - scale.dot - TO_NAME;
                Spot {
                    at: (middle.0 + spot.at.0, middle.1 + spot.at.1),
                    width: spot.width.min(most.max(0)),
                    ..*spot
                }
            });
            rooms.push(Placed {
                at: middle,
                radius: around.radius,
                spots: spots.collect(),
            });
        }
        top += 2 * half + BETWEEN + spare;
    }
    Arranged {
        scale,
        rooms,
        height: found.height.max(height),
    }
}
