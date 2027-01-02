//! What a sentence or the AI wants with the unit. It does the same as the buttons.

use alloc::{string::String, vec, vec::Vec};
use evolos_actions::JobId;

use crate::{Action, Devices, WifiAct, apart::NOT_HERE};

pub(crate) const NO_CHANGE: &str = "This computer cannot change your devices right now.";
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
            JobId::PairUsb | JobId::LookAtUsb => {
                return self.only_port(id == JobId::PairUsb).map(|_| ());
            }
            JobId::TagDevices if !self.may(Action::AskMore) => NO_CHANGE,
            JobId::TagDevices if self.all.is_empty() => "You have no devices yet.",
            JobId::LeaveUnit if !self.is_passive() => {
                "This computer keeps the list. It can end the unit, or leave it after another \
                 computer took over."
            }
            JobId::EndUnit if self.is_passive() => {
                "Only the computer that keeps the list can end the unit. This one can leave it."
            }
            _ => return self.wifi_act(id).map_or(Ok(()), |act| act.map(|_| ())),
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
            JobId::PairUsb => self
                .only_port(true)
                .map(Action::AskPair)
                .into_iter()
                .collect(),
            JobId::LookAtUsb => self
                .only_port(false)
                .map(Action::Look)
                .into_iter()
                .collect(),
            JobId::TagDevices => vec![Action::AskMore],
            _ => match self.wifi_act(id) {
                Some(Ok(act)) => vec![Action::Wifi(WifiAct::Open), Action::Wifi(act)],
                _ => Vec::new(),
            },
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        state::Question,
        tests::{KEY, add},
        unit_tests::{manager, with_managers},
    };
    use evolos_device::Rights;
    use evolos_protocol::{DevicesEvent, DevicesRequest, Plugged, PluggedState};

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
    fn all_devices_get_a_tag_at_once() {
        let mut view = Devices::default();
        let why = does(&mut view, JobId::TagDevices).unwrap_err();
        assert!(why.contains("no devices"), "{why}");
        add(&mut view, KEY, Rights::ALL, &[]);
        view.take_effects();
        assert_eq!(does(&mut view, JobId::TagDevices), Ok(Vec::new()));
        assert_eq!(view.question, Some(Question::MoreTags));
    }

    #[test]
    fn a_device_at_usb_is_meant_only_if_there_is_one() {
        let plug = |view: &mut Devices, port, state| {
            view.event(DevicesEvent::Plugged(Plugged {
                port,
                name: "Board".into(),
                state,
            }));
            view.take_effects();
        };
        let embedded = || PluggedState::Embedded {
            name: "Lamp".into(),
            chip: "ESP32-C3".into(),
            firmware: "0.10.0".into(),
            id: [1; 6],
        };
        let mut view = Devices::default();
        for id in [JobId::PairUsb, JobId::LookAtUsb] {
            assert!(does(&mut view, id).unwrap_err().contains("at USB"));
        }
        plug(&mut view, 1, PluggedState::Waiting);
        plug(&mut view, 2, embedded());
        let look = DevicesRequest::Look { port: 1 };
        assert!(does(&mut view, JobId::LookAtUsb).unwrap().contains(&look));
        does(&mut view, JobId::PairUsb).unwrap();
        assert_eq!(view.question, Some(Question::Pair(2)));
        view.act(Action::Cancel);
        plug(&mut view, 3, embedded());
        let why = does(&mut view, JobId::PairUsb).unwrap_err();
        assert!(why.contains("several"), "{why}");
        assert_eq!(view.question, None);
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
