//! What a click or Enter would do here, for somebody who operates this computer from
//! another one. See docs/adr/0073-operate-another-evolos.md

use evolos_elements::paint::Rect;
use evolos_setup::{Marked, key_of};

use crate::{Action, Workshop};

impl Marked for Workshop {
    type Action = Action;

    fn hits(&self) -> &[(Rect, Action)] {
        &self.hits
    }

    fn focus(&self) -> Option<Action> {
        self.focus
    }

    fn about(&self, action: Action) -> u64 {
        match action {
            Action::Close | Action::ChooseModel => 0,
            // All of these are about the open step of the open device.
            Action::Done
            | Action::Replace
            | Action::Keep
            | Action::StartOver
            | Action::Yes
            | Action::Write
            | Action::Send
            | Action::GoOn
            | Action::OpenCamera
            | Action::Works
            | Action::DoesNotWork
            | Action::Stop
            | Action::ShowWork => key_of(&(self.step(), self.device().ids(), self.question_key())),
        }
    }

    fn is_space_a_letter(&self) -> bool {
        matches!(self.focus, None | Some(Action::Write))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::tests::*;
    use evolos_protocol::Step;

    #[test]
    fn a_button_belongs_to_the_step_and_the_device() {
        let stops = [Step::Writing, Step::Reviewing].map(|step| at(step).mark(Action::Stop));
        assert!(stops[0].is_about_another(stops[1]));
        let mut view = at(Step::Writing);
        assert_eq!(view.mark(Action::Stop), stops[0]);
        view.open(device(2));
        let replace = view.mark(Action::Replace);
        view.open(device(3));
        assert!(view.mark(Action::Replace).is_about_another(replace));
    }
}
