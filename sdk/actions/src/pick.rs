//! What EvolOS does with something that has a name, such as a song. The view that lists such
//! things finds the right one. A new kind comes into [`PICKS`].

use alloc::{format, string::String, vec::Vec};

use crate::{Consent, Subject, words};

pub const CHOOSE: &str = "choose";

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum PickId {
    PlaySong,
    UseModel,
    RemoveModel,
    JoinWifi,
    BuildDriver,
    LoadDriver,
    StartDriver,
    RemoveDriver,
    OpenDevice,
    UpdateDevice,
    RemoveDevice,
    MoveAutomation,
    RenameDevice,
    TagDevice,
    AddConnection,
    ChangeConnection,
    UseOutput,
    MoveDevice,
    RestartCell,
    UpdatesAlone,
    UpdatesAsked,
    UpdatesNever,
    EndUse,
    RepairUse,
    JumpTo,
}

#[derive(Debug)]
pub struct Pick {
    pub id: PickId,
    /// In a call.
    pub name: &'static str,
    /// Where a model looks it up.
    pub subject: Subject,
    /// For a model.
    pub description: &'static str,
    pub consent: Consent,
}

pub static PICKS: [Pick; 25] = [
    Pick {
        id: PickId::PlaySong,
        name: "play_song",
        subject: Subject::Music,
        description: "plays music from a stick, by words of its title or folder",
        consent: Consent::ForOthers,
    },
    // Its name is a time.
    Pick {
        id: PickId::JumpTo,
        name: "jump_to",
        subject: Subject::Music,
        description: "goes to a time in the open song. The name is the time, such as 1:30",
        consent: Consent::ForOthers,
    },
    Pick {
        id: PickId::UseModel,
        name: "use_model",
        subject: Subject::Models,
        description: "lets this AI model answer, and offers to load it if it is missing",
        consent: Consent::ForOthers,
    },
    Pick {
        id: PickId::RemoveModel,
        name: "remove_model",
        subject: Subject::Models,
        description: "removes this AI model",
        consent: Consent::Always,
    },
    Pick {
        id: PickId::JoinWifi,
        name: "join_wifi",
        subject: Subject::Network,
        description: "connects to this Wi-Fi. The user types the password",
        // Without a cable, the PC can be offline afterwards.
        consent: Consent::Always,
    },
    // Setup or the workshop asks before something happens with a driver.
    Pick {
        id: PickId::BuildDriver,
        name: "build_driver",
        subject: Subject::Drivers,
        description: "builds a driver for this device",
        consent: Consent::Never,
    },
    Pick {
        id: PickId::LoadDriver,
        name: "load_driver",
        subject: Subject::Drivers,
        description: "looks for a ready driver for this device",
        consent: Consent::Never,
    },
    Pick {
        id: PickId::StartDriver,
        name: "start_driver",
        subject: Subject::Drivers,
        description: "starts the driver of this device again",
        consent: Consent::ForOthers,
    },
    Pick {
        id: PickId::RemoveDriver,
        name: "remove_driver",
        subject: Subject::Drivers,
        description: "removes the driver of this device",
        consent: Consent::Never,
    },
    Pick {
        id: PickId::OpenDevice,
        name: "open_device",
        subject: Subject::Devices,
        description: "opens the page of a device in the house or another computer with EvolOS",
        consent: Consent::Never,
    },
    Pick {
        id: PickId::UpdateDevice,
        name: "update_device",
        subject: Subject::Devices,
        description: "installs new firmware on a device in the house",
        consent: Consent::Always,
    },
    // The view of the devices asks.
    Pick {
        id: PickId::RemoveDevice,
        name: "remove_device",
        subject: Subject::Devices,
        description: "removes a whole device or computer from the list",
        consent: Consent::Never,
    },
    Pick {
        id: PickId::MoveAutomation,
        name: "run_automation_on",
        subject: Subject::Devices,
        description: "runs Automation on another computer with EvolOS",
        consent: Consent::Never,
    },
    // These open a dialog, and a person fills it in.
    Pick {
        id: PickId::RenameDevice,
        name: "rename_device",
        subject: Subject::Devices,
        description: "changes the name of a device",
        consent: Consent::Never,
    },
    Pick {
        id: PickId::TagDevice,
        name: "tag_device",
        subject: Subject::Devices,
        description: "changes the tags of a device, such as its room",
        consent: Consent::Never,
    },
    Pick {
        id: PickId::AddConnection,
        name: "add_connection",
        subject: Subject::DeviceParts,
        description: "adds a sensor or a switch to a device",
        consent: Consent::Never,
    },
    Pick {
        id: PickId::ChangeConnection,
        name: "change_connection",
        subject: Subject::DeviceParts,
        description: "changes or removes the sensor or switch with this name",
        consent: Consent::Never,
    },
    Pick {
        id: PickId::UseOutput,
        name: "use_output",
        subject: Subject::DeviceParts,
        description: "lets a device use an output of another one",
        consent: Consent::Never,
    },
    Pick {
        id: PickId::MoveDevice,
        name: "change_device_wifi",
        subject: Subject::Devices,
        description: "changes the Wi-Fi of a device",
        consent: Consent::Never,
    },
    Pick {
        id: PickId::RestartCell,
        name: "restart_cell",
        subject: Subject::Cells,
        description: "starts a part of EvolOS again, such as network, model or sound",
        // What it did at that moment is lost.
        consent: Consent::Always,
    },
    Pick {
        id: PickId::UpdatesAlone,
        name: "update_device_by_itself",
        subject: Subject::Devices,
        description: "lets a device get new firmware by itself from now on",
        consent: Consent::Always,
    },
    Pick {
        id: PickId::UpdatesAsked,
        name: "update_device_when_asked",
        subject: Subject::Devices,
        description: "installs new firmware on a device only when the user says so",
        consent: Consent::ForOthers,
    },
    Pick {
        id: PickId::UpdatesNever,
        name: "never_update_device",
        subject: Subject::Devices,
        description: "offers a device no new firmware any more",
        consent: Consent::ForOthers,
    },
    // The view of the devices asks.
    Pick {
        id: PickId::EndUse,
        name: "end_use",
        subject: Subject::DeviceParts,
        description: "ends that a device uses an output of another one",
        consent: Consent::Never,
    },
    Pick {
        id: PickId::RepairUse,
        name: "repair_use",
        subject: Subject::DeviceParts,
        description: "sets that up again after a device lost it",
        consent: Consent::Never,
    },
];

