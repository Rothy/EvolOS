//! One question for a whole group. A yes on its card counts only for the things that
//! were on it, as they were then, each of them once and for a short time. Everything
//! else that device management asks gets a card of its own.
//! docs/adr/0056-automation-beside-devices.md

use alloc::{string::String, vec::Vec};
use core::time::Duration;
use evolos_device::PublicKey;
use evolos_elements::{
    flow::Flow,
    scene::{Button, Look},
};
use evolos_protocol::{Harm, Question as Wanted, ThingId, owner};
use evolos_setup::key_of;

use super::Facts;
use crate::{
    app::{Action, App, Question},
    view::Scene,
};

/// As long as device management waits for an answer.
const PATIENCE: Duration = Duration::from_secs(60);

/// One thing that can do harm.
#[derive(Debug)]
struct Known {
    device: PublicKey,
    function: String,
    facts: Facts,
}

/// What stands on the card. The group can change behind it, and the card does not.
#[derive(Debug)]
pub(super) struct Card {
    group: u32,
    on: bool,
    /// Everything that is switched, and whether it needs a yes.
    things: Vec<(ThingId, bool)>,
    asked: Vec<Known>,
}

/// What a person agreed to and nobody has asked for yet.
pub(super) struct Agreed {
    on: bool,
    until: Duration,
    left: Vec<Known>,
}

impl App {
    /// A person wants the whole group on or off.
    pub(crate) fn switch_group(&mut self, group: u32, on: bool) {
        if self.question.is_some() {
            return;
        }
        self.end_group();
        let mut asked = Vec::new();
        let mut things = Vec::new();
        for thing in self.automation.outputs_to_switch(group, on) {
            // What device management does not know here gets no yes from this card.
            let known = self.known_as(&thing);
            let is_harmless = known
                .as_ref()
                .is_some_and(|one| one.facts.harm == Harm::Harmless);
            things.push((thing, !is_harmless));
            asked.extend(known.filter(|_| !is_harmless));
        }
        let card = Card {
            group,
            on,
            things,
            asked,
        };
        if card.asked.is_empty() {
            return self.automation.switch_group(group, on, card.things);
        }
        self.asked_by_automation.group = Some(card);
        self.open_card(Question::Group);
    }

    fn known_as(&self, thing: &ThingId) -> Option<Known> {
        let mut all = self.devices.functions();
        let one = all.find(|one| *one.name == *thing.name && owner(&one.device) == thing.owner)?;
        Some(Known {
            device: one.device,
            function: thing.name.clone(),
            facts: self.facts_of(&one.device, &thing.name)?,
        })
    }

    pub(crate) fn agree_to_group(&mut self) {
        self.close_card(Question::Group);
        let Some(card) = self.asked_by_automation.group.take() else {
            return;
        };
        self.asked_by_automation.agreed = Some(Agreed {
            on: card.on,
            until: self.now + PATIENCE,
            left: card.asked,
        });
        self.automation
            .switch_group(card.group, card.on, card.things);
    }

    /// Whether the card of a group already had exactly this. It counts only once.
    pub(super) fn is_agreed(&mut self, question: &Wanted, facts: &Facts) -> bool {
        let now = self.now;
        let agreed = &mut self.asked_by_automation.agreed;
        let Some(group) = agreed.as_mut().filter(|group| now < group.until) else {
            *agreed = None;
            return false;
        };
        let place = group
            .left
            .iter()
            .position(|one| one.device == question.device && one.function == question.function);
        let Some(place) = place else {
            return false;
        };
        let one = group.left.swap_remove(place);
        let is_same_thing =
            question.thing.name == one.function && question.thing.owner == owner(&one.device);
        is_same_thing && group.on == question.on && one.facts == *facts
    }

    /// Nothing more is switched for the group, and its yes is over.
    pub(crate) fn end_group(&mut self) {
        self.asked_by_automation.agreed = None;
        if self.asked_by_automation.group.take().is_some() {
            self.close_card(Question::Group);
        }
        self.automation.stop_group();
    }

    /// The yes ends together with the last wish.
    pub(super) fn follow_group(&mut self) {
        if self.automation.switches_group().is_none() {
            self.asked_by_automation.agreed = None;
        }
    }

    /// Another wish for one of the things takes the yes away from all of them.
    pub(crate) fn wants_alone(&mut self, number: u32) {
        let Some(thing) = self.automation.thing_of(number) else {
            return;
        };
        let agreed = self.asked_by_automation.agreed.as_ref();
        let is_in_group = agreed.is_some_and(|agreed| {
            let mut left = agreed.left.iter();
            left.any(|one| one.function == thing.name && owner(&one.device) == thing.owner)
        });
        if is_in_group {
            self.asked_by_automation.agreed = None;
        }
    }

    pub(super) fn device_of_group_is_gone(&mut self, gone: &PublicKey) {
        let asked = &self.asked_by_automation;
        let of_card = asked.group.iter().flat_map(|card| &card.asked);
        let agreed = asked.agreed.iter().flat_map(|agreed| &agreed.left);
        if of_card.chain(agreed).any(|one| one.device == *gone) {
            self.end_group();
        }
    }

    /// Another list is another question, also for a click that comes late.
    pub(crate) fn key_of_group(&self) -> u64 {
        key_of(&self.asked_by_automation.group)
    }

    pub(crate) fn draw_group_question(&mut self, scene: &mut Scene) {
        let mut scroll = core::mem::take(&mut self.sharing.scroll);
        if let Some(card) = &self.asked_by_automation.group {
            let (title, label) = if card.on {
                ("Switch all of these on?", "Switch all on")
            } else {
                ("Switch all of these off?", "Switch all off")
            };
            let with_harm = |harm: Harm| {
                let these = card.asked.iter().filter(move |one| one.facts.harm == harm);
                these.map(Known::line).collect::<Vec<_>>()
            };
            let lists = [
                ("You said that these can do harm:", with_harm(Harm::Possible)),
                (
                    "You have not said yet whether these can do harm:",
                    with_harm(Harm::Unknown),
                ),
            ];
            let has_harmless = card.things.iter().any(|(_, needs_yes)| !needs_yes);
            let buttons = [
                Button::new(Some(Action::Agree), label, Look::Strong),
                Button::new(Some(Action::Cancel), "Cancel", Look::Outlined),
            ];
            scene.dialog(title, &mut scroll, |scene, at| {
                let mut flow = Flow::new(at);
                for (words, these) in lists.iter().filter(|(_, these)| !these.is_empty()) {
                    let facts = these.iter().map(|(name, about)| (*name, &about[..]));
                    let facts: Vec<_> = facts.collect();
                    flow.add(|at| scene.body(at, words));
                    flow.near(|at| scene.facts(at, &facts));
                }
                if has_harmless {
                    let words = "The harmless ones in this group are switched too.";
                    flow.add(|at| scene.note(at, words));
                }
                flow.add(|at| scene.note(at, "Make sure that nobody is in danger."));
                // Below everything, so the way there leads past the whole list.
                flow.add(|at| scene.buttons(at, &buttons));
                flow.height()
            });
            self.card_is_drawn();
        }
        self.sharing.scroll = scroll;
    }
}

impl Known {
    /// Its name, and where to find it.
    fn line(&self) -> (&str, String) {
        let facts = &self.facts;
        let mut about = facts.device.clone();
        let others = [facts.room.as_deref(), Some(&facts.connected[..])];
        for part in others.into_iter().flatten().filter(|part| !part.is_empty()) {
            about.push_str(", ");
            about.push_str(part);
        }
        (&facts.name, about)
    }
}
