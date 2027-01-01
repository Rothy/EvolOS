//! What a sentence or the AI wants with the Wi-Fi of the devices. It presses a button of the
//! page, and only if it is clear which one.

use alloc::{string::String, vec::Vec};
use evolos_actions::JobId;
use evolos_protocol::MAX_WIFI_RULES;

use super::{Act, words};
use crate::{Action, Devices, folders::Label, jobs::NO_CHANGE};

const NO_RULE: &str = "No Wi-Fi is chosen for your devices yet.";
const ONLY_KEEPER: &str = "Only the computer that keeps the list can move devices.";
const SEVERAL: &str = "Your devices have several Wi-Fi networks. Choose one on their page.";

/// The only rule, or why there is none.
fn only(rules: &[Option<Label>], none: &str) -> Result<Option<Label>, String> {
    match rules {
        [one] => Ok(*one),
        [] => Err(none.into()),
        _ => Err(SEVERAL.into()),
    }
}

impl Devices {
    /// The button for this, or why it cannot be pressed now. `None` if it is no button of
    /// this page.
    pub(crate) fn wifi_act(&self, id: JobId) -> Option<Result<Act, String>> {
        let rows = self.rows();
        let is_full = rows.len() >= MAX_WIFI_RULES;
        let act = match id {
            JobId::ShowDevicesWifi => return Some(Ok(Act::Open)),
            JobId::ChangeDevicesWifi if is_full && self.rule_of(None).is_none() => {
                Err(words::FULL.into())
            }
            JobId::ChangeDevicesWifi => Ok(Act::Change(None)),
            JobId::GroupWifi if is_full => Err(words::FULL.into()),
            JobId::GroupWifi => Ok(Act::AskGroup),
            JobId::RemoveDevicesWifi => {
                let all: Vec<_> = rows.iter().map(|row| row.label).collect();
                only(&all, NO_RULE).map(Act::Remove)
            }
            JobId::MoveDevices if !self.keeps_list() => Err(ONLY_KEEPER.into()),
            JobId::MoveDevices => {
                let away = rows.iter().filter(|row| !row.missing().is_empty());
                let all: Vec<_> = away.map(|row| row.label).collect();
                only(&all, words::NOBODY_MOVES).map(Act::Move)
            }
            JobId::StopMoving if self.wifi.runs().is_none() => Err(words::NOBODY_MOVES_YET.into()),
            JobId::StopMoving => Ok(Act::Stop),
            _ => return None,
        };
        if self.wifi.rules.is_none() {
            return Some(Err(words::NOT_READ.into()));
        }
        Some(act.and_then(|act| match self.may(Action::Wifi(act)) {
            true => Ok(act),
            false => Err(NO_CHANGE.into()),
        }))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        state::Question,
        wifi::{
            Step,
            tests::{house, moving, rules},
        },
    };
    use evolos_protocol::{DevicesRequest, MoveStep};

    fn does(view: &mut Devices, id: JobId) -> Result<Vec<DevicesRequest>, String> {
        view.can_do(id)?;
        for step in view.steps_for(id) {
            view.act(step);
        }
        assert!(view.wifi.is_open, "the page is behind the dialog");
        Ok(view.take_effects())
    }

    #[test]
    fn a_sentence_opens_what_a_person_decides() {
        for (id, question) in [
            (JobId::ShowDevicesWifi, None),
            (
                JobId::ChangeDevicesWifi,
                Some(Question::Wifi(Step::Network)),
            ),
            (JobId::GroupWifi, Some(Question::Wifi(Step::Group))),
        ] {
            let mut view = house();
            view.take_effects();
            assert_eq!(does(&mut view, id), Ok(Vec::new()));
            assert_eq!(view.question, question, "{id:?}");
        }
        let mut new = Devices::default();
        assert!(does(&mut new, JobId::ShowDevicesWifi).is_ok());
        let why = does(&mut new, JobId::ChangeDevicesWifi).unwrap_err();
        assert_eq!(why, words::NOT_READ);
    }

    #[test]
    fn only_a_clear_rule_goes() {
        let mut view = house();
        rules(&mut view, &[]);
        let why = does(&mut view, JobId::RemoveDevicesWifi).unwrap_err();
        assert_eq!(why, NO_RULE);
        rules(&mut view, &[("", "Home"), ("Room: Garage", "Garage")]);
        let why = does(&mut view, JobId::RemoveDevicesWifi).unwrap_err();
        assert_eq!(why, SEVERAL);
        rules(&mut view, &[("", "Home")]);
        view.take_effects();
        assert_eq!(does(&mut view, JobId::RemoveDevicesWifi), Ok(Vec::new()));
        assert_eq!(view.question, Some(Question::Wifi(Step::Remove)));
    }

    #[test]
    fn devices_move_and_stop_only_if_there_is_something_to_do() {
        let mut view = house();
        view.take_effects();
        let why = does(&mut view, JobId::StopMoving).unwrap_err();
        assert_eq!(why, words::NOBODY_MOVES_YET);
        // Only the porch is elsewhere.
        assert_eq!(does(&mut view, JobId::MoveDevices), Ok(Vec::new()));
        assert!(matches!(view.question, Some(Question::Wifi(_))));
        moving(&mut view, "Home", 0, 1, MoveStep::Waits);
        let stop = Ok(vec![DevicesRequest::StopMoving]);
        assert_eq!(does(&mut view, JobId::StopMoving), stop);

        rules(&mut view, &[("", "Somewhere"), ("Room: Garage", "Other")]);
        let why = does(&mut view, JobId::MoveDevices).unwrap_err();
        assert_eq!(why, SEVERAL);
    }
}