impl PickId {
    pub fn pick(self) -> &'static Pick {
        let mut all = PICKS.iter();
        all.find(|one| one.id == self).unwrap_or(&PICKS[0])
    }
}

/// Whether the user wrote this name. Models make names up.
pub fn is_name_in(name: &str, text: &str) -> bool {
    let (name, text) = (words(name), words(text));
    !name.is_empty() && name.iter().all(|word| text.contains(word))
}

pub(crate) fn about(subject: Option<Subject>) -> impl Iterator<Item = &'static Pick> {
    let is_about = move |one: &&Pick| subject.is_none_or(|subject| one.subject == subject);
    PICKS.iter().filter(is_about)
}

/// For the enumeration of a tool, of one subject or of all.
pub(crate) fn names(subject: Option<Subject>) -> String {
    let names = about(subject).map(|one| format!("\"{}\"", one.name));
    names.collect::<Vec<_>>().join(", ")
}

pub(crate) fn descriptions(subject: Option<Subject>) -> String {
    let all = about(subject).map(|one| format!("{}: {}", one.name, one.description));
    all.collect::<Vec<_>>().join(". ")
}

pub(crate) fn called(name: &str) -> Option<PickId> {
    let mut all = PICKS.iter();
    Some(all.find(|one| one.name == name)?.id)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Answer, Call, argument_name, read};

    #[test]
    fn a_thing_needs_a_kind_and_a_name() {
        for pick in &PICKS {
            assert_eq!(pick.id.pick().name, pick.name);
            let what = pick.name;
            let answer = format!(
                r#"{{"name": "{CHOOSE}", "arguments": {{"what": "{what}", "name": "Blue in Green"}}}}"#
            );
            assert_eq!(read(&answer), Answer::Call(Call::Choose(pick.id)));
            assert_eq!(Call::Choose(pick.id).consent(), pick.consent);
            assert_eq!(argument_name(&answer).as_deref(), Some("Blue in Green"));
            let nameless =
                format!(r#"{{"name": "{CHOOSE}", "arguments": {{"what": "{what}", "name": ""}}}}"#);
            assert_eq!(read(&nameless), Answer::Unusable);
        }
        let other = r#"{"name": "choose", "arguments": {"what": "a_wife", "name": "Ann"}}"#;
        assert_eq!(read(other), Answer::Unusable);
    }

    #[test]
    fn a_made_up_name_is_noticed() {
        assert!(is_name_in("Blue in Green", "play blue in green, please"));
        assert!(!is_name_in("So What", "play something by Miles Davis"));
        assert!(!is_name_in("", "play something"));
    }
}
