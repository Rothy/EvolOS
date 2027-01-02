//! What a sentence or the AI wants with the old device. It presses the buttons that the page has
//! at that moment.

use alloc::string::String;
use evolos_actions::JobId;
use evolos_protocol::AnalysisStep as Step;

use crate::{Action, Analysis};

impl Analysis {
    /// The button for this, or why there is none now. `None` if it is about something else.
    pub fn button_for(&self, id: JobId) -> Option<Result<Action, String>> {
        let buttons: &[Action] = match id {
            JobId::StopAnalysis => &[Action::Stop],
            // What the person saw or did, only they can say.
            JobId::GoOnAnalysis => &[
                Action::ChooseModel,
                Action::Begin,
                Action::Again,
                Action::ProbeAgain,
                Action::LookAtSpare,
                Action::Look,
            ],
            JobId::MakeHelper => &[Action::MakeHelper],
            JobId::OtherHelper => &[Action::OtherHelper],
            JobId::ForgetAnalysis => &[Action::Clear],
            _ => return None,
        };
        // Without a device, the page also asks for a model, but there is nothing to go on with.
        let has_device = self.state.step != Step::Empty || !self.wish.is_empty();
        let button = buttons.iter().find(|&&one| has_device && self.offers(one));
        Some(button.copied().ok_or_else(|| self.why_not(id).into()))
    }

    fn why_not(&self, id: JobId) -> &'static str {
        match self.state.step {
            _ if self.has_two() => "Choose under Upcycling first which device you mean.",
            Step::Empty => "There is no old device yet. Write its name under Upcycling.",
            Step::Thinking => "The AI still looks at the old device. Stop it first, or wait.",
            _ => match id {
                JobId::StopAnalysis => "The AI waits for you, so nothing has to stop.",
                JobId::GoOnAnalysis => "It goes on with your answer under Upcycling.",
                JobId::MakeHelper => "No board at USB can become a helper now.",
                JobId::OtherHelper => "There is no other helper to use now.",
                _ => "Choose an AI model under Upcycling first.",
            },
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::tests::{STEPS, at};

    const ALL: [JobId; 5] = [
        JobId::StopAnalysis,
        JobId::GoOnAnalysis,
        JobId::MakeHelper,
        JobId::OtherHelper,
        JobId::ForgetAnalysis,
    ];

    #[test]
    fn a_job_presses_only_a_button_that_is_there() {
        for step in STEPS {
            let view = at(step);
            for id in ALL {
                match view.button_for(id).unwrap() {
                    Ok(button) => assert!(view.offers(button), "{step:?}"),
                    Err(why) => assert!(why.ends_with('.'), "{step:?}"),
                }
            }
        }
        for (step, id, button) in [
            (Step::Thinking, JobId::StopAnalysis, Action::Stop),
            (Step::Photo, JobId::GoOnAnalysis, Action::Look),
            (Step::Failed, JobId::GoOnAnalysis, Action::Again),
            (Step::Photo, JobId::ForgetAnalysis, Action::Clear),
        ] {
            assert_eq!(at(step).button_for(id), Some(Ok(button)));
        }
        assert_eq!(at(Step::Photo).button_for(JobId::NewChat), None);
        let nothing = Analysis::default().button_for(JobId::GoOnAnalysis).unwrap();
        assert!(nothing.unwrap_err().contains("no old device"));
    }

    /// Only the person knows whether it worked, so nobody says it for them.
    #[test]
    fn nobody_answers_for_the_person() {
        for step in [Step::Task, Step::Choice, Step::Question] {
            let why = at(step).button_for(JobId::GoOnAnalysis).unwrap();
            assert!(why.unwrap_err().contains("your answer"));
        }
    }

    #[test]
    fn nothing_happens_while_two_devices_wait() {
        let mut view = at(Step::Photo);
        view.open("My old phone");
        for id in ALL {
            let why = view.button_for(id).unwrap().unwrap_err();
            assert!(why.contains("which device"), "{why}");
        }
    }
}
