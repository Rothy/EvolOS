//! What a click or Enter would do here, for somebody who operates this computer from
//! another one. See docs/adr/0073-operate-another-evolos.md

use evolos_elements::paint::Rect;
use evolos_protocol::AnalysisStep as Step;
use evolos_setup::{Marked, key_of};

use crate::{Action, Analysis};

impl Marked for Analysis {
    type Action = Action;

    fn hits(&self) -> &[(Rect, Action)] {
        &self.hits
    }

    fn focus(&self) -> Option<Action> {
        self.focus
    }

    fn about(&self, action: Action) -> u64 {
        let of_step = || key_of(&(self.step(), self.question_key()));
        match action {
            Action::Close | Action::ChooseModel => 0,
            Action::Choose(place) => {
                let way = self.ways.get(usize::from(place));
                key_of(&(way, of_step()))
            }
            Action::Show(place) => {
                let picture = self.pictures.get(place.into());
                key_of(&(picture.map(|pixels| pixels.change), of_step()))
            }
            // The board at USB can be another one by now, and it loses what is on it.
            Action::MakeHelper | Action::LookAtSpare => key_of(&(self.spare(), of_step())),
            // Something else can be connected by now.
            Action::Take if self.step() == Step::Usb => key_of(&(self.usb.seen(), of_step())),
            Action::Share | Action::WantToShare => {
                key_of(&(self.wants_to_share(), self.sharing.button, of_step()))
            }
            // All of these are about the open step.
            Action::Begin
            | Action::Replace
            | Action::Keep
            | Action::Look
            | Action::CannotShow
            | Action::Done
            | Action::DidNotWork
            | Action::Take
            | Action::HeardNothing
            | Action::CannotReach
            | Action::NoBoard
            | Action::NothingAppears
            | Action::CannotConnect
            | Action::OtherHelper
            | Action::ProbeAgain
            | Action::Again
            | Action::Stop
            | Action::Clear
            | Action::Details => of_step(),
        }
    }

    /// A letter leads to the field below, and a space does not.
    fn is_space_a_letter(&self) -> bool {
        self.focus.is_none()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Spare, tests::*};
    use evolos_protocol::{AnalysisEvent, Effort, Way};

    #[test]
    fn a_way_at_the_same_place_can_be_another_one() {
        let mut view = at(Step::Choice);
        let first = view.mark(Action::Choose(0));
        assert_eq!(view.mark(Action::Choose(0)), first);
        view.event(AnalysisEvent::Said("There is a better one.".into()));
        view.event(AnalysisEvent::Way {
            index: 0,
            way: Way {
                title: "Another way".into(),
                text: String::new(),
                effort: Effort::Evening,
            },
        });
        assert!(view.mark(Action::Choose(0)).is_about_another(first));
    }

    /// The board loses what is on it.
    #[test]
    fn a_board_for_the_helper_is_the_one_that_was_there() {
        let mut view = at(Step::Measure);
        view.set_spare(Some(Spare::Fits(String::new())));
        let empty = view.mark(Action::MakeHelper);
        view.set_spare(Some(Spare::Fits("My lamp".into())));
        assert!(view.mark(Action::MakeHelper).is_about_another(empty));
    }

    /// The AI gets what the person saw.
    #[test]
    fn what_goes_to_the_ai_is_what_was_there() {
        let mut view = at(Step::Photo);
        view.set_hardware(&report(&[]));
        go_to(&mut view, Step::Usb);
        view.set_hardware(&report(&[
            "Other device: Player, 0451:6141, class ff0000, USB 1-2",
        ]));
        let player = view.mark(Action::Take);
        assert_eq!(view.mark(Action::Take), player);
        view.set_hardware(&report(&["Disk: Stick, 0781:5567, class 080650, USB 1-3"]));
        assert!(view.mark(Action::Take).is_about_another(player));
    }

    #[test]
    fn the_same_button_in_another_step_is_another_one() {
        let done = at(Step::Task).mark(Action::Done);
        assert!(at(Step::Measure).mark(Action::Done).is_about_another(done));
    }
}
