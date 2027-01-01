//! Where the lines go: straight, or in a bow around a room that they have nothing to do with.
//! Behind that room, it would look as if they began there.

use alloc::{collections::BTreeMap, vec::Vec};

use super::arrange::{Arranged, NAME, Spot, What, Wire};

type Point = (i32, i32);

/// Between a line and a room that is not its own.
const CLEAR: i32 = 6;
/// Between two lines in the same gap, if there is room.
const LANE: i32 = 9;
/// Above the first room and below the last one.
const OUTSIDE: i32 = 60;
/// A dot has a little room around it, and a room does not.
const DOT: i32 = 60;
/// Each half of a bow has so many pieces.
const PIECES: i32 = 8;

/// The rooms above each other, from top to bottom.
struct Column {
    x: i32,
    radius: i32,
    rooms: Vec<i32>,
}

/// The points of each line, from the edge of one circle to that of the other.
pub(super) fn routes(all: &Arranged) -> Vec<Vec<Point>> {
    let columns = columns(all);
    // Each gap between two rooms with the lines that go through it, by where they would be.
    let mut gaps: BTreeMap<(usize, usize), Vec<(i32, usize)>> = BTreeMap::new();
    for (number, wire) in all.wires.iter().enumerate() {
        let (from, to) = ends(all, wire);
        for (place, column) in columns.iter().enumerate() {
            if let Some((gap, height)) = column.gap(from.at, to.at) {
                gaps.entry((place, gap)).or_default().push((height, number));
            }
        }
    }
    let straight = |wire: &Wire| {
        let (from, to) = ends(all, wire);
        Vec::from([edge(from, to.at), edge(to, from.at)])
    };
    let mut routes: Vec<Vec<Point>> = all.wires.iter().map(straight).collect();
    for ((place, gap), mut lines) in gaps {
        let column = &columns[place];
        lines.sort_unstable();
        let (top, bottom) = column.edges(gap);
        let count = lines.len() as i32;
        let lane = ((bottom - top) / count).min(LANE);
        let middle = lines.iter().map(|(height, _)| height).sum::<i32>() / count;
        let half = lane * (count - 1) / 2;
        let first = (middle - half).min(bottom - 2 * half).max(top);
        for (line, (_, number)) in (0..).zip(lines) {
            let (from, to) = ends(all, &all.wires[number]);
            routes[number] = bow(from, (column.x, first + lane * line), to);
        }
    }
    routes
}

/// A point on the line, in hundredths of its way from the left to the right.
pub(super) fn along(points: &[Point], part: i32) -> Point {
    let (Some(&first), Some(&last)) = (points.first(), points.last()) else {
        return (0, 0);
    };
    let x = first.0 + (last.0 - first.0) * part / 100;
    let mut pieces = points.windows(2);
    let piece = pieces.find(|piece| (piece[0].0..=piece[1].0).contains(&x));
    let y = piece.map_or(first.1, |piece| height(piece[0], piece[1], x));
    (x, y)
}

fn ends<'a>(all: &'a Arranged, wire: &Wire) -> (&'a Spot, &'a Spot) {
    (&all.spots[wire.from], &all.spots[wire.to])
}

fn columns(all: &Arranged) -> Vec<Column> {
    let mut columns: Vec<Column> = Vec::new();
    for spot in &all.spots {
        if !matches!(spot.what, What::Place(_)) {
            continue;
        }
        match columns.iter_mut().find(|column| column.x == spot.at.0) {
            Some(column) => column.rooms.push(spot.at.1),
            None => columns.push(Column {
                x: spot.at.0,
                radius: spot.radius,
                rooms: Vec::from([spot.at.1]),
            }),
        }
    }
    for column in &mut columns {
        column.rooms.sort_unstable();
    }
    columns
}

impl Column {
    /// From the top of a circle to the end of its name.
    fn around(&self, room: i32) -> (i32, i32) {
        let top = room - self.radius - CLEAR;
        (top, room + self.radius + NAME)
    }

    /// The upper and the lower end of the gap above this room.
    fn edges(&self, gap: usize) -> (i32, i32) {
        let above = gap.checked_sub(1).and_then(|room| self.rooms.get(room));
        let above = above.map(|room| self.around(*room).1);
        let below = self.rooms.get(gap).map(|room| self.around(*room).0);
        match (above, below) {
            (Some(above), Some(below)) => (above, below.max(above)),
            (Some(above), None) => (above, above + OUTSIDE),
            (None, Some(below)) => (below - OUTSIDE, below),
            (None, None) => (0, 0),
        }
    }

    /// If a room is in the way: the gap that is next to the straight line, and where that
    /// line would be. Among many rooms, there can be no gap.
    fn gap(&self, from: Point, to: Point) -> Option<(usize, i32)> {
        let is_between = from.0 < self.x - self.radius && self.x + self.radius < to.0;
        if !is_between {
            return None;
        }
        let here = height(from, to, self.x);
        // A steep line can come near a room beside its middle.
        let sides = [-1, 0, 1].map(|side| height(from, to, self.x + side * self.radius / 2));
        let is_hit = |room: &i32| {
            let (top, bottom) = self.around(*room);
            sides.iter().any(|side| (top..bottom).contains(side))
        };
        let room = self.rooms.iter().position(is_hit)?;
        let (top, bottom) = self.around(self.rooms[room]);
        let sides = [(here - top, room), (bottom - here, room + 1)];
        let free = sides.into_iter().filter(|(_, gap)| {
            let (top, bottom) = self.edges(*gap);
            bottom > top
        });
        free.min().map(|(_, gap)| (gap, here))
    }
}

