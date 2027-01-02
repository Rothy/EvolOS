//! What a sentence or the AI wants to happen once in Setup. It does the same as the buttons.

use alloc::string::String;
use evolos_actions::JobId;

use crate::{Action, Section, Setup};
use evolos_protocol::{KeysState, ModelList};

/// Where somebody sees what comes of it.
pub fn section_of(id: JobId) -> Option<Section> {
    match id {
        JobId::TestSound => Some(Section::Sound),
        JobId::CheckClock => Some(Section::Zone),
        JobId::FindUpdate | JobId::InstallUpdate | JobId::StopUpdate => Some(Section::Updates),
        JobId::LeaveWifi => Some(Section::Network),
        JobId::GetModel | JobId::StopModel | JobId::OnlyThisPc | JobId::LookForModels => {
            Some(Section::Model)
        }
        JobId::PlayMusic
        | JobId::PauseMusic
        | JobId::NextSong
        | JobId::PreviousSong
        | JobId::NewChat
        | JobId::ShowUnit
        | JobId::FindUnits
        | JobId::TakeOver
        | JobId::AutomationHere
        | JobId::LeaveUnit
        | JobId::EndUnit
        | JobId::StopDriver
        | JobId::GoOnDriver
        | JobId::DriverAgain
        | JobId::StopAnalysis
        | JobId::GoOnAnalysis
        | JobId::MakeHelper
        | JobId::OtherHelper
        | JobId::ForgetAnalysis
        | JobId::PairUsb
        | JobId::LookAtUsb
        | JobId::ShowDevicesWifi
        | JobId::ChangeDevicesWifi
        | JobId::GroupWifi
        | JobId::RemoveDevicesWifi
        | JobId::MoveDevices
        | JobId::StopMoving
        | JobId::TagDevices
        | JobId::StopPairing
        | JobId::OpenAgain
        | JobId::CrashChat => None,
    }
}

impl Setup {
    /// What will be done for this, or why nothing can be. Who wants to install a version that
    /// nobody has looked for has it looked for first.
    pub fn can_do(&self, id: JobId) -> Result<JobId, String> {
        let is_possible = |is_so: bool, why: &str| match is_so {
            true => Ok(id),
            false => Err(why.into()),
        };
        match id {
            JobId::TestSound => match self.loudness() {
                Some((true, ..)) => Ok(id),
                Some(_) => Err("EvolOS has nothing to play on in this PC.".into()),
                None => Err("The sound of this PC is not ready yet.".into()),
            },
            JobId::CheckClock => is_possible(
                self.clock.can_check(),
                "The clock was just checked. Try again in a minute.",
            ),
            JobId::FindUpdate | JobId::InstallUpdate | JobId::StopUpdate => self.update_job(id),
            JobId::LeaveWifi => {
                let [_, in_use] = self.wifi.names();
                is_possible(in_use.is_some(), "This PC is not connected to a Wi-Fi.")
            }
            JobId::StopModel => is_possible(self.loads_models(), "No model is loading."),
            JobId::LookForModels => is_possible(
                self.can_look(),
                match (self.keys.state, self.keys.list) {
                    (KeysState::Locked, _) => "Open your keys in Setup first, under Model.",
                    (_, ModelList::Looking) => "EvolOS looks for your models already.",
                    _ => "Your keys have none for a project in Microsoft Foundry.",
                },
            ),
            JobId::GetModel
            | JobId::OnlyThisPc
            | JobId::PlayMusic
            | JobId::PauseMusic
            | JobId::NextSong
            | JobId::PreviousSong
            | JobId::NewChat
            | JobId::ShowUnit
            | JobId::FindUnits
            | JobId::TakeOver
            | JobId::AutomationHere
            | JobId::LeaveUnit
            | JobId::EndUnit
            | JobId::StopDriver
            | JobId::GoOnDriver
            | JobId::DriverAgain
            | JobId::StopAnalysis
            | JobId::GoOnAnalysis
            | JobId::MakeHelper
            | JobId::OtherHelper
            | JobId::ForgetAnalysis
            | JobId::PairUsb
            | JobId::LookAtUsb
            | JobId::ShowDevicesWifi
            | JobId::ChangeDevicesWifi
            | JobId::GroupWifi
            | JobId::RemoveDevicesWifi
            | JobId::MoveDevices
            | JobId::StopMoving
            | JobId::TagDevices
            | JobId::StopPairing
            | JobId::OpenAgain
            | JobId::CrashChat => Ok(id),
        }
    }

