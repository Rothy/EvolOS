//! What EvolOS does once, without anything else to say about it. A new one comes into
//! [`JOBS`], and buttons, sentences and models know it.

use alloc::{format, string::String, vec::Vec};

use crate::{Consent, Subject, has_one_of, ordered, says, words};

pub const DO: &str = "do";

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum JobId {
    PlayMusic,
    PauseMusic,
    NextSong,
    PreviousSong,
    TestSound,
    CheckClock,
    FindUpdate,
    InstallUpdate,
    StopUpdate,
    LeaveWifi,
    GetModel,
    StopModel,
    OnlyThisPc,
    NewChat,
    ShowUnit,
    FindUnits,
    TakeOver,
    AutomationHere,
    LeaveUnit,
    EndUnit,
    StopDriver,
    GoOnDriver,
    DriverAgain,
    StopAnalysis,
    GoOnAnalysis,
    MakeHelper,
    OtherHelper,
    ForgetAnalysis,
    LookForModels,
    PairUsb,
    LookAtUsb,
    ShowDevicesWifi,
    ChangeDevicesWifi,
    GroupWifi,
    RemoveDevicesWifi,
    MoveDevices,
    StopMoving,
    TagDevices,
    StopPairing,
    OpenAgain,
    CrashChat,
}

#[derive(Debug)]
pub struct Job {
    pub id: JobId,
    /// In a call.
    pub name: &'static str,
    /// Where a model looks it up. Without one, it knows it from the start.
    pub subject: Option<Subject>,
    /// For a model.
    pub description: &'static str,
    pub consent: Consent,
    /// What is left of "Please play the next song" without the small words.
    phrases: &'static [&'static str],
    /// Who writes about it uses one of these words, or a longer one that begins with it.
    words: &'static [&'static str],
}

const MUSIC: &[&str] = &[
    "music", "song", "track", "musik", "lied", "stück", "play", "spiel",
];
const UPDATE: &[&str] = &[
    "update",
    "version",
    "aktualisier",
    "up-to-date",
    "newest",
    "neueste",
];

const UNIT: &[&str] = &[
    "unit",
    "units",
    "einheit",
    "device",
    "gerät",
    "geräte",
    "automation",
];

const DRIVER: &[&str] = &["driver", "treiber", "workshop", "werkstatt"];

const OLD: &[&str] = &[
    "upcycling",
    "device",
    "gerät",
    "analysis",
    "analyse",
    "photos",
    "fotos",
    "helper",
    "helfer",
];

const GROUPS: &[&str] = &[
    "device", "gerät", "group", "gruppe", "sensor", "lamp", "light", "licht", "wifi", "wi", "wlan",
];

