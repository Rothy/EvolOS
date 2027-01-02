//! The list of things that can be switched, and the card on which a person
//! agrees to what can do harm. Only what the person wanted just now gets a
//! card, so no cell can wear anybody out with questions.

#[cfg(test)]
pub(crate) mod alert_tests;
#[cfg(test)]
pub(crate) mod apart_tests;
#[cfg(test)]
mod card_tests;
mod group;
#[cfg(test)]
pub(crate) mod group_tests;
#[cfg(test)]
mod heap_tests;
mod meanwhile;
#[cfg(test)]
mod meanwhile_tests;
mod plan;
#[cfg(test)]
mod plan_tests;
mod rooms;
#[cfg(test)]
pub(crate) mod rooms_tests;
#[cfg(test)]
pub(crate) mod tests;

use alloc::{
    string::{String, ToString},
    vec::Vec,
};
use evolos_automation_view::{Paired, Return, Runs};
use evolos_device::PublicKey;
use evolos_devices_view::{Known as Function, manager_name};
use evolos_elements::{
    flow::Flow,
    scene::{Button, Look},
};
use evolos_protocol::{
    AutomationEvent, DevicesEvent, DevicesRequest, Harm, Question as Wanted, Tag,
};

use crate::{
    app::{Action, App, Effect, Question},
    view::Scene,
};
pub(crate) use plan::{NOT_SIMPLE, SAY_MORE, WITHOUT_MODEL};

/// What is asked for Automation. The devices cell knows only one question at a
/// time.
#[derive(Default)]
pub(crate) struct Asked {
    question: Option<(Wanted, Facts)>,
    /// The rooms of the devices, as the devices cell says.
    rooms: Vec<(PublicKey, String)>,
    /// Devices with functions that wait for a person who accepts them.
    unseen: Vec<PublicKey>,
    /// The open card for a whole group.
    group: Option<group::Card>,
    /// What was agreed to on such cards.
    agreed: Vec<group::Agreed>,
    /// What the open card for an order in the chat is about.
    order: Option<group::Known>,
    /// How many functions of the device that arrived last follow it.
    coming: u8,
    talk: plan::Talk,
}

/// What the card says. The list of the devices cannot be asked again while the
/// card is open: it is incomplete whenever a device is sent anew.
#[derive(Debug, PartialEq, Eq)]
struct Facts {
    name: String,
    device: String,
    room: Option<String>,
    connected: String,
    harm: Harm,
}

impl App {
    pub fn automation_connected(&mut self) {
        self.end_all_groups();
        self.automation.connected();
    }

    pub fn automation_lost(&mut self) {
        self.end_all_groups();
        self.automation.lost();
    }

    pub fn automation(&mut self, event: AutomationEvent) {
        if let AutomationEvent::ViewGone(number) = event {
            if self.setup.kiosk() == Some(number) {
                self.end_kiosk();
            }
            self.setup.forget_view(number);
        }
        self.automation.event(event);
        self.end_plan_hint();
        self.follow_groups();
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
        if runs.is_active && runs.is_me {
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
                (false, _) => Return::OnActive {
                    can_change: self.devices.can_change(),
                },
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
                self.device_of_group_is_gone(gone);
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
        match self.facts_of(&question.device, &question.function) {
            Some(facts) if self.automation.may_ask(&question.thing, question.on) => {
                if self.is_agreed(&question, &facts) {
                    self.automation.end_question(&question.thing, true);
                    return self.tell_devices(question.number, true);
                }
                self.asked_by_automation.question = Some((question, facts));
            }
            _ => self.tell_devices(question.number, false),
        }
    }

    pub(crate) fn number_of_automation(&self) -> Option<u32> {
        let (question, _) = self.asked_by_automation.question.as_ref()?;
        Some(question.number)
    }

    pub(crate) fn waits_for_automation(&self) -> bool {
        self.asked_by_automation.question.is_some()
    }

    pub(crate) fn answer_automation(&mut self, agreed: bool) {
        if let Some(question) = self.take_wanted(agreed) {
            self.tell_devices(question.number, agreed);
            if !agreed {
                self.wants_alone(&question.device, &question.function);
            }
        }
    }

    /// Nobody waits for an answer any more.
    pub(crate) fn end_automation_question(&mut self) {
        self.take_wanted(false);
    }

    pub(crate) fn forget_devices_of_questions(&mut self) {
        self.end_automation_question();
        self.end_all_groups();
        self.asked_by_automation.rooms.clear();
        self.asked_by_automation.unseen.clear();
    }

    fn take_wanted(&mut self, agreed: bool) -> Option<Wanted> {
        let (question, _) = self.asked_by_automation.question.take()?;
        self.automation.end_question(&question.thing, agreed);
        self.close_card(Question::Automation);
        Some(question)
    }

    fn tell_devices(&mut self, number: u32, agreed: bool) {
        let answer = DevicesRequest::Answer { number, agreed };
        self.effects.push(Effect::Devices(answer));
    }

    /// Names everything as the devices cell knows it, never as Automation does.
    fn facts_of(&self, device: &PublicKey, function: &str) -> Option<Facts> {
        let mut all = self.devices.functions();
        let known = all.find(|one| one.device == *device && one.name == function)?;
        Some(self.facts_about(&known))
    }

    fn facts_about(&self, known: &Function) -> Facts {
        let mut rooms = self.asked_by_automation.rooms.iter();
        let room = rooms.find(|(key, _)| *key == known.device);
        Facts {
            name: known.name.into(),
            device: known.device_name.into(),
            room: room.map(|(_, room)| room.clone()),
            connected: known.said.about.to_string(),
            harm: known.said.harm,
        }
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
            self.card_is_drawn();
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
