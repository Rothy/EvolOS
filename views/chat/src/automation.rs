//! The list of things that can be switched, and the card on which a person
//! agrees to what can do harm. Only what the person wanted just now gets a
//! card, so no cell can wear anybody out with questions.

#[cfg(test)]
mod alert_tests;
#[cfg(test)]
mod apart_tests;
#[cfg(test)]
mod card_tests;
#[cfg(test)]
mod heap_tests;
#[cfg(test)]
mod tests;

use alloc::{
    string::{String, ToString},
    vec::Vec,
};
use core::time::Duration;
use evolos_automation_view::{Paired, Return, Runs};
use evolos_device::PublicKey;
use evolos_devices_view::manager_name;
use evolos_elements::{
    flow::{Flow, Scroll},
    scene::{Button, Look},
};
use evolos_protocol::{
    AutomationEvent, DevicesEvent, DevicesRequest, Harm, Question as Wanted, Tag,
};

use crate::{
    app::{Action, App, Effect, Question},
    view::Scene,
};

/// A card can appear below a finger that already clicks on something else, or
/// while somebody goes through the list with the keyboard.
const TOO_EARLY: Duration = Duration::from_millis(500);

/// What is asked for Automation. The devices cell knows only one question at a
/// time.
#[derive(Default)]
pub(crate) struct Asked {
    question: Option<(Wanted, Facts)>,
    seen: Seen,
    /// The rooms of the devices, as the devices cell says.
    rooms: Vec<(PublicKey, String)>,
    /// Devices with functions that wait for a person who accepts them.
    unseen: Vec<PublicKey>,
}

/// Whether a person can have seen the card.
#[derive(Clone, Copy, Default)]
enum Seen {
    #[default]
    No,
    /// Its picture is on the way to the screen.
    Drawn,
    Since(Duration),
}

/// What the card says. The list of the devices cannot be asked again while the
/// card is open: it is incomplete whenever a device is sent anew.
struct Facts {
    name: String,
    device: String,
    room: Option<String>,
    connected: String,
    harm: Harm,
}

impl App {
    pub fn automation_connected(&mut self) {
        self.automation.connected();
    }

    pub fn automation_lost(&mut self) {
        self.automation.lost();
    }

    pub fn automation(&mut self, event: AutomationEvent) {
        self.automation.event(event);
    }

    /// What the list says while it is empty depends on it.
    pub(crate) fn paired(&self) -> Paired {
        if self.devices.is_empty() {
            Paired::Nothing
        } else if self.devices.functions().next().is_some() {
            Paired::Accepted
        } else if self.asked_by_automation.unseen.is_empty() {
            Paired::NothingConnected
        } else {
            Paired::NothingAccepted
        }
    }

    /// Which EvolOS runs Automation. The names come from device management.
    pub(crate) fn runs(&self) -> Runs {
        let managers = || {
            self.devices
                .unit()
                .into_iter()
                .flat_map(|unit| &unit.managers)
        };
        let me = managers().find(|one| one.is_me);
        let active = managers().find(|one| one.is_active);
        let runs = managers().find(|one| one.runs_automation);
        let (Some(me), Some(active), Some(runs)) = (me, active, runs) else {
            return Runs::Here;
        };
        if runs.is_active {
            Runs::Here
        } else if runs.is_me {
            let manager = manager_name(active);
            let contact = active.contact;
            Runs::With { manager, contact }
        } else {
            let on = manager_name(runs);
            let back = match (me.is_active, me.can_run_automation) {
                (true, true) => Return::Now,
                (true, false) => Return::NotYet,
                (false, _) => Return::OnActive,
            };
            Runs::Elsewhere { on, back }
        }
    }

    /// The person takes Automation back, which the active manager can do.
    pub(crate) fn run_automation_here(&mut self) {
        self.devices.act(evolos_devices_view::Action::RunHere);
    }

    /// Follows what a card needs to know about the devices.
    pub(crate) fn note_device(&mut self, event: &DevicesEvent) {
        let Asked { rooms, unseen, .. } = &mut self.asked_by_automation;
        match event {
            DevicesEvent::Changed { device, functions } if !functions.is_empty() => {
                unseen.push(*device);
            }
            DevicesEvent::Device(info) => {
                unseen.retain(|key| *key != info.key);
                rooms.retain(|(key, _)| *key != info.key);
                let room = info.tags.iter().find(|tag| is_room(tag));
                rooms.extend(room.map(|tag| (info.key, tag.value.clone())));
            }
            DevicesEvent::Removed(gone) => {
                unseen.retain(|key| key != gone);
                rooms.retain(|(key, _)| key != gone);
                let asked = self.asked_by_automation.question.as_ref();
                if asked.is_some_and(|(question, _)| question.device == *gone) {
                    self.answer_automation(false);
                }
            }
            _ => {}
        }
    }