pub static JOBS: [Job; 41] = [
    Job {
        id: JobId::PlayMusic,
        name: "play_music",
        subject: None,
        description: "goes on with the paused song",
        consent: Consent::ForOthers,
        phrases: &[
            "continue music",
            "musik weiter",
            "spiel weiter",
            "musik fortsetzen",
        ],
        words: MUSIC,
    },
    Job {
        id: JobId::PauseMusic,
        name: "pause_music",
        subject: None,
        description: "stops the song until it goes on",
        consent: Consent::ForOthers,
        phrases: &[
            "stop music",
            "music off",
            "turn music off",
            "turn off music",
            "musik aus",
            "mach musik aus",
            "mache musik aus",
            "schalte musik aus",
            "stell musik aus",
            "pause music",
            "stopp musik",
            "stoppe musik",
            "musik stopp",
            "musik stoppen",
            "musik pause",
            "musik pausieren",
            "pausiere musik",
            "halt musik an",
        ],
        words: MUSIC,
    },
    Job {
        id: JobId::NextSong,
        name: "next_song",
        subject: None,
        description: "plays the next song",
        consent: Consent::ForOthers,
        phrases: &[
            "skip song",
            "skip track",
            "nächstes lied",
            "nächster song",
            "nächste lied",
        ],
        words: MUSIC,
    },
    Job {
        id: JobId::PreviousSong,
        name: "previous_song",
        subject: None,
        description: "plays the song before",
        consent: Consent::ForOthers,
        phrases: &[
            "voriges lied",
            "vorheriges lied",
            "letztes lied",
            "vorheriger song",
        ],
        words: MUSIC,
    },
    Job {
        id: JobId::TestSound,
        name: "test_sound",
        subject: None,
        description: "plays a short melody to test the speakers",
        consent: Consent::ForOthers,
        phrases: &[
            "test sound",
            "test speakers",
            "play melody",
            "teste ton",
            "ton testen",
            "teste lautsprecher",
            "lautsprecher testen",
        ],
        words: &[
            "sound",
            "speaker",
            "melody",
            "hear",
            "ton",
            "lautsprecher",
            "melodie",
            "test",
        ],
    },
    Job {
        id: JobId::CheckClock,
        name: "check_clock",
        subject: None,
        description: "gets the right time from the internet",
        consent: Consent::Never,
        phrases: &[
            "check time",
            "check clock",
            "uhr stellen",
            "stell uhr",
            "stelle uhr",
        ],
        words: &["time", "clock", "uhr", "zeit"],
    },
    Job {
        id: JobId::FindUpdate,
        name: "find_update",
        subject: None,
        description: "looks for a new version of EvolOS",
        consent: Consent::ForOthers,
        phrases: &[
            "check updates",
            "check for updates",
            "look for updates",
            "look for new version",
            "find updates",
            "suche updates",
            "suche nach updates",
            "nach updates suchen",
        ],
        words: UPDATE,
    },
    Job {
        id: JobId::InstallUpdate,
        name: "install_update",
        subject: None,
        description: "installs the new version of EvolOS",
        consent: Consent::Always,
        phrases: &[
            "install update",
            "install updates",
            "install new version",
            "update evolos",
            "update yourself",
            "update installieren",
            "installiere update",
            "installiere updates",
            "aktualisiere evolos",
            "aktualisiere dich",
        ],
        words: UPDATE,
    },
    Job {
        id: JobId::StopUpdate,
        name: "stop_update",
        subject: None,
        description: "stops loading the new version of EvolOS",
        consent: Consent::ForOthers,
        phrases: &[
            "stop update",
            "cancel update",
            "update stoppen",
            "update abbrechen",
        ],
        words: UPDATE,
    },
    Job {
        id: JobId::LeaveWifi,
        name: "leave_wifi",
        subject: None,
        description: "disconnects from the Wi-Fi",
        consent: Consent::Always,
        phrases: &[
            "leave wifi",
            "disconnect wifi",
            "disconnect from wifi",
            "trenne wlan",
            "wlan trennen",
            "verlasse wlan",
        ],
        words: &["wifi", "wi", "wlan", "wireless"],
    },
    Job {
        id: JobId::GetModel,
        name: "get_model",
        subject: Some(Subject::Models),
        description: "downloads the AI model that fits this computer best, after the user agreed",
        // Its page asks and says how much has to be loaded.
        consent: Consent::Never,
        phrases: &[
            "get better model",
            "load better model",
            "download better model",
            "lade besseres modell",
            "hol besseres modell",
        ],
        words: &["model", "modell"],
    },
    Job {
        id: JobId::StopModel,
        name: "stop_model",
        subject: Some(Subject::Models),
        description: "stops the download of an AI model",
        consent: Consent::ForOthers,
        phrases: &[
            "stop download",
            "cancel download",
            "download stoppen",
            "download abbrechen",
        ],
        words: &["model", "modell", "download"],
    },
    Job {
        id: JobId::OnlyThisPc,
        name: "only_this_computer",
        subject: Some(Subject::Models),
        description: "lets only the AI model on this computer answer, no other one",
        consent: Consent::ForOthers,
        phrases: &["use only pc", "use only computer", "nur dieser pc"],
        words: &["model", "modell", "ai", "ki"],
    },
    Job {
        id: JobId::NewChat,
        name: "new_chat",
        subject: None,
        description: "starts a new conversation, after the user agreed",
        // It asks by itself if there is something to forget.
        consent: Consent::Never,
        phrases: &[
            "new chat",
            "start new chat",
            "neuer chat",
            "neuen chat",
            "neues gespräch",
        ],
        words: &["chat", "conversation", "gespräch", "unterhaltung"],
    },
    Job {
        id: JobId::ShowUnit,
        name: "show_unit",
        subject: Some(Subject::Unit),
        description: "shows the unit of this computer, or starts one",
        // Its page asks.
        consent: Consent::Never,
        phrases: &[
            "unit",
            "start unit",
            "start new unit",
            "einheit",
            "starte einheit",
            "gründe einheit",
            "einheit gründen",
        ],
        words: UNIT,
    },
    Job {
        id: JobId::FindUnits,
        name: "find_units",
        subject: Some(Subject::Unit),
        description: "looks for units that this computer can join",
        consent: Consent::Never,
        phrases: &[
            "join unit",
            "find units",
            "einheit beitreten",
            "suche einheiten",
        ],
        words: UNIT,
    },
    Job {
        id: JobId::TakeOver,
        name: "take_over_devices",
        subject: Some(Subject::Unit),
        description: "lets this computer keep the list of the devices, after the user agreed",
        consent: Consent::Never,
        phrases: &[
            "take over devices",
            "take over unit",
            "übernimm geräte",
            "geräte übernehmen",
        ],
        words: UNIT,
    },
    Job {
        id: JobId::AutomationHere,
        name: "run_automation_here",
        subject: Some(Subject::Unit),
        description: "brings Automation back from another computer to this one",
        consent: Consent::ForOthers,
        phrases: &["run automation here", "automation hier"],
        words: UNIT,
    },
    Job {
        id: JobId::LeaveUnit,
        name: "leave_unit",
        subject: Some(Subject::Unit),
        description: "takes this computer out of the unit",
        consent: Consent::Always,
        phrases: &["leave unit", "verlasse einheit", "einheit verlassen"],
        words: UNIT,
    },
    Job {
        id: JobId::EndUnit,
        name: "end_unit",
        subject: Some(Subject::Unit),
        description: "ends the unit for all its computers",
        consent: Consent::Always,
        phrases: &["end unit", "beende einheit", "einheit beenden"],
        words: UNIT,
    },
    Job {
        id: JobId::StopDriver,
        name: "stop_building_driver",
        subject: Some(Subject::Drivers),
        description: "stops building the driver that the workshop works on",
        consent: Consent::ForOthers,
        phrases: &[
            "stop building driver",
            "treiberbau stoppen",
            "stoppe treiberbau",
        ],
        words: DRIVER,
    },
    Job {
        id: JobId::GoOnDriver,
        name: "continue_driver",
        subject: Some(Subject::Drivers),
        description: "goes on with the driver that the workshop works on",
        consent: Consent::Always,
        phrases: &[
            "continue driver",
            "continue building driver",
            "treiber weiterbauen",
        ],
        words: DRIVER,
    },
    Job {
        id: JobId::DriverAgain,
        name: "start_driver_over",
        subject: Some(Subject::Drivers),
        description: "begins to build the driver in the workshop again from the start",
        consent: Consent::Always,
        phrases: &["start driver over", "treiber neu bauen"],
        words: DRIVER,
    },
    Job {
        id: JobId::StopAnalysis,
        name: "stop_upcycling",
        subject: Some(Subject::OldDevice),
        description: "stops the AI that looks at the old device",
        consent: Consent::ForOthers,
        phrases: &[
            "stop upcycling",
            "stop analysis",
            "analyse stoppen",
            "stoppe analyse",
        ],
        words: OLD,
    },
    Job {
        id: JobId::GoOnAnalysis,
        name: "continue_upcycling",
        subject: Some(Subject::OldDevice),
        description: "goes on with the old device: tries again, or looks for new photos",
        // No driver starts by this, so what somebody just asked for needs no card. The AI in the
        // cloud works again, as it does for each question.
        consent: Consent::ForOthers,
        phrases: &[
            "continue upcycling",
            "continue analysis",
            "look for new photos",
            "analyse fortsetzen",
            "suche neue fotos",
        ],
        words: OLD,
    },
    Job {
        id: JobId::MakeHelper,
        name: "make_helper",
        subject: Some(Subject::OldDevice),
        description: "makes the board at USB the helper that measures, or updates it",
        consent: Consent::Always,
        phrases: &["make helper", "update helper", "helfer einrichten"],
        words: OLD,
    },
    Job {
        id: JobId::OtherHelper,
        name: "use_other_helper",
        subject: Some(Subject::OldDevice),
        description: "uses the other helper",
        consent: Consent::ForOthers,
        phrases: &["use other helper", "anderen helfer nutzen"],
        words: OLD,
    },
    Job {
        id: JobId::ForgetAnalysis,
        name: "forget_old_device",
        subject: Some(Subject::OldDevice),
        description: "forgets the old device, so that another one can begin",
        consent: Consent::Always,
        phrases: &["forget old device", "altes gerät vergessen"],
        words: OLD,
    },
    Job {
        id: JobId::LookForModels,
        name: "look_for_cloud_models",
        subject: Some(Subject::Models),
        description: "asks Microsoft Foundry again which AI models the user has there",
        consent: Consent::ForOthers,
        phrases: &[
            "look for cloud models",
            "look for foundry models",
            "suche cloud modelle",
        ],
        words: &["model", "models", "modell", "cloud", "foundry"],
    },
    Job {
        id: JobId::PairUsb,
        name: "pair_usb_device",
        subject: Some(Subject::DeviceParts),
        description: "pairs the device at USB, after the user agreed",
        consent: Consent::Never,
        phrases: &["pair device", "pair usb device", "gerät koppeln"],
        words: &["device", "gerät", "usb"],
    },
    Job {
        id: JobId::LookAtUsb,
        name: "look_at_usb_device",
        subject: Some(Subject::DeviceParts),
        description: "finds out what the device at USB is, which can restart it",
        consent: Consent::Always,
        phrases: &[
            "look at usb device",
            "find out usb device",
            "usb gerät erkennen",
        ],
        words: &["device", "gerät", "usb"],
    },
    // The view of the devices asks before anything moves.
    Job {
        id: JobId::ShowDevicesWifi,
        name: "show_devices_wifi",
        subject: Some(Subject::DeviceGroups),
        description: "shows which Wi-Fi the devices use",
        consent: Consent::Never,
        phrases: &["wifi of devices", "devices wifi", "wlan geräte"],
        words: GROUPS,
    },
    Job {
        id: JobId::ChangeDevicesWifi,
        name: "change_devices_wifi",
        subject: Some(Subject::DeviceGroups),
        description: "opens the choice of another Wi-Fi for all devices",
        consent: Consent::Never,
        phrases: &[
            "change wifi of devices",
            "change wifi for devices",
            "anderes wlan für geräte",
        ],
        words: GROUPS,
    },
    Job {
        id: JobId::GroupWifi,
        name: "set_group_wifi",
        subject: Some(Subject::DeviceGroups),
        description: "opens the choice of a group of devices that gets its own Wi-Fi",
        consent: Consent::Never,
        phrases: &[
            "another wifi for group",
            "change wifi of group",
            "anderes wlan für gruppe",
        ],
        words: GROUPS,
    },
    Job {
        id: JobId::RemoveDevicesWifi,
        name: "remove_devices_wifi",
        subject: Some(Subject::DeviceGroups),
        description: "asks whether devices should no longer have a chosen Wi-Fi",
        consent: Consent::Never,
        phrases: &["remove wifi of devices", "remove wifi of group"],
        words: GROUPS,
    },
    Job {
        id: JobId::MoveDevices,
        name: "move_devices",
        subject: Some(Subject::DeviceGroups),
        description: "asks whether the devices that are not in their Wi-Fi should move there",
        consent: Consent::Never,
        phrases: &["move devices", "geräte umziehen"],
        words: GROUPS,
    },
    Job {
        id: JobId::StopMoving,
        name: "stop_moving_devices",
        subject: Some(Subject::DeviceGroups),
        description: "moves no other device to the new Wi-Fi",
        consent: Consent::ForOthers,
        phrases: &["stop moving devices", "umzug geräte stoppen"],
        words: GROUPS,
    },
    Job {
        id: JobId::TagDevices,
        name: "tag_devices",
        subject: Some(Subject::DeviceGroups),
        description: "opens the dialog that gives all devices in the list a tag",
        consent: Consent::Never,
        phrases: &["tag devices", "geräte taggen"],
        words: GROUPS,
    },
    Job {
        id: JobId::StopPairing,
        name: "stop_pairing",
        subject: Some(Subject::DeviceParts),
        description: "ends the pairing that runs now",
        consent: Consent::ForOthers,
        phrases: &["stop pairing", "cancel pairing", "koppeln abbrechen"],
        words: &["pair", "pairing", "koppeln", "kopplung", "device", "gerät"],
    },
    Job {
        id: JobId::OpenAgain,
        name: "open_again",
        subject: Some(Subject::Cells),
        description: "opens the view on the screen again that stopped or did not open",
        consent: Consent::ForOthers,
        // "Open again" would leave only "again", which can mean everything.
        phrases: &["view again", "connect again", "ansicht erneut"],
        words: &[
            "again", "erneut", "nochmal", "wieder", "view", "ansicht", "restart",
        ],
    },
    Job {
        id: JobId::CrashChat,
        name: "crash_chat",
        subject: Some(Subject::Cells),
        description: "crashes the chat on purpose, to show that EvolOS keeps running",
        consent: Consent::Always,
        phrases: &["crash chat", "chat abstürzen lassen"],
        words: &["crash", "abstürz", "absturz"],
    },
];

