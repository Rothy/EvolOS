//! What a click or Enter would do here, and with what, for somebody who operates this
//! computer from another one. See docs/adr/0073-operate-another-evolos.md

use evolos_elements::paint::Rect;
use evolos_setup::{Marked, key_of};

use crate::{Action, Automation};

impl Marked for Automation {
    type Action = Action;

    fn hits(&self) -> &[(Rect, Action)] {
        &self.hits
    }

    fn focus(&self) -> Option<Action> {
        self.focus
    }

    /// The questions here are cards between others, so a new one says nothing about the
    /// buttons of the next card.
    fn about(&self, action: Action) -> u64 {
        match action {
            Action::Switch(number, _) => key_of(&self.things.id_of(number)),
            Action::Choose(number, _)
            | Action::End(number)
            | Action::Quiet(number, _)
            | Action::Change(number)
            | Action::Prove(number) => {
                let use_of = self.sensors.get(number).map(|sensor| sensor.what_for);
                key_of(&(number, use_of, self.sensors.is_changing(number)))
            }
            Action::Net(step) => self.net.about(step),
            Action::Close
            | Action::Search
            | Action::ShowDevices
            | Action::ShowCells
            | Action::RunHere
            | Action::AskToForget(_)
            | Action::Forget => 0,
        }
    }

    fn is_space_a_letter(&self) -> bool {
        matches!(self.focus, None | Some(Action::Search))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        net::Step,
        tests::{
            SIZE,
            cards::{freezer, measuring, sensor},
        },
    };
    use evolos_elements::font::Fonts;
    use evolos_protocol::{AutomationEvent, Use, Watched};

    #[test]
    fn a_card_keeps_its_marks_while_others_come() {
        let mut view = measuring([freezer(3, Watched::Well)]);
        let quiet = Action::Quiet(1, true);
        let first = view.mark(quiet);
        view.event(AutomationEvent::Sensor(sensor(2, "temperature", 21_000)));
        assert_eq!(view.mark(quiet), first);
        view.act(Action::Change(1));
        assert!(view.mark(quiet).is_about_another(first));
        let choose = |number| view.mark(Action::Choose(number, Use::Freezer));
        assert_ne!(choose(1), choose(2));
    }

    /// Its numbers are places in the net, which is built again and again.
    #[test]
    fn a_place_in_the_net_means_what_stands_there() {
        let mut view = measuring([freezer(3, Watched::Well), freezer(5, Watched::Well)]);
        view.act(Action::Net(Step::Open));
        let of_nodes = |view: &mut Automation| {
            view.view(&mut Fonts::new(), SIZE);
            [0, 1, 2, 3].map(|number| view.mark(Action::Net(Step::Select(number))))
        };
        let first = of_nodes(&mut view);
        view.event(AutomationEvent::Sensor(freezer(3, Watched::Well)));
        assert_eq!(of_nodes(&mut view), first);
        view.event(AutomationEvent::SensorGone(freezer(3, Watched::Well).id));
        let next = of_nodes(&mut view);
        let mut both = first.iter().zip(next);
        assert!(both.any(|(old, new)| new.is_about_another(*old)));
    }
}
