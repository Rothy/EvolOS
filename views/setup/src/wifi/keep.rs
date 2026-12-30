//! A password that a person typed goes into the file with the keys. If that is
//! locked, or if there is none, this asks for the passphrase.

use core::mem::take;
use evolos_elements::{
    content::Tone,
    field::Field as Words,
    flow::Flow,
    scene::{Button, Look},
};
use evolos_protocol::{KeepProblem, Keeping, KeysRequest, KeysState, MIN_PASSPHRASE};

use super::Scene;
use crate::{Action, Effect, Field, Section, Setup};

const FORGETS: &str =
    "EvolOS forgets the password when the PC is off, because it cannot read keys.kdbx.";

impl Setup {
    /// The passphrase that is missing before the password can be saved.
    fn asked_for_keys(&self) -> Option<Field> {
        match (self.keys.keeping, self.keys.state) {
            (Keeping::Waiting | Keeping::Failed(_), KeysState::NoFile) => {
                Some(Field::NewPassphrase)
            }
            (Keeping::Waiting, KeysState::Locked) => Some(Field::Passphrase),
            _ => None,
        }
    }

    /// `is_tried` says that a passphrase was just tried here.
    pub(crate) fn ask_for_keys(&mut self, is_tried: bool) {
        let asked = self.asked_for_keys();
        if asked != Some(Field::NewPassphrase) {
            self.wifi.new_passphrase.clear();
        }
        if self.section != Section::Network || self.question.is_some() {
            return;
        }
        if let Some(Action::Write(field @ (Field::NewPassphrase | Field::Passphrase))) = self.focus
            && asked != Some(field)
        {
            self.focus = None;
        }
        let is_writing = matches!(self.focus, Some(Action::Write(_)));
        let is_free = self.focus.is_none() || is_tried && !is_writing;
        if let Some(field) = asked.filter(|_| is_free && self.wifi.chosen.is_none()) {
            self.focus = Some(Action::Write(field));
            self.wifi.seeks_field = Some(field);
        }
    }

    pub(crate) fn can_make_keys(&self) -> bool {
        self.asked_for_keys() == Some(Field::NewPassphrase)
            && self.wifi.new_passphrase.letters().len() >= MIN_PASSPHRASE
    }

    pub(crate) fn make_keys(&mut self) {
        if !self.can_make_keys() {
            return;
        }
        let passphrase = self.wifi.new_passphrase.text();
        self.wifi.new_passphrase.clear();
        self.focus = None;
        // The answer takes seconds.
        self.keys.keeping = Keeping::Saving;
        self.effects
            .push(Effect::Keys(KeysRequest::Create(passphrase)));
    }

    /// What happens to a password, for whoever is about to type it.
    pub(super) fn keep_promise(&self) -> &'static str {
        match self.keys.state {
            KeysState::Unusable(_) => FORGETS,
            _ => "EvolOS can save the password with your keys, in an encrypted file.",
        }
    }

    /// For a PC that has no working Wi-Fi card.
    pub(super) fn draw_keeping_alone(&mut self, scene: &mut Scene, flow: &mut Flow) {
        if self.keys.keeping != Keeping::Nothing {
            flow.apart(|at| scene.heading(at, 3, "Wi-Fi of your devices"));
            self.draw_keeping(scene, flow);
        }
    }

    pub(super) fn draw_keeping(&mut self, scene: &mut Scene, flow: &mut Flow) {
        match (self.keys.keeping, self.keys.state) {
            (Keeping::Nothing, _) => return,
            (Keeping::Waiting, KeysState::Unusable(_)) => {
                flow.near(|at| scene.note(at, FORGETS));
            }
            (Keeping::Waiting, _) => {}
            (Keeping::Saving, _) => {
                flow.near(|at| scene.note(at, "Saving the password with your keys."));
            }
            (Keeping::Saved, _) => {
                flow.near(|at| scene.note(at, "The password is saved with your keys."));
            }
            (Keeping::Failed(problem), _) => {
                let title = "The password is not saved";
                flow.near(|at| scene.alert(at, Tone::Warning, title, explain(problem)));
            }
        }
        match self.asked_for_keys() {
            Some(Field::NewPassphrase) => self.draw_new_keys(scene, flow),
            Some(_) => {
                let text = "Open your keys, and EvolOS saves the password there.";
                flow.near(|at| scene.body(at, text));
                self.draw_lock(scene, flow);
            }
            None => {}
        }
    }

    /// The letters are visible: nobody could open the file after a typing error.
    fn draw_new_keys(&mut self, scene: &mut Scene, flow: &mut Flow) {
        let text = "To save the password, choose a passphrase for your keys. EvolOS asks for it \
                    at each start.";
        flow.near(|at| scene.body(at, text));
        let words = Words {
            label: "New passphrase",
            placeholder: "At least 8 letters",
            error: "",
        };
        let mut passphrase = take(&mut self.wifi.new_passphrase);
        let write = Some(Action::Write(Field::NewPassphrase));
        flow.add(|at| scene.field(at, &words, &mut passphrase, write));
        self.wifi.new_passphrase = passphrase;
        let save = self.can_make_keys().then_some(Action::MakeKeys);
        let save = Button::new(save, "Save the password", Look::Strong);
        flow.add(|at| scene.buttons(at, &[save]));
    }
}

fn explain(problem: KeepProblem) -> &'static str {
    match problem {
        KeepProblem::NotUnderstood => {
            "Something in keys.kdbx is new to EvolOS, so it left the file as it is. Add the \
             password with KeePassXC."
        }
        KeepProblem::TooLarge => {
            "keys.kdbx can have up to 128 KB, and one more password does not fit."
        }
        KeepProblem::Disk => {
            "The disk did not take the file. Check that it is plugged in and has room, then \
             enter the password once more."
        }
        KeepProblem::Random => "This PC has no secure random numbers to encrypt it with.",
        KeepProblem::Memory => {
            "There is not enough free memory. Restart the PC, then enter the password once more."
        }
    }
}

#[cfg(test)]
mod tests;
