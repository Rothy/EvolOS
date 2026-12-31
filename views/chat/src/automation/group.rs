//! One question for a whole group. A yes on its card counts only for the things that
//! were on it, as they were then, each of them once and for a short time. Everything
//! else that device management asks gets a card of its own.
//! docs/adr/0056-automation-beside-devices.md

use alloc::{collections::BTreeMap, string::String, vec::Vec};
use core::time::Duration;
use evolos_device::PublicKey;
use evolos_devices_view::Known as Function;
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

/// One thing that can do harm, as it was when its card opened.
#[derive(Debug)]
pub(super) struct Known {
    pub device: PublicKey,
    pub function: String,
    pub facts: Facts,
}

/// What stands on the card. The group can change behind it, and the card does not.
#[derive(Debug)]
pub(super) struct Card {
    group: u32,
    on: bool,
    /// Everything that is switched, and whether it needs a yes.
    things: Vec<(ThingId, bool)>,
    pub(super) asked: Vec<Known>,
}

/// What a person agreed to on one card.
pub(super) struct Agreed {
    group: u32,
    on: bool,
    until: Duration,
    /// All that stood on the card, also after its turn.
    all: Vec<(PublicKey, String)>,
    /// What nobody has asked for yet.
    left: Vec<Known>,
}

impl Agreed {
    fn has(&self, device: &PublicKey, function: &str) -> bool {
        let mut all = self.all.iter();
        all.any(|(key, name)| key == device && name == function)
    }
}

impl App {
    /// A person wants the whole group on or off.
    pub(crate) fn switch_group(&mut self, group: u32, on: bool) {
        if self.question.is_some() {
            return;
        }
        // The newest wish for a group is the one that counts.
        self.end_group(group);
        let mut asked = Vec::new();
        let mut things = Vec::new();
        let known = self.functions_of_things();
        for thing in self.automation.outputs_to_switch(group, on) {
            // What device management does not know here gets no yes from this card.
            let found = known.get(&(thing.owner, &thing.name[..]));
            let is_harmless = found.is_some_and(|one| one.said.harm == Harm::Harmless);
            asked.extend(found.filter(|_| !is_harmless).map(|one| Known {
                device: one.device,
                function: one.name.into(),
                facts: self.facts_about(one),
            }));
            things.push((thing, !is_harmless));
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

    /// Each function under the name that its thing has at Automation.
    fn functions_of_things(&self) -> BTreeMap<([u8; 16], &str), Function<'_>> {
        let mut last: Option<(PublicKey, [u8; 16])> = None;
        let named = self.devices.functions().map(|one| {
            // Those of one device follow each other, and the hash takes time.
            let known = last.filter(|(key, _)| *key == one.device);
            let (_, owner) = known.unwrap_or_else(|| (one.device, owner(&one.device)));
            last = Some((one.device, owner));
            ((owner, one.name), one)
        });
        named.collect()
    }

    pub(crate) fn agree_to_group(&mut self) {
        self.close_card(Question::Group);
        let Some(card) = self.asked_by_automation.group.take() else {
            return;
        };
        let names = card.asked.iter();
        self.asked_by_automation.agreed.push(Agreed {
            group: card.group,
            on: card.on,
            until: self.now + PATIENCE,
            all: names
                .map(|one| (one.device, one.function.clone()))
                .collect(),
            left: card.asked,
        });
        self.automation
            .switch_group(card.group, card.on, card.things);
    }

    pub(crate) fn cancel_group(&mut self) {
        self.asked_by_automation.group = None;
        self.close_card(Question::Group);
    }

    /// Whether the card of a group already had exactly this. It counts only once.
    pub(super) fn is_agreed(&mut self, question: &Wanted, facts: &Facts) -> bool {
        self.end_old_groups();
        let is_same_thing = question.thing.name == question.function
            && question.thing.owner == owner(&question.device);
        let is_it =
            |one: &Known| one.device == question.device && one.function == question.function;
        let mut is_agreed = false;
        // Taken out of all of them, so that it counts once even if it is in two groups.
        for group in &mut self.asked_by_automation.agreed {
            if let Some(place) = group.left.iter().position(is_it) {
                let one = group.left.swap_remove(place);
                is_agreed |= is_same_thing && group.on == question.on && one.facts == *facts;
            }
        }
        is_agreed
    }

    /// Nothing more is switched for this group, and its yes is over.
    fn end_group(&mut self, group: u32) {
        let agreed = &mut self.asked_by_automation.agreed;
        agreed.retain(|one| one.group != group);
        self.automation.stop_group(group);
    }

    fn end_groups(&mut self, is_over: impl Fn(&Agreed) -> bool) {
        let agreed = self.asked_by_automation.agreed.iter();
        let over: Vec<u32> = agreed
            .filter(|one| is_over(one))
            .map(|one| one.group)
            .collect();
        over.into_iter().for_each(|group| self.end_group(group));
    }

    /// The connection or the conversation is gone.
    pub(crate) fn end_all_groups(&mut self) {
        self.cancel_group();
        self.end_groups(|_| true);
    }

    /// A person agrees to what happens now. If it takes longer, the rest stays as it is,
    /// or one card would follow the other.
    pub(crate) fn end_old_groups(&mut self) {
        let now = self.now;
        self.end_groups(|one| now >= one.until);
    }

    /// When the first yes is over.
    pub(crate) fn rest_of_groups(&self) -> Option<Duration> {
        let agreed = self.asked_by_automation.agreed.iter();
        agreed.map(|one| one.until.saturating_sub(self.now)).min()
    }

    /// The yes ends together with the last wish.
    pub(super) fn follow_groups(&mut self) {
        let automation = &self.automation;
        let agreed = &mut self.asked_by_automation.agreed;
        agreed.retain(|one| automation.is_switching(one.group));
    }

    /// Whoever wants something else for one thing of a card has changed their mind about
    /// it, also if its turn is over.
    pub(crate) fn wants_alone(&mut self, device: &PublicKey, function: &str) {
        self.end_groups(|one| one.has(device, function));
    }

    /// The same, with the number that the thing has in the view of Automation.
    pub(crate) fn wants_thing_alone(&mut self, number: u32) {
        let Some(thing) = self.automation.thing_of(number).cloned() else {
            return;
        };
        self.end_groups(|one| {
            let mut all = one.all.iter();
            all.any(|(key, name)| *name == thing.name && owner(key) == thing.owner)
        });
    }

    pub(super) fn device_of_group_is_gone(&mut self, gone: &PublicKey) {
        let card = self.asked_by_automation.group.as_ref();
        if card.is_some_and(|card| card.asked.iter().any(|one| one.device == *gone)) {
            self.cancel_group();
        }
        self.end_groups(|one| one.all.iter().any(|(key, _)| key == gone));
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
                (
                    "You said that these can do harm:",
                    with_harm(Harm::Possible),
                ),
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
