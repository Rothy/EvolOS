//! What a sentence or the AI wants with the driver in the workshop. It presses the buttons that
//! the page has at that moment.

use alloc::string::String;
use evolos_actions::JobId;
use evolos_protocol::Step;

use crate::{Action, Workshop};

impl Workshop {
    /// The button for this, or why there is none now. `None` if it is about something else.
    pub fn button_for(&self, id: JobId) -> Option<Result<Action, String>> {
        let buttons: &[Action] = match id {
            JobId::StopDriver => &[Action::Stop],
            // Without a strong model, the page asks for one, and goes on with it.
            JobId::GoOnDriver => &[Action::GoOn, Action::ChooseModel],
            JobId::DriverAgain => &[Action::StartOver],
            _ => return None,
        };
        let button = buttons.iter().find(|&&one| self.offers(one));
        Some(button.copied().ok_or_else(|| self.why_not(id).into()))
    }

    fn why_not(&self, id: JobId) -> &'static str {
        match self.state.step {
            _ if self.waiting.is_some() => "Choose in the workshop first which device you mean.",
            Step::Empty => "The workshop builds no driver now.",
            _ if id == JobId::StopDriver => "The workshop waits for you, so nothing has to stop.",
            _ => "This works only after the workshop got stuck with a driver.",
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::tests::{STEPS, at, device};

    #[test]
    fn a_job_presses_only_a_button_that_is_there() {
        for step in STEPS {
            let view = at(step);
            for id in [JobId::StopDriver, JobId::GoOnDriver, JobId::DriverAgain] {
                match view.button_for(id).unwrap() {
                    Ok(button) => assert!(view.offers(button), "{step:?}"),
                    Err(why) => assert!(why.ends_with('.'), "{step:?}"),
                }
            }
        }
        let stuck = at(Step::Stuck);
        assert_eq!(stuck.button_for(JobId::GoOnDriver), Some(Ok(Action::GoOn)));
        let over = Some(Ok(Action::StartOver));
        assert_eq!(stuck.button_for(JobId::DriverAgain), over);
        assert!(matches!(stuck.button_for(JobId::StopDriver), Some(Err(_))));
        let writes = at(Step::Writing);
        assert_eq!(writes.button_for(JobId::StopDriver), Some(Ok(Action::Stop)));
        assert!(matches!(writes.button_for(JobId::GoOnDriver), Some(Err(_))));
        assert_eq!(writes.button_for(JobId::NewChat), None);
    }

    /// Without a model there is nobody to go on with.
    #[test]
    fn who_has_no_model_chooses_one_first() {
        let mut view = at(Step::Stuck);
        view.set_model(String::new());
        let choose = Some(Ok(Action::ChooseModel));
        assert_eq!(view.button_for(JobId::GoOnDriver), choose);
    }

    /// Which device counts is up to the person.
    #[test]
    fn nothing_happens_while_two_devices_wait() {
        let mut view = at(Step::Stuck);
        view.open(device(2));
        for id in [JobId::StopDriver, JobId::GoOnDriver, JobId::DriverAgain] {
            let why = view.button_for(id).unwrap().unwrap_err();
            assert!(why.contains("which device"), "{why}");
        }
    }
}
