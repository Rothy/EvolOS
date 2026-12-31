//! Somebody can change a device on another computer while a card here asks about it. A yes
//! would then count for something that nobody has read, so the card closes.

use evolos_actions::{Call, DeviceFunction};
use evolos_device::PublicKey;
use evolos_devices_view::explain;
use evolos_protocol::{DeviceProblem, DevicesEvent};

use super::{Asked, Facts, group::Known};
use crate::app::{App, Question};

impl Asked {
    /// The device that is whole with this event. Its functions follow it one by one, and
    /// before the last one nobody knows whether something is missing.
    pub fn whole_device(&mut self, event: &DevicesEvent) -> Option<PublicKey> {
        let (device, arrived) = match event {
            DevicesEvent::Device(info) => {
                self.coming = info.functions;
                (info.key, 0)
            }
            DevicesEvent::Function { device, index, .. } => (*device, index.saturating_add(1)),
            _ => return None,
        };
        (arrived == self.coming).then_some(device)
    }
}

impl App {
    /// Remembers what the card for an order in the chat says.
    pub(crate) fn note_order(&mut self, call: Call) {
        let known = match &call {
            Call::SwitchDevice(function, _) => self.known(function),
            _ => None,
        };
        self.asked_by_automation.order = known.map(|known| Known {
            device: known.device,
            function: known.name.into(),
            facts: self.facts_about(&known),
        });
    }

    /// The device, and what is connected to it.
    pub(crate) fn facts_of_order(&self, function: &DeviceFunction) -> Option<(&str, &str)> {
        let order = self.asked_by_automation.order.as_ref();
        let order = order.filter(|one| Some(one.device) == function.device)?;
        Some((&order.facts.device, &order.facts.connected))
    }

    /// Closes each card that says something else about this device than the list now.
    pub(crate) fn close_what_changed(&mut self, device: PublicKey) {
        let is_other = |of: &PublicKey, function: &str, facts: &Facts| {
            *of == device && self.facts_of(of, function).as_ref() != Some(facts)
        };
        let is_known_other = |one: &Known| is_other(&one.device, &one.function, &one.facts);
        let asked = &self.asked_by_automation;
        let question = asked.question.as_ref();
        let of_automation =
            question.is_some_and(|(one, facts)| is_other(&one.device, &one.function, facts));
        let group = asked.group.as_ref();
        let of_group = group.is_some_and(|card| card.asked.iter().any(is_known_other));
        let is_order = matches!(self.question, Some(Question::Call(Call::SwitchDevice(..))));
        let of_order = is_order && asked.order.as_ref().is_some_and(is_known_other);
        if of_automation {
            self.answer_automation(false);
        }
        if of_group {
            self.cancel_group();
        }
        if of_order && let Some(question) = self.question {
            self.close_card(question);
        }
        if of_automation || of_group || of_order {
            self.hint = Some((explain(&DeviceProblem::ChangedMeanwhile), true));
        }
    }
}
