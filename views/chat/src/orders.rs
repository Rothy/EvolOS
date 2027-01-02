//! Pages, jobs and settings: what a sentence of a person and a call of a model want from the
//! lists in `evolos_actions`. A new entry there needs its texts here.

use alloc::{format, string::String};
use evolos_actions::{Call, Consent, JobId, PageId, job_wish, page_wish};
use evolos_player_view::Wish;
use evolos_setup::{Section, section_of};

use crate::{
    app::{Action, App, View},
    arriving::Act,
    settings::setting_call,
    wish::sentence,
};

pub(crate) struct Texts {
    pub done: &'static str,
    pub question: &'static str,
    /// Under the question.
    pub note: &'static str,
    pub button: &'static str,
}

const fn texts(done: &'static str, question: &'static str, button: &'static str) -> Texts {
    Texts {
        done,
        question,
        note: "",
        button,
    }
}

pub(crate) const fn texts_of(id: JobId) -> Texts {
    match id {
        JobId::PlayMusic => texts("The music goes on.", "Go on with the music?", "Play"),
        JobId::PauseMusic => texts("The music pauses.", "Pause the music?", "Pause"),
        JobId::NextSong => texts("Here is the next song.", "Play the next song?", "Play"),
        JobId::PreviousSong => texts("Here is the song before.", "Play the song before?", "Play"),
        JobId::TestSound => texts("This melody tests the sound.", "Play a melody?", "Play"),
        JobId::CheckClock => texts("Checking the clock.", "Check the clock?", "Check"),
        JobId::FindUpdate => texts(
            "Looking for a new version of EvolOS.",
            "Look for a new version of EvolOS?",
            "Look",
        ),
        JobId::InstallUpdate => Texts {
            note: "EvolOS checks it before it is used. You can go on working while it loads.",
            ..texts(
                "Loading the new version of EvolOS.",
                "Install the new version of EvolOS?",
                "Install",
            )
        },
        JobId::StopUpdate => texts(
            "The new version of EvolOS is not loaded.",
            "Stop loading the new version of EvolOS?",
            "Stop",
        ),
        JobId::LeaveWifi => Texts {
            note: "Without a cable, this PC is offline then.",
            ..texts("Leaving the Wi-Fi.", "Leave the Wi-Fi?", "Leave")
        },
        JobId::GetModel => texts(
            "Here are the models for this PC.",
            "Load a better model?",
            "Load",
        ),
        JobId::StopModel => texts(
            "The model is not loaded.",
            "Stop loading the model?",
            "Stop",
        ),
        JobId::OnlyThisPc => texts(
            "Only the model on this PC answers now.",
            "Let only the model on this PC answer?",
            "Use it",
        ),
        JobId::NewChat => texts("A new chat.", "Start a new chat?", "New chat"),
        JobId::ShowUnit => texts("Here is your unit.", "Open your unit?", "Open"),
        JobId::FindUnits => texts(
            "Looking for units in your network.",
            "Look for units in your network?",
            "Look",
        ),
        JobId::TakeOver => texts(
            "EvolOS asks you before this computer takes over.",
            "Let this computer keep the list of your devices?",
            "Take over",
        ),
        JobId::AutomationHere => texts(
            "Automation comes back to this computer.",
            "Run Automation on this computer again?",
            "Run it here",
        ),
        JobId::LeaveUnit => Texts {
            note: "Your devices stay with the other computers.",
            ..texts("Leaving the unit.", "Leave the unit?", "Leave")
        },
        JobId::EndUnit => Texts {
            note: "Your devices stay on this computer.",
            ..texts("Ending the unit.", "End the unit?", "End it")
        },
        JobId::StopDriver => texts("The workshop stops.", "Stop building this driver?", "Stop"),
        JobId::GoOnDriver => Texts {
            note: "The driver starts by itself after its review.",
            ..texts("The workshop goes on.", "Go on with this driver?", "Go on")
        },
        JobId::DriverAgain => Texts {
            note: "What the AI has built so far is gone.",
            ..texts(
                "The workshop begins again.",
                "Build this driver again from the start?",
                "Start over",
            )
        },
        JobId::StopAnalysis => texts("The AI stops.", "Stop the AI?", "Stop"),
        JobId::GoOnAnalysis => texts(
            "It goes on with your old device.",
            "Go on with your old device?",
            "Go on",
        ),
        JobId::MakeHelper => Texts {
            note: "EvolOS Embedded replaces what is on the board, and that cannot be brought back.",
            ..texts(
                "The board becomes your helper.",
                "Make this board your helper?",
                "Make it my helper",
            )
        },
        JobId::OtherHelper => texts(
            "The other helper is in use now.",
            "Use the other helper?",
            "Use it",
        ),
        JobId::PairUsb => texts(
            "Here you pair the device.",
            "Pair the device at USB?",
            "Pair",
        ),
        JobId::LookAtUsb => Texts {
            note: "This can restart it, so make sure that no machine is working with it.",
            ..texts(
                "EvolOS finds out what the device is.",
                "Find out what the device at USB is?",
                "Find out",
            )
        },
        JobId::ShowDevicesWifi => texts(
            "Here is the Wi-Fi of your devices.",
            "Show the Wi-Fi of your devices?",
            "Show it",
        ),
        JobId::ChangeDevicesWifi => texts(
            "Here you choose the Wi-Fi for all devices.",
            "Choose another Wi-Fi for all devices?",
            "Choose",
        ),
        JobId::GroupWifi => texts(
            "Here you choose the group.",
            "Choose another Wi-Fi for a group of devices?",
            "Choose",
        ),
        JobId::RemoveDevicesWifi => texts(
            "EvolOS asks you before it forgets this Wi-Fi.",
            "Forget which Wi-Fi your devices should use?",
            "Forget it",
        ),
        JobId::MoveDevices => texts(
            "EvolOS asks you before a device moves.",
            "Move your devices to their Wi-Fi?",
            "Move them",
        ),
        JobId::StopMoving => texts(
            "No other device moves to the new Wi-Fi.",
            "Stop moving devices to the new Wi-Fi?",
            "Stop",
        ),
        JobId::TagDevices => texts(
            "Here you write the tags for your devices.",
            "Give all your devices a tag?",
            "Write it",
        ),
        JobId::StopPairing => texts("The pairing has ended.", "Stop pairing the device?", "Stop"),
        JobId::OpenAgain => texts("Opening it again.", "Open it again?", "Open"),
        JobId::CrashChat => Texts {
            note: "Only the chat stops, and EvolOS starts it again.",
            ..texts(
                "The chat crashes.",
                "Crash the chat on purpose?",
                "Crash it",
            )
        },
        JobId::LookForModels => texts(
            "Looking for your models in Microsoft Foundry.",
            "Look again for your models in Microsoft Foundry?",
            "Look",
        ),
        JobId::ForgetAnalysis => Texts {
            note: "Everything about the old one is gone.",
            ..texts(
                "You can begin with another device.",
                "Begin with another device?",
                "Forget it",
            )
        },
    }
}

