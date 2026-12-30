//! Where an open view comes from, and how it gets into the menu.

use super::{Built, Open, open::MOST_OPEN};
use crate::{
    app::{App, Effect, View},
    kept::{NewView, SETUP},
    web::{Page, State},
};
use alloc::{format, string::String};
use evolos_elements::{
    emoji,
    font::{is_visible, missing},
};
use evolos_protocol::ViewsEvent;

const CANNOT_SAVE: &str =
    "EvolOS cannot save anything now. Your views last until you switch this PC off.";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Origin {
    /// This message of the chat.
    Message(usize),
    /// The menu, because no message of this chat has it.
    Kept(u32),
    /// The camera that the person opened.
    Camera,
    /// The screen of another computer, with the number of the session.
    Remote(u32),
}

impl App {
    pub fn views_connected(&mut self) {
        self.kept.connected();
    }

    pub fn views(&mut self, event: ViewsEvent) {
        if self.kept.event(event) {
            self.hint = Some((CANNOT_SAVE.into(), true));
        }
        self.save_views();
        self.start_drivers();
        self.restore_analysis();
    }

    pub(crate) fn save_views(&mut self) {
        let requests = self.kept.take_requests();
        self.effects.extend(requests.into_iter().map(Effect::Views));
        if let Some(name) = self.kept.take_too_large() {
            let text = format!(
                "There is no room to save \u{201c}{name}\u{201d}. It lasts until you switch \
                 this PC off."
            );
            self.hint = Some((text, true));
        }
    }

    /// The description of a view, and its entry in the catalog.
    pub(super) fn source(&self, origin: Origin) -> Option<(&str, Option<&str>)> {
        match origin {
            Origin::Message(message) => {
                let message = self.messages.get(message)?;
                let view = message.view.as_ref()?;
                Some((&message.text, view.entry.as_deref()))
            }
            Origin::Kept(id) => {
                let view = self.kept.get(id)?;
                Some((&view.text, view.entry.as_deref()))
            }
            Origin::Camera | Origin::Remote(_) => None,
        }
    }

    fn kept_id(&self, origin: Origin) -> Option<u32> {
        match origin {
            Origin::Message(message) => self.messages.get(message)?.view.as_ref()?.kept,
            Origin::Kept(id) => Some(id),
            Origin::Camera | Origin::Remote(_) => None,
        }
    }

    /// The user or the model wants to see it.
    pub(crate) fn open_kept(&mut self, id: u32) {
        if id == SETUP {
            return self.open(self.setup.section());
        }
        let has_it = |view: &Built| view.kept == Some(id);
        let mut messages = self.messages.iter();
        let newest = messages.rposition(|message| message.view.as_ref().is_some_and(has_it));
        let origin = newest.map_or(Origin::Kept(id), Origin::Message);
        if self.view == View::Made(origin) {
            self.shown = None;
            self.focus = None;
            self.open_from_start();
        } else {
            self.open_from(origin);
        }
    }

    pub(crate) fn open_from(&mut self, origin: Origin) {
        let old = self.open.iter().position(|open| open.origin == origin);
        let open = match old {
            Some(old) => self.open.remove(old),
            None => match self.load(origin) {
                Some(open) => open,
                None => return,
            },
        };
        let (name, icon) = (open.content.title.clone(), symbol(&open.content.icon));
        self.count_opening(origin, name, icon);
        self.push_view(open);
        self.show(View::Made(origin));
        self.revive();
    }

    pub(crate) fn push_view(&mut self, open: Open) {
        if self.open.len() == MOST_OPEN {
            self.open.remove(0);
        }
        self.open.push(open);
    }

    /// What failed or stopped gets another chance when somebody comes back.
    fn revive(&mut self) {
        let is_over = |open: &Open| open.content.is_over();
        let has_failed = |page: &Page| matches!(page.state, State::Failed(_));
        if self.open.last().is_some_and(is_over) || self.shows_page(has_failed) {
            self.open_again();
        }
    }

    fn count_opening(&mut self, origin: Origin, name: String, icon: String) {
        let wall = self.setup.clock.on_the_wall();
        let id = self
            .kept_id(origin)
            .filter(|id| self.kept.get(*id).is_some());
        if let Some(id) = id {
            self.kept.opened(id, wall);
        } else if let Origin::Message(message) = origin
            && let Some((text, entry)) = self.source(origin)
        {
            let new = NewView {
                name,
                icon,
                entry: entry.map(Into::into),
                text: text.into(),
            };
            let view = self.messages[message].view.as_ref();
            let of = view.and_then(|view| self.kept_id(view.of?));
            let id = self.kept.keep(new, of, wall);
            if let Some(view) = &mut self.messages[message].view {
                view.kept = Some(id);
            }
        }
        self.save_views();
    }
}

/// The first symbol that EvolOS can draw.
pub(crate) fn symbol(text: &str) -> String {
    let is_symbol = |letter: char| {
        let mut bytes = [0; 4];
        let text = letter.encode_utf8(&mut bytes);
        !letter.is_ascii()
            && !letter.is_alphanumeric()
            && is_visible(text)
            && missing(text).is_empty()
    };
    let mut letters = text.chars().skip_while(|letter| !is_symbol(*letter));
    let Some(first) = letters.next() else {
        return String::new();
    };
    let is_picture = letters.next() == Some(emoji::AS_PICTURE);
    [Some(first), is_picture.then_some(emoji::AS_PICTURE)]
        .into_iter()
        .flatten()
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_a_symbol_becomes_the_icon() {
        for (text, icon) in [
            ("🎲", "🎲"),
            ("Dice 🎲🎲", "🎲"),
            ("❤\u{fe0f} hearts", "❤\u{fe0f}"),
            ("♠", "♠"),
            ("solitaire!", ""),
            ("\u{1faff}", ""),
            ("", ""),
        ] {
            assert_eq!(symbol(text), icon, "{text}");
        }
    }
}