    /// Automation wants something that can do harm, or no longer.
    pub(crate) fn ask_for_automation(&mut self, question: Option<Wanted>) {
        let old = self.asked_by_automation.question.as_ref();
        if question.is_some() && question.as_ref() == old.map(|(old, _)| old) {
            return;
        }
        self.end_automation_question();
        let Some(question) = question else {
            return;
        };
        match self.facts_of(&question) {
            Some(facts) if self.automation.may_ask(&question.thing, question.on) => {
                self.asked_by_automation.question = Some((question, facts));
            }
            _ => self.tell_devices(question.number, false),
        }
    }

    /// Opens the card as soon as no other one is open.
    pub(crate) fn open_waiting_question(&mut self) {
        if self.asked_by_automation.question.is_none() || self.question.is_some() {
            return;
        }
        self.asked_by_automation.seen = Seen::No;
        self.question = Some(Question::Automation);
        // Whoever presses Enter without reading declines.
        self.focus = Some(Action::Cancel);
        self.pressed = None;
        self.sharing.scroll = Scroll::default();
        self.automation.let_go();
    }

    /// The picture that was drawn last is on the screen.
    pub fn card_is_shown(&mut self) {
        if let Seen::Drawn = self.asked_by_automation.seen {
            self.asked_by_automation.seen = Seen::Since(self.now);
        }
    }

    /// The screen is new, so nothing is on it.
    pub(crate) fn card_is_hidden(&mut self) {
        self.asked_by_automation.seen = Seen::No;
    }

    /// Whether what a person does now cannot have been meant for the card.
    pub(crate) fn is_card_new(&self) -> bool {
        let is_known = match self.asked_by_automation.seen {
            Seen::Since(since) => self.now.saturating_sub(since) >= TOO_EARLY + self.late,
            Seen::No | Seen::Drawn => false,
        };
        self.question == Some(Question::Automation) && !is_known
    }

    pub(crate) fn answer_automation(&mut self, agreed: bool) {
        if let Some(question) = self.take_wanted(agreed) {
            self.tell_devices(question.number, agreed);
        }
    }

    /// Nobody waits for an answer any more.
    pub(crate) fn end_automation_question(&mut self) {
        self.take_wanted(false);
    }

    pub(crate) fn forget_devices_of_questions(&mut self) {
        self.end_automation_question();
        self.asked_by_automation.rooms.clear();
        self.asked_by_automation.unseen.clear();
    }

    fn take_wanted(&mut self, agreed: bool) -> Option<Wanted> {
        let (question, _) = self.asked_by_automation.question.take()?;
        self.automation.end_question(&question.thing, agreed);
        if self.question == Some(Question::Automation) {
            self.question = None;
            self.focus = None;
            self.pressed = None;
        }
        Some(question)
    }

    fn tell_devices(&mut self, number: u32, agreed: bool) {
        let answer = DevicesRequest::Answer { number, agreed };
        self.effects.push(Effect::Devices(answer));
    }

    /// Names everything as the devices cell knows it, never as Automation does.
    fn facts_of(&self, question: &Wanted) -> Option<Facts> {
        let mut all = self.devices.functions();
        let known =
            all.find(|one| one.device == question.device && one.name == question.function)?;
        let mut rooms = self.asked_by_automation.rooms.iter();
        let room = rooms.find(|(key, _)| *key == question.device);
        Some(Facts {
            name: known.name.into(),
            device: known.device_name.into(),
            room: room.map(|(_, room)| room.clone()),
            connected: known.said.about.to_string(),
            harm: known.said.harm,
        })
    }

    pub(crate) fn draw_automation_question(&mut self, scene: &mut Scene) {
        let mut scroll = core::mem::take(&mut self.sharing.scroll);
        if let Some((question, known)) = &self.asked_by_automation.question {
            let mut facts = Vec::from([("Name", &known.name[..]), ("Device", &known.device)]);
            facts.extend(known.room.as_ref().map(|room| ("Room", &room[..])));
            let about = &known.connected[..];
            facts.extend((!about.is_empty()).then_some(("Connected", about)));
            let (title, label) = if question.on {
                ("Switch this on?", "Switch on")
            } else {
                ("Switch this off?", "Switch off")
            };
            let buttons = [
                Button::new(Some(Action::Agree), label, Look::Strong),
                Button::new(Some(Action::Cancel), "Cancel", Look::Outlined),
            ];
            scene.dialog(title, &mut scroll, |scene, at| {
                let mut flow = Flow::new(at);
                flow.add(|at| scene.facts(at, &facts));
                flow.add(|at| scene.note(at, warning(known.harm)));
                flow.add(|at| scene.buttons(at, &buttons));
                flow.height()
            });
            if let Seen::No = self.asked_by_automation.seen {
                self.asked_by_automation.seen = Seen::Drawn;
            }
        }
        self.sharing.scroll = scroll;
    }
}

fn is_room(tag: &Tag) -> bool {
    let group = tag.group.as_deref();
    group.is_some_and(|group| group.eq_ignore_ascii_case("room"))
}

fn warning(harm: Harm) -> &'static str {
    match harm {
        Harm::Possible => "You said that this can do harm. Make sure that nobody is in danger.",
        Harm::Unknown => {
            "You have not said yet whether this can do harm. Make sure that nobody is in danger."
        }
        Harm::Harmless => "Make sure that nobody is in danger.",
    }
}
