//! Asks the display and the chat whether they still work, and starts one that
//! hangs again.

use evolos_cell::{log, now};
use evolos_manager::{health::Step, manifest::CELLS};
use evolos_protocol::{CellState, FromManager};

use crate::Manager;

impl Manager {
    /// Without the display and the chat, nobody can use the PC, so they have to
    /// answer now and then.
    pub fn check_health(&mut self, index: usize) {
        if self.cells[index].handle.is_none() || self.switching_off.is_some() {
            return;
        }
        let name = CELLS[index].name;
        match self.cells[index].health.look(now()) {
            Some(Step::Ask(number)) => {
                let _ = self.tell(index, FromManager::Check(number));
            }
            Some(Step::End) => {
                log!("{name} does not answer, so it starts again");
                self.end_cell(index);
            }
            Some(Step::GiveUp) => {
                log!("{name} does not answer again and again, so it stays as it is");
                self.set_state(index, CellState::Failed);
            }
            None => {}
        }
    }

    pub fn answered(&mut self, index: usize, number: u32) {
        if self.cells[index].health.answers(number, now()) {
            log!("{} answers again", CELLS[index].name);
            self.set_state(index, CellState::Running);
        }
    }
}
