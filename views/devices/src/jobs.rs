//! What a sentence or the AI wants with the unit. It does the same as the buttons.

use alloc::{string::String, vec, vec::Vec};
use evolos_actions::JobId;

use crate::{Action, Devices, apart::NOT_HERE};

const NO_UNIT: &str = "This computer is in no unit.";

impl Devices {
    /// Why nothing can be done for this now.
    pub fn can_do(&self, id: JobId) -> Result<(), String> {
        let why = match id {
            JobId::AutomationHere => {
                if self.can_run_here() {
                    return Ok(());
                }
                match self.runs_apart() {
                    None => "Automation does not run on another computer.",
                    Some(_) if self.is_passive() => {
                        "Only the computer that keeps the list can do this."
                    }
                    Some(_) => NOT_HERE,
                }
            }
            JobId::TakeOver | JobId::LeaveUnit | JobId::EndUnit if self.unit().is_none() => NO_UNIT,
            JobId::TakeOver if !self.is_passive() => "This computer keeps the list already.",
            JobId::LeaveUnit if !self.is_passive() => {
                "This computer keeps the list. It can end the unit, or leave it after another \
                 computer took over."
            }
            JobId::EndUnit if self.is_passive() => {
                "Only the computer that keeps the list can end the unit. This one can leave it."
            }
            _ => return Ok(()),
        };
        Err(why.into())
    }

    /// The buttons that do it one after the other, or none if it belongs to somebody else.
    pub fn steps_for(&self, id: JobId) -> Vec<Action> {
        match id {
            JobId::ShowUnit => vec![Action::AskUnit],
            JobId::FindUnits => vec![Action::FindUnits],
            JobId::TakeOver => vec![Action::AskTakeOver],
            JobId::AutomationHere => vec![Action::RunHere],
            JobId::LeaveUnit => vec![Action::AskUnit, Action::LeaveUnit],
            JobId::EndUnit => vec![Action::AskUnit, Action::EndUnit],
            _ => Vec::new(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        state::Question,
        unit_tests::{manager, with_managers},
    };
    use evolos_protocol::DevicesRequest;

    /// This computer and the kitchen.
    fn unit(keeps_list: bool) -> Devices {
        let (mut me, mut kitchen) = (manager(1, "Study"), manager(2, "Kitchen"));
        (me.is_active, kitchen.is_active) = (keeps_list, !keeps_list);
        let mut view = Devices::default();
        view.event(with_managers("Home", vec![me, kitchen]));
        view.take_effects();
        view
    }

    fn does(view: &mut Devices, id: JobId) -> Result<Vec<DevicesRequest>, String> {
        view.can_do(id)?;
        for step in view.steps_for(id) {
            view.act(step);
        }
        Ok(view.take_effects())
    }

    #[test]
    fn only_who_keeps_the_list_ends_the_unit() {
        let (leave, end) = (DevicesRequest::LeaveUnit, DevicesRequest::EndUnit);
        assert!(
            does(&mut unit(true), JobId::EndUnit)
                .unwrap()
                .contains(&end)
        );
        assert!(
            does(&mut unit(false), JobId::LeaveUnit)
                .unwrap()
                .contains(&leave)
        );
        for (mut view, id, part) in [
            (unit(true), JobId::LeaveUnit, "keeps the list"),
            (unit(false), JobId::EndUnit, "can leave it"),
            (Devices::default(), JobId::LeaveUnit, "no unit"),
            (Devices::default(), JobId::EndUnit, "no unit"),
            (Devices::default(), JobId::TakeOver, "no unit"),
            (unit(true), JobId::TakeOver, "already"),
        ] {
            let why = does(&mut view, id).unwrap_err();
            assert!(why.contains(part), "{why}");
        }
    }

    #[test]
    fn a_page_opens_and_a_person_goes_on() {
        for (keeps_list, id, question) in [
            (true, JobId::ShowUnit, Question::Unit),
            (true, JobId::FindUnits, Question::Units),
            (false, JobId::TakeOver, Question::TakeOver),
        ] {
            let mut view = unit(keeps_list);
            let sent = does(&mut view, id).unwrap();
            assert_eq!(view.question, Some(question));
            assert!(!sent.contains(&DevicesRequest::TakeOver));
        }
        let mut alone = Devices::default();
        let sent = does(&mut alone, JobId::FindUnits).unwrap();
        assert!(sent.contains(&DevicesRequest::FindUnits));
    }

    #[test]
    fn automation_comes_back_from_another_computer() {
        let (mut me, mut kitchen) = (manager(1, "Study"), manager(2, "Kitchen"));
        let why = unit(true).can_do(JobId::AutomationHere).unwrap_err();
        assert!(why.contains("does not run on another"), "{why}");
        (me.runs_automation, kitchen.runs_automation) = (false, true);
        for can_run in [false, true] {
            me.can_run_automation = can_run;
            let mut view = Devices::default();
            view.event(with_managers("Home", vec![me.clone(), kitchen.clone()]));
            view.take_effects();
            let back = DevicesRequest::RunAutomation(me.key);
            match does(&mut view, JobId::AutomationHere) {
                Ok(sent) => assert!(can_run && sent.contains(&back)),
                Err(why) => assert!(!can_run && why == NOT_HERE),
            }
        }
    }
}