impl JobId {
    pub fn job(self) -> &'static Job {
        let mut all = JOBS.iter();
        all.find(|one| one.id == self).unwrap_or(&JOBS[0])
    }

    /// Whether the text can be about it. Models sometimes choose something far off.
    pub fn is_meant_in(self, text: &str) -> bool {
        has_one_of(&words(text), self.job().words)
    }
}

pub(crate) fn about(subject: Option<Subject>) -> impl Iterator<Item = &'static Job> {
    JOBS.iter().filter(move |one| one.subject == subject)
}

/// For the enumeration of a tool, of one subject or of none.
pub(crate) fn names(subject: Option<Subject>) -> String {
    let names = about(subject).map(|one| format!("\"{}\"", one.name));
    names.collect::<Vec<_>>().join(", ")
}

pub(crate) fn descriptions(subject: Option<Subject>) -> String {
    let all = about(subject).map(|one| format!("{}: {}", one.name, one.description));
    all.collect::<Vec<_>>().join(". ")
}

pub(crate) fn called(name: &str) -> Option<JobId> {
    let mut all = JOBS.iter();
    Some(all.find(|one| one.name == name)?.id)
}

/// Understands "Please install the update", but no other text about updates.
pub fn job_wish(text: &str) -> Option<JobId> {
    let wanted = ordered(text);
    let mut all = JOBS.iter();
    Some(all.find(|one| says(&wanted, one.phrases))?.id)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Answer, Call, page_wish, read};

    #[test]
    fn every_job_has_its_own_name_and_phrases() {
        for job in &JOBS {
            assert_eq!(job.id.job().name, job.name);
            let answer = format!(
                r#"{{"name": "{DO}", "arguments": {{"what": "{}"}}}}"#,
                job.name
            );
            assert_eq!(read(&answer), Answer::Call(Call::Do(job.id)));
            assert_eq!(Call::Do(job.id).consent(), job.consent);
            for phrase in job.phrases {
                assert_eq!(job_wish(phrase), Some(job.id), "{phrase}");
                assert_eq!(page_wish(phrase), None, "{phrase}");
                let names_it = job.id != JobId::OnlyThisPc;
                assert_eq!(job.id.is_meant_in(phrase), names_it, "{phrase}");
            }
        }
        let answer = r#"{"name": "do", "arguments": {"what": "the_dishes"}}"#;
        assert_eq!(read(answer), Answer::Unusable);
    }

    #[test]
    fn simple_sentences_need_no_model() {
        for (text, job) in [
            ("Nächstes Lied, bitte!", JobId::NextSong),
            ("Halt die Musik an", JobId::PauseMusic),
            ("Install the update now", JobId::InstallUpdate),
            ("Aktualisiere dich bitte", JobId::InstallUpdate),
            ("Check for updates", JobId::FindUpdate),
            ("Disconnect from the Wi-Fi", JobId::LeaveWifi),
            ("Test the speakers", JobId::TestSound),
        ] {
            assert_eq!(job_wish(text), Some(job), "{text}");
        }
        for text in [
            "",
            "Do not install the update",
            "How do I install updates?",
            "What does an update do?",
            "Write about the next song of my band",
        ] {
            assert_eq!(job_wish(text), None, "{text}");
        }
    }
}
