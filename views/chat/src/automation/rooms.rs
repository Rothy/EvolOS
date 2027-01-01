//! The way from a sentence to another view of the rooms. It only changes what the person
//! sees, so it happens at once, whoever says it.

use alloc::{format, string::String};
use evolos_actions::{about_rooms, rooms_wish, wanted_rooms};
use evolos_automation_view::NoSight;

use crate::{app::App, kept::one_line, wish};

const SHOWN: &str = "The view shows it now.";
/// In the empty line below the rooms.
pub(super) const SAY: &str = "Say what you want to see, such as: only the lamps, and larger";

/// What the person reads.
fn why_not(problem: &NoSight) -> String {
    match problem {
        NoSight::Unknown(name) => {
            let name = one_line(name);
            format!("Nothing in this net is called \"{name}\". What do you want to see?")
        }
        NoSight::Mixed => "Say all that you want to see, such as: only the lamps in the \
                           kitchen."
            .into(),
        NoSight::Nothing => "Then nothing would be left. Say what you want to see.".into(),
        NoSight::Many => "That is too much for one view. Name a room or a group instead.".into(),
        NoSight::NotKept => "This view is not saved, so there is nothing to remove.".into(),
        NoSight::Full => {
            "There is no room for another view. Remove one first, then say it again.".into()
        }
        NoSight::NotNow => "Automation on this EvolOS cannot save anything now.".into(),
    }
}

impl App {
    /// An order for the open view of the rooms that needs no model. Returns whether something
    /// came of it.
    pub(crate) fn order_rooms(&mut self, text: &str) -> bool {
        let Some(wish) = wanted_rooms(text).filter(|_| self.are_rooms_open()) else {
            return false;
        };
        let has_model = self.can_ask() || self.is_model_coming();
        match self.automation.see(&wish) {
            Ok(()) => {
                self.editor.clear();
                self.hint = None;
                // In a small window, the conversation would cover it.
                self.settle_line();
            }
            // "Add milk to my list" is about something else, and a model may know the name.
            Err(NoSight::Unknown(_)) if has_model || wish.only.is_empty() => return false,
            Err(problem) => self.hint = Some((why_not(&problem), true)),
        }
        true
    }

    /// A model answered with the action for the view of the rooms.
    pub(crate) fn rooms_of_model(&mut self, answer: &str) {
        let text = match rooms_wish(answer).filter(|_| self.are_rooms_open()) {
            None => wish::UNUSABLE.into(),
            Some(wish) => match self.automation.see(&wish) {
                Ok(()) => {
                    self.settle_line();
                    SHOWN.into()
                }
                Err(problem) => why_not(&problem),
            },
        };
        self.did = Some(wish::did(&self.asked, &text));
        if let Some(message) = self.messages.last_mut() {
            message.text = text;
        }
    }

    pub(crate) fn are_rooms_open(&self) -> bool {
        self.view == crate::app::View::Automation && self.automation.shows_rooms()
    }

    /// What a model should know at the page with the rooms. The names of what is not in sight
    /// are there too.
    pub(super) fn rooms_facts(&mut self, most: usize) -> String {
        if !self.are_rooms_open() {
            return String::new();
        }
        let net = self.automation.about_net(most);
        let net = crate::line::framed("All that the view of the rooms can show:", &net);
        about_rooms() + &net
    }
}
