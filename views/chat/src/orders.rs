//! Pages, jobs and settings: what a sentence of a person and a call of a model want from the
//! lists in `evolos_actions`. A new entry there needs its texts here.

use alloc::string::String;
use evolos_actions::{Call, Consent, JobId, PageId, job_wish, page_wish};
use evolos_player_view::Wish;
use evolos_setup::{Section, section_of};

use crate::{
    app::{Action, App, View},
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

impl App {
    pub(crate) fn lead_to(&mut self, page: PageId) {
        let section = match page {
            PageId::Views => return self.act(Action::ShowViews),
            PageId::Cells if self.shown.is_some() => return,
            PageId::Cells => return self.act(Action::ToggleCells),
            PageId::Devices => return self.show_devices(""),
            PageId::Automation => return self.act(Action::OpenAutomation),
            PageId::Things => return self.act(Action::OpenThings),
            PageId::Tasks => return self.act(Action::OpenTasks),
            PageId::Music => return self.open_music(),
            PageId::Upcycling => return self.act(Action::OpenUpcycling),
            PageId::Keys => return self.act(Action::OpenKeys),
            PageId::Keyboard => Section::Keyboard,
            PageId::Clock => Section::Zone,
            PageId::Models => Section::Model,
            PageId::Network => Section::Network,
            PageId::Hardware => Section::Hardware,
            PageId::Sound => Section::Sound,
            PageId::Sharing => Section::Sharing,
            PageId::Disks => Section::Place,
            PageId::Updates => Section::Updates,
            PageId::Power => Section::Power,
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
        if music(id).is_some() && !self.player.is_open() {
            return Err("Open some music first.".into());
        }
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
                let speaks = !matches!(call, Call::OpenPage(_) | Call::Do(JobId::NewChat))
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
                }
                self.hint = Some((problem, true));
            }
        }
        true
    }
}

#[cfg(test)]
mod tests;
