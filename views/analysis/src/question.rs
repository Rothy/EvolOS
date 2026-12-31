//! Tells what the view asks apart, for an answer from another computer.
//! See docs/adr/0073-operate-another-evolos.md

use evolos_protocol::AnalysisStep as Step;
use evolos_setup::key_of;

use crate::Analysis;

impl Analysis {
    /// What the view asks now. It is another number as soon as it is about something
    /// else.
    pub fn question_key(&self) -> Option<u64> {
        let (step, name) = (self.state.step, &self.state.name);
        if self.has_two() {
            return Some(key_of(&(step, name, &self.wish)));
        }
        match step {
            Step::Thinking => None,
            Step::Empty if self.wish.is_empty() => None,
            Step::Empty => Some(key_of(&(step, &self.wish))),
            _ => Some(key_of(&(step, name, &self.task, &self.ways))),
        }
    }
}

#[cfg(test)]
mod tests {
    use crate::tests::*;
    use evolos_protocol::{AnalysisEvent, AnalysisStep as Step};
    use std::collections::BTreeSet;

    /// A new step has to get a place here, and then the test below misses it in the list.
    fn after(step: Option<Step>) -> Option<Step> {
        Some(match step {
            None => Step::Empty,
            Some(Step::Empty) => Step::Thinking,
            Some(Step::Thinking) => Step::Photo,
            Some(Step::Photo) => Step::Choice,
            Some(Step::Choice) => Step::Task,
            Some(Step::Task) => Step::End,
            Some(Step::End) => Step::Failed,
            Some(Step::Failed) => Step::Question,
            Some(Step::Question) => Step::Measure,
            Some(Step::Measure) => Step::Listen,
            Some(Step::Listen) => Step::Usb,
            Some(Step::Usb) => return None,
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
    fn each_step_that_waits_for_the_person_is_another_question() {
        let mut keys = BTreeSet::new();
        for step in STEPS {
            let key = at(step).question_key();
            let waits = !matches!(step, Step::Empty | Step::Thinking);
            assert_eq!(key.is_some(), waits, "{step:?}");
            assert!(!waits || keys.insert(key));
        }
    }

    #[test]
    fn another_task_or_another_device_is_another_question() {
        let mut view = at(Step::Task);
        let first = view.question_key();
        view.event(AnalysisEvent::Notes {
            text: "Chip X2".into(),
            first: false,
        });
        assert_eq!(view.question_key(), first, "a note asks nothing");
        view.event(AnalysisEvent::Task("Open the lid.".into()));
        let second = view.question_key();
        assert_ne!(first, second);
        view.open("Old radio");
        let two = view.question_key();
        assert!(two.is_some() && two != second);
        let mut view = at(Step::Empty);
        view.open("Old radio");
        assert!(view.question_key().is_some());
    }
}
