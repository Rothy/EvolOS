//! Tells whether the view asks something, for an answer from another computer.
//! See docs/adr/0073-operate-another-evolos.md

use crate::Automation;

impl Automation {
    /// Which question is open. This view has only one, whether to forget everything.
    pub fn question_key(&self) -> Option<u64> {
        self.is_asked_to_forget.then_some(1)
    }
}

#[cfg(test)]
mod tests {
    use crate::{Action, Automation};

    #[test]
    fn the_question_has_a_number_while_it_is_open() {
        let mut view = Automation::default();
        assert_eq!(view.question_key(), None);
        view.act(Action::AskToForget(true));
        assert!(view.question_key().is_some());
        view.act(Action::AskToForget(false));
        assert_eq!(view.question_key(), None);
    }
}
