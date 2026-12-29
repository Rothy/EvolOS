//! The list of tasks. Only a person changes them: no action of the model does.

#[cfg(test)]
mod tests;

use evolos_protocol::TasksEvent;
use evolos_tasks_view::Action as TaskChange;

use crate::app::{Action, App, View};

impl App {
    pub fn tasks_connected(&mut self) {
        self.tasks.connected();
    }

    pub fn tasks_lost(&mut self) {
        self.tasks.lost();
    }

    pub fn task(&mut self, event: TasksEvent) {
        self.tasks.event(event);
    }

    /// Does what the user chose in the list of tasks.
    pub fn change_task(&mut self, change: TaskChange) {
        match change {
            TaskChange::Close => self.lead_back(self.before_tasks),
            TaskChange::ShowCells => self.act(Action::ToggleCells),
            TaskChange::Set(..) => self.tasks.act(change),
        }
    }

    pub(crate) fn is_at_tasks(&self) -> bool {
        self.view == View::Tasks && self.question.is_none()
    }
}
