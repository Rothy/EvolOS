//! Songs and models that the AI names: finds the one it means, shows its full name on the card
//! and does the same as the buttons of the views.

use alloc::{format, string::String, vec::Vec};
use evolos_actions::{Call, PickId, may_be_later};
use evolos_setup::{ModelAt, ModelWish, Section};

use crate::app::{Action, App};

#[derive(Clone, Debug, PartialEq, Eq)]
enum At {
    /// The number of the file, which is never used again for another one.
    Song(u32),
    Model(ModelAt),
}

/// What a card or the next step is about.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Named {
    /// As the view shows it, not as somebody wrote it.
    pub name: String,
    at: At,
}

/// Letters of a name that fit on the card. A file can have a much longer one.
const MOST: usize = 100;

fn short(name: String) -> String {
    match name.char_indices().nth(MOST) {
        Some((end, _)) => format!("{}…", name[..end].trim_end()),
        None => name,
    }
}

const fn wish_of(id: PickId) -> ModelWish {
    match id {
        PickId::RemoveModel => ModelWish::Remove,
        PickId::PlaySong | PickId::UseModel => ModelWish::Use,
    }
}

/// The question on the card, and its button.
pub(crate) const fn card_of(id: PickId) -> (&'static str, &'static str) {
    match id {
        PickId::PlaySong => ("Play this music?", "Play"),
        PickId::UseModel => ("Use this model?", "Use it"),
        PickId::RemoveModel => ("Remove this model?", "Remove"),
    }
}

/// Whether the text may be about later. A song with the name "Morning" is not. Only whole
/// words count as the name: "M" is no part of "tomorrow".
pub(crate) fn is_later_without(name: &str, text: &str) -> bool {
    fn plain(word: &str) -> String {
        let word = word.trim_matches(|letter: char| !letter.is_alphanumeric());
        word.to_lowercase()
    }
    let name: Vec<String> = name.split_whitespace().map(plain).collect();
    let text: Vec<&str> = text.split_whitespace().collect();
    let mut rest = Vec::new();
    let mut at = 0;
    while at < text.len() {
        let next = text[at..].iter().take(name.len());
        if !name.is_empty() && next.map(|word| plain(word)).eq(name.iter().cloned()) {
            // What was before it and what comes after it stay apart.
            rest.push(",");
            at += name.len();
        } else {
            rest.push(text[at]);
            at += 1;
        }
    }
    may_be_later(&rest.join(" "))
}

impl App {
    /// Finds what a model named, or says why it cannot be done. Nothing happens yet.
    pub(crate) fn with_name(&mut self, call: Call, name: Option<&str>) -> Result<Call, String> {
        let Call::Choose(id) = call else {
            return Ok(call);
        };
        let name = name.unwrap_or_default();
        self.named = None;
        let named = match id {
            PickId::PlaySong => self.song_called(name)?,
            PickId::UseModel | PickId::RemoveModel => {
                let (at, name) = self.setup.model_called(name)?;
                self.setup.can_change_model(&at, wish_of(id))?;
                let at = At::Model(at);
                Named { name, at }
            }
        };
        let name = short(named.name);
        self.named = Some(Named { name, ..named });
        Ok(call)
    }

    fn song_called(&mut self, name: &str) -> Result<Named, String> {
        if !self.has_part_for(Action::OpenMusic) {
            return Err(
                "Music is not on this PC yet. Write \u{201c}play music\u{201d} to add it.".into(),
            );
        }
        if !self.player.knows_files() {
            self.player.begin();
            return Err("EvolOS looks for your music now. Ask again in a moment.".into());
        }
        let found = self.player.called(name);
        let (number, name) = found.ok_or("There is no music with this name.")?;
        let at = At::Song(number);
        Ok(Named { name, at })
    }

    /// What the chat says about it, as a question if it still needs a yes.
    pub(crate) fn told_of(&self, id: PickId, is_done: bool) -> String {
        let Some(Named { name, at }) = &self.named else {
            return card_of(id).0.into();
        };
        let asks = matches!(at, At::Model(at) if self.setup.asks_before_using(at));
        match (id, is_done) {
            (PickId::PlaySong, true) => format!("Playing {name}."),
            (PickId::PlaySong, false) => format!("Play {name}?"),
            (PickId::UseModel, true) if asks => format!("{name} needs your yes first."),
            (PickId::UseModel, true) => format!("{name} answers next."),
            (PickId::UseModel, false) => format!("Use {name}?"),
            (PickId::RemoveModel, true) => format!("{name} is removed."),
            (PickId::RemoveModel, false) => format!("Remove {name}?"),
        }
    }

    /// Does it with what [`App::with_name`] found.
    pub(crate) fn choose(&mut self, id: PickId) {
        let Some(Named { at, .. }) = self.named.take() else {
            return;
        };
        let done = match at {
            At::Song(number) => match self.player.play(number) {
                true => Ok(()),
                false => Err("This music is gone.".into()),
            },
            At::Model(at) => {
                // Its own question is there, and what comes of it.
                self.open(Section::Model);
                self.setup.change_model(&at, wish_of(id)).map(|_| ())
            }
        };
        if let Err(problem) = done {
            self.hint = Some((problem, true));
        }
    }
}

#[cfg(test)]
mod tests;