    pub(crate) fn do_job(&mut self, id: JobId) {
        let Ok(id) = self.can_do(id) else {
            return;
        };
        let action = match id {
            JobId::TestSound => Action::TrySound,
            JobId::CheckClock => Action::CheckTime,
            JobId::FindUpdate => Action::FindUpdate,
            JobId::InstallUpdate => Action::InstallUpdate,
            JobId::StopUpdate => Action::StopUpdate,
            JobId::LeaveWifi => Action::LeaveWifi,
            JobId::StopModel => Action::StopLoading,
            JobId::OnlyThisPc => Action::UseThisPc,
            JobId::LookForModels => Action::LookAgain,
            // It opens a question in its section, and the program opens that first.
            JobId::GetModel => Action::Recommended,
            // They belong to the program around Setup, or to other views.
            JobId::PlayMusic
            | JobId::PauseMusic
            | JobId::NextSong
            | JobId::PreviousSong
            | JobId::NewChat
            | JobId::ShowUnit
            | JobId::FindUnits
            | JobId::TakeOver
            | JobId::AutomationHere
            | JobId::LeaveUnit
            | JobId::EndUnit
            | JobId::StopDriver
            | JobId::GoOnDriver
            | JobId::DriverAgain
            | JobId::StopAnalysis
            | JobId::GoOnAnalysis
            | JobId::MakeHelper
            | JobId::OtherHelper
            | JobId::ForgetAnalysis
            | JobId::PairUsb
            | JobId::LookAtUsb
            | JobId::ShowDevicesWifi
            | JobId::ChangeDevicesWifi
            | JobId::GroupWifi
            | JobId::RemoveDevicesWifi
            | JobId::MoveDevices
            | JobId::StopMoving
            | JobId::TagDevices
            | JobId::StopPairing
            | JobId::OpenAgain
            | JobId::CrashChat => return,
        };
        self.act(action);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Effect, state::tests::Screen, wifi::tests::joined};
    use alloc::vec;
    use evolos_actions::{Call, Change, SettingId, SettingValue};
    use evolos_protocol::{KeysRequest, UpdateMode, UpdateRequest, UpdateState, WifiRequest};

    fn with(state: UpdateState) -> Setup {
        let mut setup = Screen::full().setup;
        setup.updates_connected();
        setup.updates(state);
        setup.take_effects();
        setup
    }

    #[test]
    fn an_update_is_found_before_it_is_installed() {
        let mut setup = with(UpdateState::Newest);
        setup.updates.mode = UpdateMode::Manual;
        assert_eq!(setup.can_do(JobId::InstallUpdate), Ok(JobId::FindUpdate));
        setup.run(Call::Do(JobId::InstallUpdate));
        let ask = |request| vec![Effect::Updates(request)];
        assert_eq!(setup.take_effects(), ask(UpdateRequest::Check));
        setup.updates(UpdateState::Available {
            version: "0.9.0".into(),
            bytes: 1,
        });
        let found = setup.can_do(JobId::FindUpdate).unwrap_err();
        assert_eq!(found, "EvolOS 0.9.0 is here. Write \"install the update\".");
        setup.run(Call::Do(JobId::InstallUpdate));
        assert_eq!(setup.take_effects(), ask(UpdateRequest::Install));
        assert!(setup.can_do(JobId::StopUpdate).is_err());
        setup.updates(UpdateState::NextStart {
            version: "0.9.0".into(),
        });
        let ready = setup.can_do(JobId::InstallUpdate).unwrap_err();
        assert_eq!(ready, "EvolOS 0.9.0 is ready.");
    }

    #[test]
    fn who_wants_no_updates_gets_none_by_a_sentence() {
        let mut setup = with(UpdateState::Unknown);
        let mode = |place| {
            let change = Change::To(SettingValue::Choice(place));
            Call::Set(SettingId::Updates, change)
        };
        setup.run(mode(2));
        assert_eq!(setup.updates.mode, UpdateMode::Automatic);
        setup.run(mode(0));
        assert_eq!(setup.updates.mode, UpdateMode::Off);
        setup.take_effects();
        setup.run(Call::Do(JobId::FindUpdate));
        assert_eq!(setup.take_effects(), []);
        let why = setup.can_do(JobId::InstallUpdate).unwrap_err();
        assert!(why.contains("Updates are off"));
        setup.run(Call::Undo);
        assert_eq!(setup.updates.mode, UpdateMode::Automatic);
        assert!(!setup.can_undo());
        setup.updates(UpdateState::NoKey);
        assert!(setup.now(SettingId::Updates).is_err());
    }

    #[test]
    fn the_cloud_is_asked_again_only_with_a_key() {
        let mut setup = Screen::full().setup;
        for (state, list, why) in [
            (KeysState::Locked, ModelList::None, "Open your keys"),
            (KeysState::Open, ModelList::None, "none for a project"),
            (KeysState::Open, ModelList::Looking, "already"),
        ] {
            (setup.keys.state, setup.keys.list) = (state, list);
            let said = setup.can_do(JobId::LookForModels).unwrap_err();
            assert!(said.contains(why), "{said}");
        }
        setup.keys.list = ModelList::Ready;
        setup.take_effects();
        setup.run(Call::Do(JobId::LookForModels));
        let look = Effect::Keys(KeysRequest::Look);
        assert_eq!(setup.take_effects(), [look]);
    }

    #[test]
    fn only_a_joined_wifi_can_be_left() {
        let mut setup = Screen::full().setup;
        setup.take_effects();
        setup.run(Call::Do(JobId::LeaveWifi));
        assert_eq!(setup.take_effects(), []);
        setup.wifi(joined("Attic"));
        setup.take_effects();
        setup.run(Call::Do(JobId::LeaveWifi));
        assert_eq!(setup.take_effects(), [Effect::Wifi(WifiRequest::Leave)]);
    }
}
