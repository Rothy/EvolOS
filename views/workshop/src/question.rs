//! Tells the questions of the workshop apart, for an answer from another computer.
//! See docs/adr/0073-operate-another-evolos.md

use evolos_protocol::{Paper, Step};
use evolos_setup::key_of;

use crate::Workshop;

impl Workshop {
    /// What the view asks now. It is another number as soon as it is about something
    /// else.
    pub fn question_key(&self) -> Option<u64> {
        let step = self.state.step;
        if let Some(new) = &self.waiting {
            return Some(key_of(&(new, step.is_working())));
        }
        // The last one asks nothing, but its page can send words to the model.
        if !self.needs_person() && step != Step::Works {
            return None;
        }
        let papers = [Paper::Question, Paper::Problem].map(|paper| self.paper(paper));
        Some(key_of(&(step, &self.state.device, papers)))
    }
}

#[cfg(test)]
mod tests {
    use crate::tests::*;
    use evolos_protocol::{Paper, Step};
    use std::collections::BTreeSet;

    /// A new step has to get a place here, and then the test below misses it in the list.
    fn after(step: Option<Step>) -> Option<Step> {
        Some(match step {
            None => Step::Empty,
            Some(Step::Empty) => Step::Guessing,
            Some(Step::Guessing) => Step::Question,
            Some(Step::Question) => Step::Impossible,
            Some(Step::Impossible) => Step::Finding,
            Some(Step::Finding) => Step::Loading,
            Some(Step::Loading) => Step::Describing,
            Some(Step::Describing) => Step::Checking,
            Some(Step::Checking) => Step::Writing,
            Some(Step::Writing) => Step::Reviewing,
            Some(Step::Reviewing) => Step::Trying,
            Some(Step::Trying) => Step::Runs,
            Some(Step::Runs) => Step::Stuck,
            Some(Step::Stuck) => Step::Works,
            Some(Step::Works) => return None,
        })
    }

    #[test]
    fn the_list_has_every_step() {
        let mut all = Vec::new();
        while let Some(step) = after(all.last().copied()) {
            all.push(step);
        }
        assert_eq!(all, STEPS);
    }

    #[test]
    fn only_a_page_that_needs_a_person_has_a_question() {
        let mut keys = BTreeSet::new();
        for step in STEPS {
            let view = at(step);
            let has_question = view.needs_person() || step == Step::Works;
            assert_eq!(view.question_key().is_some(), has_question, "{step:?}");
            assert!(!has_question || keys.insert(view.question_key()));
        }
    }

    #[test]
    fn it_is_another_question_about_another_device_or_with_another_text() {
        let mut view = at(Step::Question);
        let first = view.question_key();
        put(&mut view, Paper::Question, "Is it a reader for cards?");
        let second = view.question_key();
        assert_ne!(first, second);
        put(&mut view, Paper::Log, "It reports something.");
        assert_eq!(view.question_key(), second, "a report asks nothing");

        let mut view = at(Step::Writing);
        view.open(device(2));
        let waits = view.question_key();
        assert!(waits.is_some());
        view.open(device(3));
        assert_ne!(view.question_key(), waits);
    }
}
