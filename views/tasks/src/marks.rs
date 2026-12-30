//! What a click or Enter would do here, for somebody who operates this computer from
//! another one. See docs/adr/0073-operate-another-evolos.md

use evolos_elements::paint::Rect;
use evolos_setup::Marked;

use crate::{Action, Tasks};

impl Marked for Tasks {
    type Action = Action;

    fn hits(&self) -> &[(Rect, Action)] {
        &self.hits
    }

    fn focus(&self) -> Option<Action> {
        self.focus
    }

    fn about(&self, action: Action) -> u64 {
        match action {
            // A task keeps its number.
            Action::Set(..) | Action::Close | Action::ShowCells => 0,
        }
    }

    fn is_space_a_letter(&self) -> bool {
        self.focus.is_none()
    }
}
