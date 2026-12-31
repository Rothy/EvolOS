//! Orders for the devices that belong to this EvolOS. The model only makes a
//! wish: what it names has to be in the message of the user and in the list,
//! and the cell `devices` checks the rights.

use alloc::{
    format,
    string::{String, ToString},
    vec::Vec,
};
use evolos_actions::{Call, DeviceFunction, FunctionName, about_devices, is_written_in};
use evolos_devices_view::{Action as Change, Known, explain, keeps_wifi};
use evolos_protocol::{
    DeviceProblem, DevicesEvent, DevicesRequest, FROM_ANOTHER_PC, Harm, PluggedState,
};

use crate::{
    app::{App, Effect, View},
    wish,
};

/// More names cost more than they help.
const MOST_NAMES: usize = 20;

/// An order that has no answer yet.
pub(crate) struct Ordered {
    id: u32,
    function: DeviceFunction,
    /// It measures and changes nothing.
    is_reading: bool,
    /// The answer in the chat that tells the result, and what was asked. An
    /// order that needed no model has its result below the text field.
    message: Option<(usize, String)>,
}

impl Ordered {
    pub fn leave_message(&mut self) {
        self.message = None;
    }
}

impl App {
    pub fn devices_lost(&mut self) {
        self.page_may_close();
        self.devices.lost();
        self.helpers_lost();
        self.forget_devices_of_questions();
        self.forget_arrivals();
        self.forget_remote();
        self.forget_shown();
        self.screens_lost();
        for order in core::mem::take(&mut self.ordered) {
            self.report(&order, explain(&DeviceProblem::Unconfirmed), true);
        }
    }

    pub fn device(&mut self, event: DevicesEvent) {
        if self.note_helper(&event) || self.note_arrival(&event) {
            return;
        }
        self.note_device(&event);
        let (id, result) = match &event {
            DevicesEvent::Question(question) => return self.ask_for_automation(question.clone()),
            DevicesEvent::RemoteQuestion(question) => {
                return self.ask_for_manager(question.clone());
            }
            DevicesEvent::AskState => return self.tell_state_again(),
            DevicesEvent::KeepsWifi(name) => {
                self.hint = Some((keeps_wifi(name), true));
                return;
            }
            DevicesEvent::Update(request) => return self.update_for_manager(*request),
            DevicesEvent::Restart {
                number,
                from,
                seconds,
            } => return self.restart_for_manager(*number, from.clone(), *seconds),
            DevicesEvent::Away { id, state } => return self.screen_news(*id, state.clone()),
            DevicesEvent::State { id, on } => (*id, Ok(*on)),
            DevicesEvent::Failed { id, problem } => (*id, Err(problem.clone())),
            _ => {
                self.notice(&event);
                if let DevicesEvent::Session(session) = &event {
                    self.screen_is_shown(session.clone());
                }
                let has_rules = matches!(event, DevicesEvent::WifiRules { last: true, .. });
                let is_desk = matches!(event, DevicesEvent::Desk(_) | DevicesEvent::Unit(_));
                let whole = self.asked_by_automation.whole_device(&event);
                let groups = self.groups_on_card();
                self.devices.event(event);
                if has_rules {
                    self.note_rules(&groups);
                }
                if is_desk {
                    self.propose_again();
                }
                if let Some(device) = whole {
                    self.close_what_changed(device);
                }
                return;
            }
        };
        if self.devices.event(event) {
            return;
        }
        let Some(place) = self.ordered.iter().position(|one| one.id == id) else {
            return;
        };
        let order = self.ordered.remove(place);
        let is_warning = result.is_err();
        let text = match result {
            Ok(on) => format!("{} is {}.", quoted(&order.function), state(on)),
            Err(problem) => self.devices.explain_order(&problem, order.is_reading),
        };
        self.report(&order, text, is_warning);
    }

    /// Whoever plugs something in should know where to go on.
    fn notice(&mut self, event: &DevicesEvent) {
        let DevicesEvent::Plugged(plugged) = event else {
            return;
        };
        if self.asks_for_usb() || self.arriving.knows(plugged.port) {
            // The page itself says what it is good for.
            return;
        }
        let text = match &plugged.state {
            PluggedState::Embedded { .. } => {
                "EvolOS is looking at the device at USB. If no question comes, write \"show \
                 devices\"."
            }
            PluggedState::Waiting => {
                "Something is connected by USB. Write \"show devices\" to find out what it is."
            }
            _ => return,
        };
        self.hint = Some((text.into(), false));
    }

