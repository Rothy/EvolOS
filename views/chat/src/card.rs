//! Cards that open by themselves, because another cell or another computer wants
//! something. Whatever a person did before the card was on the screen cannot have
//! been meant for it.

use core::time::Duration;
use evolos_elements::flow::Scroll;

use crate::app::{Action, App, Question};

/// A card can appear below a finger that already clicks on something else, or
/// while somebody goes through the list with the keyboard.
const TOO_EARLY: Duration = Duration::from_millis(500);

/// Whether a person can have seen the card.
#[derive(Clone, Copy, Default)]
pub(crate) enum Seen {
    #[default]
    No,
    /// Its picture is on the way to the screen.
    Drawn,
    Since(Duration),
}

impl App {
    /// Opens a card as soon as no other one is open.
    pub(crate) fn open_waiting_card(&mut self) {
        if self.question.is_some() {
            return;
        }
        if self.says_who_was_stopped() {
            self.open_card(Question::Stopped);
        } else if self.waits_for_manager() {
            self.open_card(Question::Remote);
        } else if self.waits_for_automation() {
            self.open_card(Question::Automation);
        } else if self.waits_for_arrival() {
            self.open_card(Question::Device);
            self.focus = Some(self.focus_of_arrival());
        }
    }

    pub(crate) fn open_card(&mut self, question: Question) {
        self.card_seen = Seen::No;
        self.question = Some(question);
        // Whoever presses Enter without reading declines.
        self.focus = Some(Action::Cancel);
        self.pressed = None;
        self.sharing.scroll = Scroll::default();
        self.automation.let_go();
    }

    /// The card for a new device goes on by itself. What a person did before cannot have
    /// been meant for the new text either.
    pub(crate) fn card_says_something_else(&mut self, focus: Action) {
        if self.question == Some(Question::Device) {
            self.open_card(Question::Device);
            self.focus = Some(focus);
        }
    }

    pub(crate) fn close_card(&mut self, question: Question) {
        if self.question == Some(question) {
            self.question = None;
            self.focus = None;
            self.pressed = None;
        }
    }

    pub(crate) fn card_is_drawn(&mut self) {
        if self.only_looks() {
            return;
        }
        if let Seen::No = self.card_seen {
            self.card_seen = Seen::Drawn;
        }
    }

    /// The picture that was drawn last is on the screen.
    pub fn card_is_shown(&mut self) {
        if let Seen::Drawn = self.card_seen {
            self.card_seen = Seen::Since(self.now);
        }
        self.wifi_dialog_is_shown();
    }

    /// The screen is new, so nothing is on it.
    pub(crate) fn card_is_hidden(&mut self) {
        self.card_seen = Seen::No;
        self.wifi_dialog_is_hidden();
    }

    pub(crate) fn was_read(&self, seen: Seen) -> bool {
        match seen {
            Seen::Since(since) => self.now.saturating_sub(since) >= TOO_EARLY + self.late,
            Seen::No | Seen::Drawn => false,
        }
    }

    /// Whether what a person does now cannot have been meant for the card.
    pub(crate) fn is_card_new(&self) -> bool {
        let is_known = self.was_read(self.card_seen);
        // The one for a group opens after a click, and a second click can be too fast.
        let has_to_be_read = matches!(
            self.question,
            Some(
                Question::Automation
                    | Question::Group
                    | Question::Remote
                    | Question::Stopped
                    | Question::Device
            )
        );
        // For somebody at another computer, that one counts the time.
        has_to_be_read && !is_known && !self.is_from_afar()
    }
}
