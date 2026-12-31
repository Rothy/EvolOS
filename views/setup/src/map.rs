//! The living picture of the system, which is also the logo of EvolOS.

use alloc::{vec, vec::Vec};
use evolos_elements::{
    font::Face,
    paint::Rect,
    scene::Scene,
    style::{AMBER, EDGE, LINE, LIVING, MUTED, RAISED, RAISED_MORE, SMALL, TEXT},
};
use evolos_protocol::{CellInfo, CellState, DRIVER_CELLS, VIEW_CELLS};

const CELL_ROW: i32 = 60;

pub fn state_color(state: CellState) -> u32 {
    match state {
        CellState::Running => LIVING,
        CellState::Restarting | CellState::Failed => AMBER,
        CellState::NotNeeded | CellState::NotInstalled => MUTED,
    }
}

/// Only a view names the chat, because its channel comes and goes.
fn neighbours<'a>(cells: &'a [CellInfo], cell: &'a CellInfo) -> impl Iterator<Item = usize> + 'a {
    let talks_to = |a: &CellInfo, b: &str| a.talks_to.split(", ").any(|name| name == b);
    let named = cell.talks_to.split(", ");
    let named = named.filter_map(|name| cells.iter().position(|cell| cell.name == name));
    let others = cells.iter().enumerate();
    named.chain(
        others
            .filter(move |(_, other)| talks_to(other, &cell.name) && !talks_to(cell, &other.name))
            .map(|(index, _)| index),
    )
}

/// Places the chat on the left and every other cell in a column by its
/// distance from it, in parts of a thousand. Cells stay close to their
/// neighbours, so that the lines rarely cross.
fn places(cells: &[CellInfo]) -> Vec<Option<(i32, i32)>> {
    let mut found: Vec<(usize, usize)> = cells
        .iter()
        .position(|cell| cell.name == "chat")
        .map(|chat| (chat, 0))
        .into_iter()
        .collect();
    let mut done = 0;
    // These cells are there only with a driver of the person, an open view, an open
    // camera, or somebody who sees this screen from another computer. Parts of EvolOS
    // that nobody installed are not there at all.
    let is_empty = |cell: &CellInfo| {
        let comes_and_goes = DRIVER_CELLS.contains(&&*cell.name)
            || VIEW_CELLS.contains(&&*cell.name)
            || ["camera", "remote"].contains(&&*cell.name);
        cell.state == CellState::NotInstalled
            || comes_and_goes && cell.state == CellState::NotNeeded
    };
    while let Some(&(index, column)) = found.get(done) {
        for next in neighbours(cells, &cells[index]) {
            if !is_empty(&cells[next]) && found.iter().all(|&(other, _)| other != next) {
                found.push((next, column + 1));
            }
        }
        done += 1;
    }
    let last = found.last().map_or(0, |&(_, column)| column + 1);
    for (index, cell) in cells.iter().enumerate() {
        if !is_empty(cell) && found.iter().all(|&(other, _)| other != index) {
            found.push((index, last));
        }
    }
    let count = found.last().map_or(1, |&(_, column)| column + 1) as i32;
    let mut places = vec![None; cells.len()];
    for (order, &(index, column)) in found.iter().enumerate() {
        let same = |found: &[(usize, usize)]| found.iter().filter(|cell| cell.1 == column).count();
        let (row, rows) = (same(&found[..order]) as i32, same(&found) as i32);
        places[index] = Some((
            (column as i32 * 2 + 1) * 500 / count,
            (row * 2 + 1) * 500 / rows,
        ));
    }
    places
}

/// Leaves every cell of the fullest column room for its name.
pub fn map_height(cells: &[CellInfo]) -> i32 {
    let places: Vec<(i32, i32)> = places(cells).into_iter().flatten().collect();
    let rows = |column| places.iter().filter(|place| place.0 == column).count();
    let most = places.iter().map(|place| rows(place.0)).max();
    most.unwrap_or(0) as i32 * CELL_ROW
}

/// A channel or another connection. Dashes are for what does not belong to EvolOS.
pub fn draw_line<A: Copy + PartialEq>(
    scene: &mut Scene<A>,
    from: (i32, i32),
    to: (i32, i32),
    (width, color): (i32, u32),
    is_dashed: bool,
) {
    const DASH: i32 = 8;
    if !is_dashed {
        return scene.line(from, to, width, color);
    }
    let across = (to.0 - from.0, to.1 - from.1);
    let length = across.0.unsigned_abs().max(across.1.unsigned_abs()) as i32;
    let at = |along: i32| {
        let part = |from: i32, across: i32| {
            from + (i64::from(across) * i64::from(along) / i64::from(length.max(1))) as i32
        };
        (part(from.0, across.0), part(from.1, across.1))
    };
    for start in (0..length).step_by(2 * DASH as usize) {
        scene.line(at(start), at((start + DASH).min(length)), width, color);
    }
}

/// Full if it works, and otherwise a ring around its ground.
pub fn draw_dot<A: Copy + PartialEq>(
    scene: &mut Scene<A>,
    (x, y): (i32, i32),
    radius: i32,
    color: u32,
    ring: Option<u32>,
) {
    let dot = Rect::new(x - radius, y - radius, 2 * radius, 2 * radius);
    scene.fill(dot, radius, ring.unwrap_or(color));
    if ring.is_some() {
        scene.outline(dot, radius, color, 2);
    }
}

/// The number of the chosen cell, and what choosing another one does.
pub type Choice<A> = (usize, fn(usize) -> A);