    fn report(&mut self, order: &Ordered, text: String, is_warning: bool) {
        let last = self.messages.len().checked_sub(1);
        let answer = order.message.as_ref().and_then(|(place, asked)| {
            let message = self.messages.get_mut(*place)?;
            Some((message, asked, Some(*place) == last))
        });
        match answer {
            Some((message, asked, is_last)) => {
                if is_last {
                    self.did = Some(wish::did(asked, &text));
                }
                message.text = text;
                message.page = None;
            }
            None => self.hint = Some((text, is_warning)),
        }
    }

    /// Opens the list, or the page of the device that the text names.
    pub(crate) fn show_devices(&mut self, text: &str) {
        self.show(View::Devices);
        self.devices.act(Change::Back);
        if let Some(key) = self.devices.named_in(text) {
            self.devices.act(Change::Open(key));
        }
    }

    /// Whether the user wants to see the list. Before there is a device, the
    /// same words mean the parts of this PC.
    pub(crate) fn asks_for_devices(&self, text: &str) -> bool {
        let plain = text.trim().trim_end_matches(['.', '!']).to_lowercase();
        let all = ["devices", "show devices", "my devices", "show my devices"];
        self.devices.has_any() && all.contains(&plain.as_str())
    }

    /// Whether the user wants new firmware on one of their devices.
    pub(crate) fn asks_to_update(&self, text: &str) -> bool {
        let plain = text.trim().to_lowercase();
        let begins = ["update ", "install firmware on "];
        begins.iter().any(|begin| plain.starts_with(begin)) && self.devices.named_in(text).is_some()
    }

    /// Whether the user wants to join the unit of another EvolOS.
    pub(crate) fn asks_to_join(&self, text: &str) -> bool {
        let plain = text.trim().trim_end_matches(['.', '!']).to_lowercase();
        ["join a unit", "join unit", "find units"].contains(&plain.as_str())
    }

    pub(crate) fn join_unit(&mut self) {
        self.show(View::Devices);
        self.devices.act(Change::Back);
        self.devices.find_units();
    }

    /// Whether the user wants this EvolOS to become the active manager.
    pub(crate) fn asks_to_lead(&self, text: &str) -> bool {
        let plain = text.trim().trim_end_matches(['.', '!']).to_lowercase();
        ["take over the devices", "take over the unit"].contains(&plain.as_str())
    }

    pub(crate) fn lead_unit(&mut self) {
        self.show(View::Devices);
        self.devices.act(Change::Back);
        self.devices.ask_take_over();
    }

    /// Whether the user wants to start a unit or see it.
    pub(crate) fn asks_for_unit(&self, text: &str) -> bool {
        let plain = text.trim().trim_end_matches(['.', '!']).to_lowercase();
        let all = [
            "start a unit",
            "start a new unit",
            "show unit",
            "show my unit",
        ];
        all.contains(&plain.as_str())
    }

    pub(crate) fn show_unit(&mut self) {
        self.show(View::Devices);
        self.devices.act(Change::Back);
        self.devices.ask_unit();
    }

    /// An order that needs no model, such as "Turn on the garden light".
    pub(crate) fn device_order(&self, text: &str) -> Option<Result<Call, String>> {
        let named = self.named(text);
        let mut names: Vec<&str> = named.iter().map(|one| one.name).collect();
        names.dedup();
        names.extend(named.iter().map(|one| one.device_name));
        let on = evolos_actions::wanted_state(text, &names)?;
        let name = FunctionName::new(named.first()?.name)?;
        let function = DeviceFunction { device: None, name };
        Some(self.with_device(Call::SwitchDevice(function, on), text))
    }