fn music(id: JobId) -> Option<Wish> {
    match id {
        JobId::PlayMusic => Some(Wish::GoOn),
        JobId::PauseMusic => Some(Wish::Pause),
        JobId::NextSong => Some(Wish::Next),
        JobId::PreviousSong => Some(Wish::Previous),
        _ => None,
    }
}

/// The button that opens the same page, if one does all of it.
const fn button(page: PageId) -> Option<Action> {
    Some(match page {
        PageId::Views => Action::ShowViews,
        PageId::Automation => Action::OpenAutomation,
        PageId::Now => Action::OpenNow,
        PageId::Things => Action::OpenThings,
        PageId::Tasks => Action::OpenTasks,
        PageId::Music => Action::OpenMusic,
        PageId::Upcycling => Action::OpenUpcycling,
        PageId::Keys => Action::OpenKeys,
        _ => return None,
    })
}

impl App {
    /// What a model did, for the chat. If a part of EvolOS is missing for it, the card asks
    /// whether to install it.
    pub(crate) fn told(&self, call: Call, is_named: bool) -> String {
        if let Call::OpenPage(page) = call
            && button(page).is_some_and(|button| !self.has_part_for(button))
        {
            let title = page.page().title;
            return format!("{title} is not on this PC yet. EvolOS can add it.");
        }
        if let Call::Choose(id) = call {
            return self.told_of(id, is_named);
        }
        sentence(call, is_named)
    }

    pub(crate) fn lead_to(&mut self, page: PageId) {
        if let Some(button) = button(page) {
            return self.act(button);
        }
        let section = match page {
            PageId::Cells if self.shown.is_some() => return,
            PageId::Cells => return self.act(Action::ToggleCells),
            PageId::Devices => return self.show_devices(""),
            PageId::Keyboard => Section::Keyboard,
            PageId::Clock => Section::Zone,
            PageId::Models => Section::Model,
            PageId::Network => Section::Network,
            PageId::Hardware => Section::Hardware,
            PageId::Sound => Section::Sound,
            PageId::Sharing => Section::Sharing,
            PageId::Parts => Section::Parts,
            PageId::Disks => Section::Place,
            PageId::Updates => Section::Updates,
            PageId::Power => Section::Power,
            PageId::Views
            | PageId::Automation
            | PageId::Now
            | PageId::Things
            | PageId::Tasks
            | PageId::Music
            | PageId::Upcycling
            | PageId::Keys => return,
        };
        let is_open = self.view == View::Setup && self.setup.section() == section;
        self.open(section);
        // Opening it looks for networks as well.
        if is_open && section == Section::Network {
            self.setup.look_for_wifi();
        }
    }

