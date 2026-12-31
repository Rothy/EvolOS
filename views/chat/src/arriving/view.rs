//! How the card for a new device looks.

use alloc::{string::String, vec::Vec};
use core::mem::take;
use evolos_elements::{
    content::Tone,
    field::Field as Text,
    flow::{At, Flow},
    list::Entry,
    scene::{Button, Look},
};

use super::{Act, Arriving, Field, Stage, words::Kind};
use crate::{
    app::{Action, App},
    view::Scene,
};

impl App {
    pub(crate) fn draw_arrival(&mut self, scene: &mut Scene) {
        let Some(words) = self.words_of_arrival() else {
            return;
        };
        let names: Vec<String> = if self.is_at(&Stage::Choose) {
            let usable = self.around().usable().into_iter();
            usable.map(|one| super::words::plain(&one.name)).collect()
        } else {
            Vec::new()
        };
        let groups = self.groups_in_words();
        let of_groups = groups.iter().enumerate();
        let of_groups = of_groups.map(|(place, (tag, detail))| Entry {
            title: tag,
            detail,
            action: Some(Action::Device(Act::Group(place))),
            ..Entry::default()
        });
        let entries: Vec<Entry<Action>> = names
            .iter()
            .enumerate()
            .map(|(place, name)| Entry {
                title: name,
                action: Some(Action::Device(Act::Choose(place))),
                ..Entry::default()
            })
            .chain(of_groups)
            .collect();
        let buttons: Vec<Button<Action>> = words
            .buttons
            .iter()
            .map(|&(action, label, kind)| {
                let look = match kind {
                    Kind::First => Look::Strong,
                    Kind::Other => Look::Outlined,
                    Kind::Quiet => Look::Quiet,
                };
                Button::new(action, label, look)
            })
            .collect();
        let is_opening = self.setup.keys.is_opening;
        let mut scroll = take(&mut self.sharing.scroll);
        let mut arriving = take(&mut self.arriving);
        scene.dialog(&words.title, &mut scroll, |scene, at| {
            let mut flow = Flow::new(at);
            if !words.alert.is_empty() {
                flow.add(|at| scene.alert(at, Tone::Warning, "", &words.alert));
            }
            if !words.body.is_empty() {
                flow.add(|at| scene.body(at, &words.body.join(" ")));
            }
            if !entries.is_empty() {
                flow.add(|at| scene.list(at, &entries));
            }
            flow.add(|at| arriving.draw_fields(scene, at, is_opening));
            if !words.note.is_empty() {
                flow.near(|at| scene.note(at, &words.note));
            }
            flow.add(|at| scene.buttons(at, &buttons));
            flow.height()
        });
        self.arriving = arriving;
        self.sharing.scroll = scroll;
        self.card_is_drawn();
    }
}

impl Arriving {
    fn draw_fields(&mut self, scene: &mut Scene, at: At, is_opening: bool) -> i32 {
        let mut flow = Flow::new(at);
        let write = |field| Some(Action::Device(Act::Write(field)));
        match self.card.as_ref().map(|card| &card.stage) {
            Some(Stage::Type) => {
                let name = Text {
                    label: "Name of the Wi-Fi",
                    ..Text::default()
                };
                let network = &mut self.network;
                flow.add(|at| scene.field(at, &name, network, write(Field::Network)));
                let words = Text {
                    label: "Password",
                    placeholder: "Empty for a Wi-Fi without one",
                    ..Text::default()
                };
                let password = &mut self.password;
                flow.add(|at| scene.field(at, &words, password, write(Field::Password)));
            }
            Some(Stage::Unlock) => {
                let words = Text {
                    label: "Passphrase",
                    ..Text::default()
                };
                let passphrase = &mut self.passphrase;
                let write = write(Field::Passphrase).filter(|_| !is_opening);
                flow.add(|at| scene.field(at, &words, passphrase, write));
            }
            _ => {}
        }
        flow.height()
    }
}