/// Goes through this point, where it is level.
fn bow(from: &Spot, through: Point, to: &Spot) -> Vec<Point> {
    let start = edge(from, through);
    let end = edge(to, through);
    let mut points = Vec::new();
    for step in 0..PIECES {
        points.push(bent(start, through, step));
    }
    points.push(through);
    for step in (0..PIECES).rev() {
        points.push(bent(end, through, step));
    }
    points
}

/// On a curve that leaves one point straight and comes to the other one level.
fn bent(from: Point, to: Point, step: i32) -> Point {
    let along = |from: i32, to: i32| from + (to - from) * step / PIECES;
    // What is left, squared, so that it is level at its end.
    let left = PIECES - step;
    let y = to.1 + (from.1 - to.1) * left * left / (PIECES * PIECES);
    (along(from.0, to.0), y)
}

/// Where the line to this point leaves the circle.
fn edge(spot: &Spot, to: Point) -> Point {
    let across = (to.0 - spot.at.0, to.1 - spot.at.1);
    let length = (across.0 * across.0 + across.1 * across.1)
        .unsigned_abs()
        .isqrt();
    let length = (length as i32).max(1);
    let radius = spot.radius + if spot.radius < DOT { 2 } else { 0 };
    (
        spot.at.0 + across.0 * radius / length,
        spot.at.1 + across.1 * radius / length,
    )
}

/// How high the line through both points is here.
fn height(from: Point, to: Point, x: i32) -> i32 {
    let width = to.0 - from.0;
    if width == 0 {
        return from.1;
    }
    from.1 + (to.1 - from.1) * (x - from.0) / width
}

#[cfg(test)]
mod tests {
    use super::*;

    const ROOM: i32 = 600;

    fn spot(what: What, at: Point, radius: i32) -> Spot {
        Spot {
            what,
            id: 0,
            at,
            radius,
            gap: 0,
            name: 0,
            count: 1,
            is_red: false,
        }
    }

    /// Lines from a room at the left to these heights at the right, past rooms in between.
    fn past(rooms: &[i32], to: &[i32]) -> Vec<Vec<Point>> {
        let mut spots = Vec::from([spot(What::Place(0), (400, 200), 34)]);
        let between = rooms.iter().enumerate();
        spots.extend(between.map(|(room, y)| spot(What::Place(room + 1), (ROOM, *y), 34)));
        let first = spots.len();
        let effects = to.iter().enumerate();
        spots.extend(effects.map(|(effect, y)| spot(What::Effect(effect), (1000, *y), 9)));
        let wires = (first..spots.len()).map(|to| Wire {
            from: 0,
            to,
            paths: Vec::new(),
        });
        routes(&Arranged {
            wires: wires.collect(),
            spots,
            ..Arranged::default()
        })
    }

    #[test]
    fn a_line_with_nothing_in_its_way_is_straight() {
        assert_eq!(past(&[500], &[200]), [[(436, 200), (989, 200)]]);
        // At the edge of the room that it belongs to, there is no other one.
        assert_eq!(past(&[], &[700])[0].len(), 2);
    }

    #[test]
    fn a_line_goes_around_a_room_and_its_name_on_the_shorter_way() {
        for (room, to, is_above) in [
            (292, 420, true),
            (292, 560, false),
            (220, 200, true),
            // It would only go through the name.
            (150, 200, false),
            // It would only touch the circle on its way down.
            (400, 560, true),
        ] {
            let points = &past(&[room], &[to])[0];
            let (_, y) = along(points, 29);
            assert_eq!(y < room, is_above, "{room}: {points:?}");
            for &(x, y) in points {
                let (right, down) = (x - ROOM, y - room);
                assert!(right * right + down * down > 34 * 34, "{room}: {points:?}");
            }
        }
    }

    #[test]
    fn lines_in_the_same_gap_stay_apart() {
        let lines = past(&[220, 400], &[250, 260, 270]);
        let mut heights: Vec<i32> = lines
            .iter()
            .filter_map(|points| points.iter().find(|(x, _)| *x == ROOM))
            .map(|(_, y)| *y)
            .collect();
        assert_eq!(heights.len(), 3);
        heights.dedup();
        assert_eq!(heights.len(), 3, "{heights:?}");
        assert!(heights.is_sorted());
    }

    #[test]
    fn a_line_between_rooms_without_a_gap_stays_straight() {
        let rooms: Vec<i32> = (-9..9).map(|row| 60 * row).collect();
        assert_eq!(past(&rooms, &[200])[0].len(), 2);
    }

    #[test]
    fn a_word_finds_its_place_on_a_bow() {
        let points = &past(&[200], &[200])[0];
        assert_eq!(along(points, 0), points[0]);
        assert_eq!(along(points, 100), points[points.len() - 1]);
        let (x, y) = along(points, 29);
        assert!((ROOM - 10..ROOM + 10).contains(&x) && y != 200);
    }
}
