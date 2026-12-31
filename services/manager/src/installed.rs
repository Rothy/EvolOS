//! Which cells belong to a part of EvolOS that is not on every PC, and what happens to
//! them when a person installs or removes it.
//! See docs/adr/0080-parts-that-come-when-needed.md

use evolos_protocol::{CellState, SystemPart};
use evolos_system_parts::{about, part_of};

use crate::manifest::CELLS;

/// What the manager does with a cell of a part.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Step {
    Start,
    /// It still ends, because somebody has just removed the part.
    StartAfterEnd,
    End,
}

/// Before anybody says whether the part is here, its cells wait.
pub fn first_state(cell: &str) -> CellState {
    match part_of(cell) {
        Some(part) if part.choice.is_some() => CellState::NotInstalled,
        _ => CellState::Restarting,
    }
}

/// The places of the cells of this part in [`CELLS`]. None if nobody can remove it.
pub fn cells_of(part: SystemPart) -> impl Iterator<Item = usize> {
    let part = about(part);
    let names = part.choice.as_ref().map_or(&[][..], |_| part.cells);
    let all = CELLS.iter().enumerate();
    all.filter_map(move |(index, cell)| names.contains(&cell.name).then_some(index))
}

/// `runs` is whether the cell has not ended yet. The chat says the same again after each
/// of its starts, and then nothing changes.
pub fn step(state: CellState, runs: bool, is_here: bool) -> Option<Step> {
    match (state == CellState::NotInstalled, is_here) {
        (true, true) if runs => Some(Step::StartAfterEnd),
        (true, true) => Some(Step::Start),
        (false, false) => Some(Step::End),
        (true, false) | (false, true) => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::manifest::{AROUND_REMOTE, CONNECTIONS, DRIVERS, REMOTE, program_of_view};
    use evolos_protocol::ViewKind;
    use evolos_system_parts::{BASE, PARTS, choices};

    fn place(name: &str) -> usize {
        CELLS.iter().position(|cell| cell.name == name).unwrap()
    }

    /// Whoever adds a cell decides whether every PC needs it.
    #[test]
    fn each_cell_is_in_the_base_or_in_a_part() {
        for cell in CELLS {
            let is_driver = DRIVERS.iter().any(|driver| driver.cell.name == cell.name);
            let places = [
                BASE.contains(&cell.name),
                part_of(cell.name).is_some(),
                is_driver,
            ];
            let count = places.iter().filter(|is_in| **is_in).count();
            assert_eq!(count, 1, "{} is in {count} places", cell.name);
        }
        let of_parts = PARTS.iter().flat_map(|part| part.cells);
        for name in BASE.iter().chain(of_parts) {
            assert!(CELLS.iter().any(|cell| cell.name == *name), "{name}");
        }
    }

    #[test]
    fn each_part_names_its_files() {
        for part in &PARTS {
            for name in part.cells {
                let file = CELLS[place(name)].file;
                let others = CELLS.iter().filter(|cell| cell.file == file);
                let is_shared = others.count() > 1;
                assert_ne!(part.files.contains(&file), is_shared, "{name}: {file}");
            }
        }
        for (kind, part) in [
            (ViewKind::Page, SystemPart::WebPages),
            (ViewKind::Camera, SystemPart::Camera),
            (ViewKind::Remote, SystemPart::OtherComputers),
        ] {
            assert!(about(part).files.contains(&program_of_view(kind).0));
        }
    }

    /// A part that talks to another one says whether it needs it.
    #[test]
    fn each_connection_between_two_parts_is_in_the_table() {
        let remote = CELLS[REMOTE].name;
        let around = AROUND_REMOTE.map(|other| [remote, other]);
        let all = CONNECTIONS.iter().map(|it| it.cells).chain(around);
        for [one, other] in all {
            let (Some(a), Some(b)) = (part_of(one), part_of(other)) else {
                continue;
            };
            let knows =
                |a: &evolos_system_parts::About, b| a.needs.contains(b) || a.uses.contains(b);
            let is_known = a.part == b.part || knows(a, &b.part) || knows(b, &a.part);
            assert!(is_known, "{one} and {other}");
        }
    }

    /// Without it, the PC would stop.
    #[test]
    fn nobody_can_remove_what_everybody_needs() {
        for (part, _) in choices() {
            for index in cells_of(part.part) {
                assert!(!CELLS[index].essential && CELLS[index].is_needed(true));
                assert_eq!(first_state(CELLS[index].name), CellState::NotInstalled);
            }
            assert_eq!(cells_of(part.part).count(), part.cells.len());
        }
        assert_eq!(cells_of(SystemPart::Tasks).count(), 0, "not yet");
        for name in ["chat", "sound", "tasks", "usb"] {
            assert_eq!(first_state(name), CellState::Restarting, "{name}");
        }
    }

    #[test]
    fn a_part_starts_and_ends_once() {
        use CellState::{Failed, NotInstalled, NotNeeded, Restarting, Running};
        assert_eq!(step(NotInstalled, false, true), Some(Step::Start));
        assert_eq!(step(NotInstalled, true, true), Some(Step::StartAfterEnd));
        assert_eq!(step(NotInstalled, false, false), None);
        for state in [Running, Restarting, Failed, NotNeeded] {
            assert_eq!(step(state, true, true), None, "it is here already");
            assert_eq!(step(state, true, false), Some(Step::End));
        }
    }
}