    /// What will be done for this, or why nothing can be.
    pub(crate) fn can_do(&self, id: JobId) -> Result<JobId, String> {
        if music(id).is_some() && !self.has_part_for(Action::OpenMusic) {
            return Err(
                "Music is not on this PC yet. Write \u{201c}play music\u{201d} to add it.".into(),
            );
        }
        if music(id).is_some() && !self.player.is_open() {
            return Err("Open some music first.".into());
        }
        let button = self.workshop.button_for(id).map(|one| one.map(|_| id));
        let button = button.or_else(|| self.analysis.button_for(id).map(|one| one.map(|_| id)));
        if let Some(can) = button {
            return can;
        }
        match id {
            JobId::StopPairing if !self.arriving.is_busy() => {
                return Err("No device is being paired now.".into());
            }
            JobId::OpenAgain if !self.can_open_again() => {
                return Err("No view on the screen has stopped.".into());
            }
            _ => {}
        }
        self.devices.can_do(id)?;
        self.setup.can_do(id)
    }

    /// Before Setup does its part of it.
    pub(crate) fn begin_job(&mut self, id: JobId) {
        if let Some(section) = section_of(id) {
            self.open(section);
        } else if let Some(wish) = music(id) {
            self.follow_music(&wish);
        } else if id == JobId::NewChat {
            self.act(Action::NewChat);
        } else if id == JobId::StopPairing {
            self.act_on_arrival(Act::Stop);
        } else if id == JobId::OpenAgain {
            self.act(Action::OpenAgain);
        } else if id == JobId::CrashChat {
            self.act(Action::Crash);
        } else if let Some(button) = self.workshop.button_for(id) {
            if let Ok(button) = button {
                self.show(View::Workshop);
                self.change_workshop(button);
            }
        } else if let Some(button) = self.analysis.button_for(id) {
            if let Ok(button) = button {
                self.show(View::Analysis);
                self.change_analysis(button);
            }
        } else if let steps = self.devices.steps_for(id)
            && !steps.is_empty()
        {
            if id != JobId::AutomationHere {
                self.show_devices("");
            }
            self.press_on_devices(steps);
        }
    }

    /// Whether the text wanted something from the lists.
    pub(crate) fn follow_order(&mut self, text: &str) -> bool {
        let job = job_wish(text).map(Call::Do);
        // "Music off" means the song, if there is one, and not the sound of everything.
        let setting = setting_call(text);
        let first = match self.player.is_open() {
            true => job.or(setting),
            false => setting.or(job),
        };
        let Some(call) = first.or_else(|| page_wish(text).map(Call::OpenPage)) else {
            return false;
        };
        self.editor.clear();
        match self.with_value(call) {
            Ok(call) => {
                self.hint = None;
                self.request(call, true);
                // The page or the card says it.
                let opens = [
                    JobId::NewChat,
                    JobId::ShowUnit,
                    JobId::FindUnits,
                    JobId::TakeOver,
                    JobId::PairUsb,
                    JobId::ShowDevicesWifi,
                    JobId::ChangeDevicesWifi,
                    JobId::GroupWifi,
                    JobId::RemoveDevicesWifi,
                    JobId::MoveDevices,
                    JobId::TagDevices,
                ];
                let opens = opens.map(Call::Do).contains(&call);
                let speaks = !matches!(call, Call::OpenPage(_))
                    && !opens
                    && call.consent() != Consent::Always;
                if speaks && self.hint.is_none() {
                    self.hint = Some((sentence(call, true), false));
                }
            }
            Err(problem) => {
                if let Call::Do(id) = call
                    && let Some(section) = section_of(id)
                {
                    self.open(section);
                } else if let Call::Do(JobId::RemoveDevicesWifi | JobId::MoveDevices) = call {
                    // The page has what to choose from.
                    self.begin_job(JobId::ShowDevicesWifi);
                } else if call == Call::Do(JobId::TakeOver) {
                    // The list shows who keeps it.
                    self.show_devices("");
                }
                self.hint = Some((problem, true));
            }
        }
        true
    }
}

#[cfg(test)]
mod tests;
