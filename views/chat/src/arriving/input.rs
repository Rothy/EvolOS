//! What the keyboard means while the card for a new device is open. It is the only card
//! with fields.

use core::time::Duration;
use evolos_elements::editor::{Edit, Editor};
use evolos_protocol::{Key, keys};
use evolos_setup::keyboard;

use super::{Act, Arriving, Field, Stage};
use crate::app::{Action, App, Question};

/// Somebody who types from a piece of paper makes no longer pause.
const PAUSE: Duration = Duration::from_secs(3);

impl Arriving {
    fn editor(&mut self, field: Field) -> &mut Editor {
        match field {
            Field::Network => &mut self.network,
            Field::Password => &mut self.password,
            Field::Passphrase => &mut self.passphrase,
        }
    }

    /// Where somebody begins to write.
    fn first_field(&self) -> Option<Field> {
        match self.card.as_ref()?.stage {
            Stage::Type if self.network.letters().is_empty() => Some(Field::Network),
            Stage::Type => Some(Field::Password),
            Stage::Unlock => Some(Field::Passphrase),
            _ => None,
        }
    }
}

impl App {
    /// What the keyboard is on when the card says something new. Whoever presses Enter
    /// without reading declines.
    pub(crate) fn focus_of_arrival(&self) -> Action {
        let field = self.arriving.first_field();
        field.map_or(Action::Cancel, |field| Action::Device(Act::Write(field)))
    }

    fn field_of_arrival(&self) -> Option<Field> {
        match self.focus {
            Some(Action::Device(Act::Write(field))) if self.question == Some(Question::Device) => {
                Some(field)
            }
            _ => None,
        }
    }

    /// Whether letters end up in a field of the card now.
    pub(crate) fn writes_on_card(&self) -> bool {
        self.field_of_arrival().is_some()
    }

    /// The pointer is in this field.
    pub(super) fn write_in(&mut self, field: Field) {
        let place = self.pointer;
        self.arriving.editor(field).point(&mut self.fonts, place);
        self.focus = Some(Action::Device(Act::Write(field)));
    }

    /// A person who clicks looks at the screen.
    pub(crate) fn notices(&mut self) {
        self.arriving.writes_on = None;
    }

    /// A device or another cell is about to change or close the card. Whoever writes in it
    /// goes on for a moment. Returns whether somebody does.
    pub(super) fn replaces_card(&mut self) -> bool {
        let writes = self.writes_on_card();
        if writes {
            self.notice_later();
        }
        writes
    }

    pub(crate) fn notice_later(&mut self) {
        self.arriving.writes_on = Some(self.now + PAUSE + self.late);
    }

    /// Whether the key belongs to a field that is gone. The rest of a password must not end
    /// up in the conversation, where Enter gives it to a model, or in a field that shows
    /// it. It must not press a button of the next card either.
    pub(crate) fn writes_on_without_card(&mut self) -> bool {
        let is_late = self
            .arriving
            .writes_on
            .is_some_and(|until| self.now < until);
        if is_late {
            self.notice_later();
        } else {
            self.arriving.writes_on = None;
        }
        is_late
    }

    /// Returns whether the key meant a field, or nothing at all.
    pub(crate) fn key_on_card(&mut self, key: Key) -> bool {
        if self.question != Some(Question::Device) {
            return false;
        }
        if self.is_card_new() {
            // Somebody wrote something else when the card came.
            return true;
        }
        let edit = keyboard::edit(self.layout(), key);
        let field = match self.field_of_arrival() {
            Some(field) => field,
            None => {
                let is_letter = matches!(edit, Some(Edit::Insert(_))) && key.usage != keys::SPACE;
                match self.arriving.first_field().filter(|_| is_letter) {
                    Some(field) => field,
                    None => return false,
                }
            }
        };
        match key.usage {
            keys::ESCAPE | keys::TAB | keys::PAGE_UP | keys::PAGE_DOWN => return false,
            keys::UP | keys::DOWN => self.move_focus(key.usage == keys::DOWN),
            keys::ENTER | keys::KEYPAD_ENTER if field == Field::Network => self.move_focus(true),
            keys::ENTER | keys::KEYPAD_ENTER => self.act(Action::Agree),
            _ => {
                if let Some(edit) = edit
                    && !(field == Field::Passphrase && self.setup.keys.is_opening)
                {
                    self.focus = Some(Action::Device(Act::Write(field)));
                    self.arriving.editor(field).edit(&mut self.fonts, edit);
                    self.setup.keys.is_wrong &= field != Field::Passphrase;
                    // On a small screen, the field can be below the edge.
                    let mut stops = self.stops.iter();
                    if let Some(stop) = stops.find(|stop| Some(stop.action) == self.focus) {
                        self.sharing.scroll.show(stop);
                    }
                }
            }
        }
        true
    }
}