    /// The functions that the text names. "Garden light" does not mean "light".
    fn named(&self, text: &str) -> Vec<Known<'_>> {
        let mut named: Vec<Known> = self.devices.functions().collect();
        named.retain(|one| is_written_in(one.name, text));
        let names: Vec<&str> = named.iter().map(|one| one.name).collect();
        named.retain(|one| {
            let is_longer = |name: &&str| name.len() > one.name.len();
            let mut longer = names.iter().filter(|name| is_longer(name));
            !longer.any(|name| is_written_in(one.name, name))
        });
        named.sort_by_key(|one| one.name.to_lowercase());
        named
    }

    /// Finds the device that is meant. Only what the user wrote counts, not
    /// what a model made of it.
    pub(crate) fn with_device(&self, call: Call, text: &str) -> Result<Call, String> {
        let function = match call {
            Call::ShowDevices if !self.devices.has_any() => return Err(wish::UNUSABLE.into()),
            Call::ShowCamera if !self.has_camera() => return Err(wish::UNUSABLE.into()),
            Call::ReadDevice(function) | Call::SwitchDevice(function, _) => function,
            _ => return Ok(call),
        };
        let mut named = self.named(text);
        let is_same = |one: &str, other: &str| one.to_lowercase() == other.to_lowercase();
        let Some(first) = named.first() else {
            return Err("Please write the name of what you mean, as your devices know it.".into());
        };
        let (first, wanted) = (first.name, function.name.as_str());
        if named.iter().any(|one| is_same(one.name, wanted)) {
            named.retain(|one| is_same(one.name, wanted));
        } else if !named.iter().all(|one| is_same(one.name, first)) {
            return Err("Please name only one thing at a time.".into());
        }
        if named.len() > 1 && named.iter().any(|one| is_written_in(one.device_name, text)) {
            named.retain(|one| is_written_in(one.device_name, text));
        }
        let one = named[0];
        if named.len() > 1 {
            let devices: Vec<&str> = named.iter().map(|one| one.device_name).collect();
            return Err(format!(
                "Several devices have \"{}\": {}. Please write which one.",
                one.name,
                devices.join(", ")
            ));
        }
        let name = FunctionName::new(one.name).ok_or(wish::UNUSABLE)?;
        let function = DeviceFunction {
            device: Some(one.device),
            name,
        };
        Ok(match call {
            Call::SwitchDevice(_, on) => Call::SwitchDevice(function, on),
            _ => Call::ReadDevice(function),
        })
    }

    pub(crate) fn known(&self, function: &DeviceFunction) -> Option<Known<'_>> {
        let mut all = self.devices.functions();
        all.find(|one| Some(one.device) == function.device && one.name == function.name.as_str())
    }

    pub(crate) fn is_harmless(&self, function: &DeviceFunction) -> bool {
        let known = self.known(function);
        known.is_some_and(|one| one.said.harm == Harm::Harmless)
    }

    /// The view has the upper half of the numbers, and the service the upper half of the rest.
    pub(crate) fn next_order(&mut self) -> u32 {
        self.orders = (self.orders + 1) & (FROM_ANOTHER_PC - 1);
        self.orders
    }

    /// With `agreed`, a person has seen exactly this on a card.
    pub(crate) fn order(&mut self, function: DeviceFunction, on: Option<bool>, agreed: bool) {
        let message = self.answers_order.take();
        let Some(device) = function.device else {
            return;
        };
        let id = self.next_order();
        let name = function.name.as_str().to_string();
        let request = match on {
            Some(on) => DevicesRequest::Switch {
                id,
                device,
                function: name,
                on,
                agreed,
            },
            None => DevicesRequest::Read {
                id,
                device,
                function: name,
            },
        };
        self.ordered.push(Ordered {
            id,
            function,
            is_reading: on.is_none(),
            message,
        });
        self.effects.push(Effect::Devices(request));
    }

    /// What the model needs to know about the devices for this question. The
    /// small one on this PC reads it only if the question is about them.
    pub(crate) fn device_facts(&self, question: &str) -> Option<String> {
        if self.devices.is_empty() {
            return None;
        }
        let is_small = self.setup.models.writer.is_none();
        let mut names: Vec<&str> = self.named(question).iter().map(|one| one.name).collect();
        let is_about = !names.is_empty()
            || self.devices.named_in(question).is_some()
            || ["device", "devices", "gerät", "geräte"]
                .iter()
                .any(|word| is_written_in(word, question));
        if is_small && !is_about {
            return None;
        }
        names.dedup();
        let mut more = 0;
        if !is_small {
            let mut others: Vec<&str> = self.devices.functions().map(|one| one.name).collect();
            others.sort_unstable();
            others.dedup();
            others.retain(|name| !names.contains(name));
            names.extend(others);
            more = names.len().saturating_sub(MOST_NAMES);
        }
        names.truncate(MOST_NAMES);
        Some(about_devices(&names, more))
    }
}

pub(crate) fn state(on: bool) -> &'static str {
    if on { "on" } else { "off" }
}

pub(crate) fn quoted(function: &DeviceFunction) -> String {
    format!("\"{}\"", function.name.as_str())
}

#[cfg(test)]
pub(crate) mod tests;
pub(crate) mod wifi;
