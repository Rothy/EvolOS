//! Tells the questions of this view apart, for an answer from another computer.
//! See docs/adr/0073-operate-another-evolos.md

use evolos_protocol::Joining;
use evolos_setup::key_of;

use crate::{Devices, state::Question};

impl Devices {
    /// Which question is open. It is another number as soon as it is about something
    /// else.
    pub fn question_key(&self) -> Option<u64> {
        let question = self.question?;
        let device = self.selected;
        Some(match question {
            Question::Meeting => key_of(&(question, self.joining)),
            Question::Changing => key_of(&(question, self.changing)),
            Question::Switch(place, _) | Question::Function(Some(place)) => {
                let functions = self.current().map(|device| &device.functions);
                let name = functions.and_then(|all| all.get(place));
                key_of(&(question, device, name.map(|one| &one.function.name)))
            }
            Question::EndUse => key_of(&(question, device, self.draft.uses.ending())),
            _ => key_of(&(question, device)),
        })
    }

    /// Whether the open question came by itself, and not because of what the person
    /// did.
    pub fn asks_by_itself(&self) -> bool {
        match self.question {
            Some(Question::Access) => self.access.came_by_itself(),
            Some(Question::Meeting) => matches!(self.joining, Some(Joining::Digits(_))),
            _ => false,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Action, tests::*};
    use evolos_device::PublicKey;
    use evolos_protocol::DevicesEvent;
    use std::{collections::BTreeSet, time::Duration};

    #[test]
    fn each_question_has_its_own_number() {
        let key = |number| PublicKey([number; 32]);
        let mut view = Devices::default();
        assert_eq!(view.question_key(), None);
        let questions = [
            Question::Tags,
            Question::Switch(0, true),
            Question::Switch(0, false),
            Question::Switch(1, true),
            Question::RemoveManager(key(1)),
            Question::RemoveManager(key(2)),
            Question::Manager(key(1)),
            Question::Access,
            Question::Function(None),
            Question::Function(Some(0)),
            Question::Pair(1),
        ];
        let mut keys = BTreeSet::new();
        for question in questions {
            view.question = Some(question);
            let key = view.question_key();
            view.tick(Duration::from_secs(keys.len() as u64));
            assert_eq!(view.question_key(), key, "time is no other question");
            assert!(keys.insert(key), "{question:?}");
        }
        view.question = Some(Question::Remove);
        let nothing = view.question_key();
        view.selected = Some(key(1));
        let first = view.question_key();
        view.selected = Some(key(2));
        assert_eq!(
            BTreeSet::from([nothing, first, view.question_key()]).len(),
            3
        );
    }

    #[test]
    fn other_digits_are_another_question_that_came_by_itself() {
        let mut view = Devices::default();
        let joining = |step| DevicesEvent::Joining(step);
        view.event(joining(Joining::Connecting));
        view.question = Some(Question::Meeting);
        let before = view.question_key();
        assert!(!view.asks_by_itself());
        view.event(joining(Joining::Digits(123_456)));
        let digits = view.question_key();
        assert!(view.asks_by_itself());
        view.event(joining(Joining::Digits(123_457)));
        assert_ne!(view.question_key(), digits);
        assert_ne!(before, digits);
    }

    #[test]
    fn a_switch_of_a_person_does_not_come_by_itself() {
        let mut view = with_heater();
        view.act(Action::Switch(1, true));
        assert!(view.question_key().is_some() && !view.asks_by_itself());
        view.act(Action::Cancel);
        assert_eq!(view.question_key(), None);
    }
}