/// The living picture of the system: a dot for each cell and a line for each
/// channel. With a choice it has names and can be used.
pub fn draw_map<A: Copy + PartialEq>(
    scene: &mut Scene<A>,
    cells: &[CellInfo],
    area: Rect,
    radius: i32,
    choice: Option<Choice<A>>,
) {
    let large = choice.is_some();
    let mut places = places(cells);
    for (x, y) in places.iter_mut().flatten() {
        *x = area.x + area.width * *x / 1000;
        *y = area.y + area.height * *y / 1000;
    }
    let first = places.iter().flatten().map(|place| place.0).min();
    if let Some(first) = first.filter(|_| !large) {
        // The logo begins exactly where its area begins.
        let left = first - radius - area.x;
        let places = places.iter_mut().flatten();
        places.for_each(|place| place.0 -= left);
    }
    let runs = |cell: &CellInfo| cell.state == CellState::Running;
    let mut marked = vec![false; cells.len()];
    if let Some((selected, action)) = choice {
        for (index, place) in places.iter().enumerate() {
            let &Some((x, y)) = place else {
                continue;
            };
            let area = Rect::new(x - 44, y - radius - 8, 88, 2 * radius + 40);
            let hover = scene.active(area, 10, action(index));
            marked[index] = hover || selected == index;
            if marked[index] {
                scene.fill(area, 10, RAISED_MORE);
            }
        }
    }
    for (index, cell) in cells.iter().enumerate() {
        for other in neighbours(cells, cell).filter(|&other| other > index) {
            let (Some(from), Some(to)) = (places[index], places[other]) else {
                continue;
            };
            if large || runs(cell) && runs(&cells[other]) {
                let connected = runs(cell) && runs(&cells[other]);
                let color = if connected { EDGE } else { LINE };
                let width = if radius > 4 { 2 } else { 1 };
                draw_line(scene, from, to, (width, color), false);
            }
        }
    }
    for (index, (cell, place)) in cells.iter().zip(&places).enumerate() {
        let &Some((x, y)) = place else {
            continue;
        };
        if large {
            let name = scene.fonts.width(SMALL.style(Face::Regular), &cell.name) as i32;
            let place = (x - name / 2, y + radius + 6);
            let ground = if marked[index] { RAISED_MORE } else { RAISED };
            let label = Rect::new(place.0 - 2, place.1, name + 4, SMALL.1);
            scene.fill(label, 0, ground);
            scene.text(place, SMALL, Face::Regular, TEXT, &cell.name);
        }
        let color = state_color(cell.state);
        if runs(cell) {
            draw_dot(scene, (x, y), radius, color, None);
        } else if large {
            let ground = if marked[index] { RAISED_MORE } else { RAISED };
            draw_dot(scene, (x, y), radius, color, Some(ground));
        } else if cell.state == CellState::Failed {
            let dot = Rect::new(x - radius, y - radius, 2 * radius, 2 * radius);
            scene.outline(dot, radius, color, 1);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn cell(name: &str, talks_to: &str) -> CellInfo {
        CellInfo {
            name: name.into(),
            state: CellState::Running,
            restarts: 0,
            rights: "none".into(),
            talks_to: talks_to.into(),
        }
    }

    #[test]
    fn the_map_follows_the_connections() {
        let cells = [
            cell("display", "ps2, usb, chat"),
            cell("ps2", "display"),
            cell("usb", "display"),
            cell("chat", "display, model, network"),
            cell("model", "chat"),
            cell("alone", "none"),
            cell("network", "chat, card"),
            cell("card", "network"),
        ];
        let places: Vec<(i32, i32)> = places(&cells).into_iter().flatten().collect();
        let columns: Vec<i32> = places.iter().map(|place| place.0).collect();
        assert_eq!(columns, [375, 625, 625, 125, 375, 875, 375, 625]);
        assert!(places[2].1 < places[7].1, "next to its neighbour");
        for (index, place) in places.iter().enumerate() {
            assert!(!places[..index].contains(place));
        }
        assert_eq!(map_height(&cells), 3 * CELL_ROW);
        assert!(super::places(&[]).is_empty());
    }

    #[test]
    fn a_cell_without_a_driver_is_not_on_the_map() {
        let mut cells = [cell("chat", "none"), cell("driver 1", "none")];
        assert!(places(&cells).iter().all(Option::is_some));
        cells[1].state = CellState::NotNeeded;
        assert_eq!(places(&cells), [Some((500, 500)), None]);
        assert_eq!(map_height(&cells), CELL_ROW);
    }

    #[test]
    fn a_camera_is_on_the_map_while_it_is_open() {
        let mut cells = [cell("chat", "none"), cell("camera", "none")];
        assert!(places(&cells).iter().all(Option::is_some));
        cells[1].state = CellState::NotNeeded;
        assert_eq!(places(&cells), [Some((500, 500)), None]);
    }

    #[test]
    fn whoever_shows_this_screen_is_on_the_map_during_a_session() {
        let mut cells = [cell("chat", "none"), cell("remote", "none")];
        assert!(places(&cells).iter().all(Option::is_some));
        cells[1].state = CellState::NotNeeded;
        assert_eq!(places(&cells), [Some((500, 500)), None]);
    }

    #[test]
    fn an_open_view_is_beside_the_chat() {
        let mut cells = [cell("view 1", "chat"), cell("chat", "none")];
        assert_eq!(places(&cells), [Some((750, 500)), Some((250, 500))]);
        cells[0].state = CellState::NotNeeded;
        assert_eq!(places(&cells), [None, Some((500, 500))]);
    }
}
