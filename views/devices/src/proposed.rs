//! What somebody said for the dialog that a sentence opened, such as the new name. It stands
//! there already, and the person only has to agree.

use alloc::{string::String, vec::Vec};
use evolos_actions::{Named, is_written_in, the_one};

use crate::{
    Action, Devices, WifiAct,
    called::the_connection,
    setup::{Draft, Sort},
    state::{Device, Known, Question, is_output},
    wifi::Step,
};

impl Devices {
    /// Fills in the open dialog or chooses there. What does not fit changes nothing, so the
    /// person goes on as if nobody had said it. Nothing is saved.
    pub fn propose(&mut self, text: &str) {
        let text = text.trim();
        if text.is_empty() {
            return;
        }
        match self.question {
            Some(Question::Name) => self.draft.name.set(text),
            Some(Question::Network | Question::Wifi(Step::Type)) => self.draft.network.set(text),
            Some(Question::Function(_)) => self.draft.propose(text),
            Some(Question::Use) => self.propose_output(text),
            Some(Question::MoreTags) => self.write_tags(text),
            None if self.edits_tags => self.add_to_tags(text),
            Some(Question::Wifi(Step::Network)) => {
                let all = self.wifi_choices().into_iter().enumerate();
                let all = all.map(|(it, name)| Named {
                    it,
                    shown: name.clone(),
                    name,
                });
                if let Ok((place, _)) = the_one(all, text) {
                    self.act(Action::Wifi(WifiAct::Choose(place)));
                }
            }
            Some(Question::Wifi(Step::Group)) => {
                let all = self.tags_of(Device::has_rule).into_iter();
                let all = all.map(|(it, _)| Named {
                    it,
                    name: self.words.text(it),
                    shown: self.words.text(it),
                });
                if let Ok((label, _)) = the_one(all, text) {
                    self.act(Action::Wifi(WifiAct::Group(label)));
                }
            }
            _ => {}
        }
    }

    /// Chooses the output of the other device, or only the device if the text names no more.
    fn propose_output(&mut self, text: &str) {
        let Some(asks) = self.current().map(|device| device.info.key) else {
            return;
        };
        let others = || self.all.iter().filter(|one| one.info.key != asks);
        let all: Vec<Known> = others()
            .flat_map(Device::known)
            .filter(|one| is_output(one.function))
            .collect();
        if let Ok(one) = the_connection(&all, text) {
            let (key, name) = (one.device, one.name);
            let place = self.device(key).and_then(|device| device.place_of(name));
            self.act(Action::UseDevice(key));
            if let Some(place) = place {
                self.act(Action::UseOutput(place));
            }
            return;
        }
        let mut named = others().filter(|one| is_written_in(&one.info.name, text));
        if let (Some(device), None) = (named.next(), named.next()) {
            self.act(Action::UseDevice(device.info.key));
        }
    }

    /// The device keeps the tags that it has.
    fn add_to_tags(&mut self, text: &str) {
        let old = self.tags.text();
        match old.trim() {
            "" => self.write_tags(text),
            old => self.write_tags(&alloc::format!("{old}, {text}")),
        }
    }
}

impl Draft {
    /// Parts with a comma between them, such as "fan, switch, pin 4", in any order. What can do
    /// harm, only a person says.
    fn propose(&mut self, text: &str) {
        if !self.wires {
            return;
        }
        for part in text.split([',', ';']) {
            let part = self.without_pins(part);
            match part.to_lowercase().as_str() {
                "" => {}
                "switch" | "output" | "schalter" | "ausgang" => self.sort = Sort::Output,
                "contact" | "input" | "sensor" | "kontakt" | "eingang" => self.sort = Sort::Input,
                "i2c" | "i2c bus" | "bus" => self.sort = Sort::Bus,
                _ => self.name.set(&part),
            }
        }
    }

    /// Takes "pin 4" out, and a small word before it.
    fn without_pins(&mut self, part: &str) -> String {
        let mut rest: Vec<&str> = Vec::new();
        let mut words = part.split_whitespace().peekable();
        while let Some(word) = words.next() {
            let number = words.peek().filter(|next| next.parse::<u8>().is_ok());
            let editor = match word.to_lowercase().as_str() {
                "pin" | "gpio" | "sda" => &mut self.pin,
                "clock" | "scl" => &mut self.clock,
                _ => {
                    rest.push(word);
                    continue;
                }
            };
            let Some(number) = number else {
                rest.push(word);
                continue;
            };
            editor.set(number);
            words.next();
            rest.pop_if(|last| ["at", "on", "an"].contains(&last.to_lowercase().as_str()));
        }
        rest.join(" ")
    }
}

#[cfg(test)]
mod tests;
