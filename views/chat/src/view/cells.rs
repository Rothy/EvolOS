//! The panel with the cells of the computer.

use alloc::{format, string::String};
use evolos_elements::{
    flow::{At, Flow},
    font::Face,
    icon::Icon,
    paint::Rect,
    scene::{Button, Look},
    style::{BODY, BUTTON, HEADING, LINE, MUTED, RAISED, SMALL, TEXT},
};
use evolos_protocol::{CellInfo, CellState, DRIVER_CELLS, VIEW_CELLS};
use evolos_setup::map::{draw_map, map_height, state_color};

use super::{Scene, draw_fact};
use crate::app::{Action, App};

impl App {
    pub(crate) fn draw_panel(&mut self, scene: &mut Scene, area: Rect) {
        scene.fill(area, 0, RAISED);
        scene.fill(Rect::new(area.x, area.y, 1, area.height), 0, LINE);
        scene.hit(area, Action::Nothing);
        let mut scroll = core::mem::take(&mut self.panel_scroll);
        scene.scroll(area, area.width - 48, &mut scroll, |scene, at| {
            self.draw_cells(scene, at)
        });
        self.panel_scroll = scroll;
    }

    fn draw_cells(&self, scene: &mut Scene, at: At) -> i32 {
        let mut flow = Flow::new(at);
        flow.add(|at| {
            scene.text((at.x, at.y + 2), HEADING, Face::Bold, TEXT, "Cells");
            let place = At::new(at.x + at.width - BUTTON + 8, at.y, BUTTON);
            let close = Button::new(Some(Action::ClosePanel), "", Look::Quiet).icon(Icon::Close);
            scene.buttons(place, &[close])
        });
        flow.near(|at| {
            let text = "Every part of EvolOS runs in a cell of its own and reaches only what it \
                        is connected to. If one crashes, the others go on and it starts again.";
            let place = (at.x, at.y);
            scene.paragraph(place, SMALL, Face::Regular, MUTED, text, at.width)
        });
        let selected = self.shown.unwrap_or(usize::MAX);
        flow.add(|at| {
            let map = Rect::new(at.x, at.y, at.width.min(420), map_height(&self.cells));
            draw_map(
                scene,
                &self.cells,
                map,
                9,
                Some((selected, Action::SelectCell)),
            );
            map.height
        });
        let Some(cell) = self.cells.get(selected) else {
            return flow.height();
        };
        flow.add(|at| {
            scene.fill(Rect::new(at.x, at.y, at.width, 1), 0, LINE);
            1
        });
        flow.add(|at| {
            scene.text((at.x, at.y), BODY, Face::Bold, TEXT, &cell.name);
            let state = state_text(cell);
            let width = scene.fonts.width(SMALL.style(Face::Regular), &state) as i32;
            let place = (at.x + at.width - width, at.y + 3);
            scene.text(place, SMALL, Face::Regular, state_color(cell.state), &state);
            BODY.1
        });
        flow.near(|at| {
            let mut y = at.y;
            for (label, value) in [("May", &cell.rights), ("Talks to", &cell.talks_to)] {
                y += draw_fact(scene, (at.x, y), at.width, label, value);
            }
            if let Some(view) = self.view_in(&cell.name) {
                for (label, value) in [("Shows", &view.title), ("Drawn by", &view.engine)] {
                    y += draw_fact(scene, (at.x, y), at.width, label, value);
                }
            }
            y - at.y
        });
        if !can_restart(cell) {
            return flow.height();
        }
        flow.add(|at| {
            let label = match cell.state {
                CellState::Running if is_for_view(cell) => "End",
                CellState::Failed | CellState::NotNeeded => "Start",
                _ => "Restart",
            };
            let restart = Button::new(Some(Action::EndCell(selected)), label, Look::Outlined);
            let crash = Button::new(Some(Action::Crash), "Crash it", Look::Outlined);
            let count = if cell.name == "chat" { 2 } else { 1 };
            scene.buttons(at, &[restart, crash][..count])
        });
        flow.height()
    }
}

/// Whether the button is there. Only a program that a person approves, an open view or a
/// manager of the unit starts the others.
pub(crate) fn can_restart(cell: &CellInfo) -> bool {
    let is_running = cell.state == CellState::Running;
    let is_empty = (is_for_driver(cell) || is_camera(cell) || is_for_others(cell))
        && cell.state == CellState::NotNeeded;
    let is_empty = is_empty || cell.state == CellState::NotInstalled;
    !is_empty && (is_running || !is_for_view(cell))
}

/// Its program comes from the person.
fn is_for_driver(cell: &CellInfo) -> bool {
    cell.name == "trial" || DRIVER_CELLS.contains(&&*cell.name)
}

/// The chat gives it a view and starts it.
pub(crate) fn is_for_view(cell: &CellInfo) -> bool {
    VIEW_CELLS.contains(&&*cell.name)
}

/// Runs while a person sees the picture.
fn is_camera(cell: &CellInfo) -> bool {
    cell.name == "camera"
}

/// Runs while a manager of the unit sees this screen.
fn is_for_others(cell: &CellInfo) -> bool {
    cell.name == "remote"
}

fn state_text(cell: &CellInfo) -> String {
    let state = match cell.state {
        CellState::NotNeeded if is_for_driver(cell) => "No driver in it",
        CellState::NotNeeded if is_for_view(cell) => "No view in it",
        CellState::NotNeeded if is_camera(cell) => "No camera is open",
        CellState::NotNeeded if is_for_others(cell) => "Nobody sees this screen from elsewhere",
        CellState::Running => "Running",
        CellState::Restarting => "Starting again",
        CellState::Failed => "Failed",
        CellState::NotNeeded => "Not needed on this PC",
        CellState::NotInstalled => "Not installed",
    };
    match cell.restarts {
        0 => state.into(),
        1 => format!("{state}, restarted once"),
        count => format!("{state}, restarted {count} times"),
    }
}
