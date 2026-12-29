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
        let step = self.cells[index].health.look(now());
        self.care_for(index, step);
    }

    /// It did not take a message.
    pub fn misses_a_message(&mut self, index: usize) {
        let step = self.cells[index].health.misses_a_message(now());
        self.care_for(index, step);
    }

    fn care_for(&mut self, index: usize, step: Option<Step>) {
        let name = CELLS[index].name;
        match step {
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
        let health = &mut self.cells[index].health;
        if !health.answers(number, now()) {
            return;
        }
        let name = CELLS[index].name;
        if health.has_missed_something() {
            log!("{name} answers again, but missed something, so it starts again");
            self.end_cell(index);
        } else {
            log!("{name} answers again");
            self.set_state(index, CellState::Running);
        }
    }
}
