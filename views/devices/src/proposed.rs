//! What somebody said for the dialog that a sentence opened, such as the new name. It stands
//! there already, and the person only has to agree.

use evolos_actions::{Named, the_one};

use crate::{
    Action, Devices, WifiAct,
    state::{Device, Question},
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

    /// The device keeps the tags that it has.
    fn add_to_tags(&mut self, text: &str) {
        let old = self.tags.text();
        match old.trim() {
            "" => self.write_tags(text),
            old => self.write_tags(&alloc::format!("{old}, {text}")),
        }
    }
}

#[cfg(test)]
mod tests;
