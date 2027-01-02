//! Mouse and keyboard of somebody who operates this computer from another one:
//! docs/adr/0073-operate-another-evolos.md
//!
//! A click or a key that answers something counts only for what stood there in the
//! picture that this person saw. All letters count here, because the view far away sends none
//! after a click or a key that did nothing.

mod marks;
#[cfg(test)]
mod tests;

use alloc::{collections::VecDeque, vec::Vec};
use core::mem::take;
use evolos_actions::{Call, JobId, Layout, PickId};
use evolos_devices_view::Action as DeviceAction;
use evolos_protocol::{Hand, Key, Missed, What, WindowEvent, WindowRequest, keys};
use evolos_setup::{LOSES_NETWORK, Mark};

use crate::app::{Action, App, Question};
pub(crate) use marks::{Spot, Spots};

const STAYS_OFF: &str = "After it is shut down, nobody can reach this computer from elsewhere until \
                         somebody switches it on again.";
const STAYS_AWAY: &str = "This computer uses Wi-Fi. After a restart, nobody can reach it from \
                          elsewhere until somebody here connects it again.";

const LEAVES: &str = "Without a cable, nobody can reach this computer from elsewhere until somebody \
                      here connects it again.";

/// Keys on the way to a view in its cell. One that does not answer hears no more of
/// them after a while.
const MOST_SENT: usize = 64;

#[derive(Default)]
pub(crate) struct Hands {
    /// What is done and has no answer yet. The display counts the answers.
    took: VecDeque<(u32, Option<Missed>)>,
    /// What happens right now comes from another computer.
    pub is_far: bool,
    /// The next drawing only finds out where everything is. Nobody sees it.
    only_looks: bool,
    button: Button,
    /// What the last click or key chose, or what was chosen when this question opened.
    chosen: Option<Mark>,
    /// The program itself had chosen something else, and the person has heard of it.
    warned: Option<Option<Mark>>,
    /// Keys that a view in its cell has got, and what was open if they came from another
    /// computer.
    sent: VecDeque<(Key, Option<u64>)>,
}

/// The one of the mouse at the other computer.
#[derive(Clone, Copy, Default)]
enum Button {
    #[default]
    Up,
    /// It went down on this.
    Down(Spot),
    /// Its press did not count, so nothing does until it is up.
    Ignored,
}

/// What somebody wants to do.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Deed {
    Chat(Action),
    Devices(DeviceAction),
}

impl App {
    /// `WindowEvent::Far`. A click or an aimed key counts only if it still does what the
    /// person saw in the scene with this number.
    pub(crate) fn far(&mut self, count: u32, scene: u64, moved: bool, hand: Hand) {
        let drawn = self.drawn_question;
        self.hands.is_far = true;
        let missed = match hand {
            Hand::Key(key) => self.far_key(scene, key),
            Hand::Pointer { x, y, pressed } => self.far_pointer(scene, moved, (x, y), pressed),
            Hand::Wheel(steps) => {
                self.window(WindowEvent::Wheel(steps));
                None
            }
            Hand::LetGo => {
                self.let_go_of_far();
                None
            }
        };
        self.hands.is_far = false;
        // What was only looked at is on no screen.
        self.drawn_question = drawn;
        self.hands.took.push_back((count, missed));
    }

    /// For the display, after each event of the window. It never waits for the picture.
    pub fn take_took(&mut self) -> Option<WindowRequest> {
        let (count, missed) = self.hands.took.pop_front()?;
        Some(WindowRequest::Took { count, missed })
    }

    /// Whether what happens right now comes from another computer.
    pub(crate) fn is_from_afar(&self) -> bool {
        self.hands.is_far
    }

    /// Whether the drawing that goes on is for nobody.
    pub(crate) fn only_looks(&self) -> bool {
        self.hands.only_looks
    }

    /// Somebody at another computer uses mouse and keyboard here.
    pub(crate) fn is_operated(&self) -> bool {
        self.session_here()
            .is_some_and(|it| it.what == What::Operate)
    }

    /// Of the keyboard that is used right now, so that each person gets the letters on
    /// their own keys.
    pub(crate) fn layout(&self) -> Layout {
        let theirs = self.layout_of_far().filter(|_| self.hands.is_far);
        theirs.unwrap_or(self.setup.layout)
    }

    /// Of the keyboard of whoever operates this computer, if this version knows it.
    pub(crate) fn layout_of_far(&self) -> Option<Layout> {
        let session = self.session_here().filter(|_| self.is_operated())?;
        crate::afar::layout_of(&session.layout)
    }

    /// What only a person at this computer may do: let somebody in, and allow others more
    /// than before. Everything else works from another computer too.
    pub(crate) fn needs_a_hand(&self, errand: Deed) -> bool {
        match errand {
            Deed::Chat(Action::Agree) => self.question == Some(Question::Remote),
            Deed::Devices(DeviceAction::SameDigits) => true,
            Deed::Devices(DeviceAction::Save) => self.devices.allows_more(),
            Deed::Chat(_) | Deed::Devices(_) => false,
        }
    }

    /// Whether it has to wait for somebody here. The card says so then.
    pub(crate) fn waits_for_a_hand(&mut self, errand: Deed) -> bool {
        let waits = self.hands.is_far && self.needs_a_hand(errand);
        if waits {
            match errand {
                Deed::Chat(_) => self.remote.needs_a_hand = true,
                Deed::Devices(_) => self.devices.says_only_here(),
            }
        }
        waits
    }
}

impl App {
    /// What whoever operates this computer has to know before they agree, because after it
    /// nobody may reach it any more.
    pub(crate) fn warnings(&self, question: Question) -> Vec<&'static str> {
        let (shuts_down, restarts, moves) = match question {
            Question::Power => (true, true, false),
            Question::Call(Call::ShutDown) => (true, false, false),
            Question::Call(Call::Restart) => (false, true, false),
            Question::Call(Call::SetAddress(_)) => (false, false, true),
            _ => (false, false, false),
        };
        let leaves = matches!(
            question,
            Question::Call(Call::Do(JobId::LeaveWifi) | Call::Choose(PickId::JoinWifi))
        );
        let all = [
            (shuts_down, STAYS_OFF),
            (restarts && !self.comes_back(), STAYS_AWAY),
            (moves, LOSES_NETWORK),
            (leaves, LEAVES),
        ];
        let all = all.into_iter().filter(|_| self.is_operated());
        all.filter_map(|(is_so, text)| is_so.then_some(text))
            .collect()
    }
}

/// Mouse.
impl App {
    fn far_pointer(
        &mut self,
        scene: u64,
        moved: bool,
        (x, y): (u32, u32),
        pressed: bool,
    ) -> Option<Missed> {
        let event = WindowEvent::Pointer { x, y, pressed };
        let place = (x as i32, y as i32);
        match (self.hands.button, pressed) {
            (Button::Ignored, true) => return None,
            (Button::Ignored | Button::Up, false) => {
                self.hands.button = Button::Up;
                self.window(event);
            }
            (Button::Down(_), true) => self.window(event),
            (Button::Up, true) => {
                self.look_again();
                let now = self.spots().at(place);
                let seen = self.scene_seen.spot(scene, place);
                let is_same = seen == Some(now) && !(moved && matches!(now, Spot::Inside(_)));
                if !is_same {
                    self.hands.button = Button::Ignored;
                    return Some(Missed::Click);
                }
                self.hands.button = Button::Down(now);
                self.window(event);
            }
            (Button::Down(began), false) => {
                self.look_again();
                let is_another = self.spots().at(place).is_about_another(began);
                if is_another || self.is_click_spent() {
                    self.let_go_of_far();
                    self.hands.button = Button::Up;
                    return Some(Missed::Click);
                }
                self.hands.button = Button::Up;
                self.window(event);
            }
        }
        None
    }

    /// Nothing comes of the button that is down.
    fn let_go_of_far(&mut self) {
        self.hands.button = Button::Ignored;
        self.spend_click();
        self.window(WindowEvent::Pointer {
            x: u32::MAX,
            y: u32::MAX,
            pressed: false,
        });
    }

    /// Somebody at this computer has the mouse or the keyboard now. The display has let go
    /// before, and this makes sure of it.
    pub(crate) fn hand_here(&mut self) {
        if !self.hands.is_far && matches!(self.hands.button, Button::Down(_)) {
            self.let_go_of_far();
        }
    }

    /// Everything knows where it is now, and nobody hears of a new picture.
    fn look_again(&mut self) {
        self.hands.only_looks = true;
        let wanted = self.open.iter_mut().map(|open| open.content.keep_wanted());
        let wanted: Vec<_> = wanted.collect();
        self.draw();
        for (open, wanted) in self.open.iter_mut().zip(wanted) {
            open.content.restore_wanted(wanted);
        }
        self.hands.only_looks = false;
    }
}

/// Whether the key uses what has the focus.
pub(crate) fn presses(key: Key) -> bool {
    matches!(key.usage, keys::ENTER | keys::KEYPAD_ENTER | keys::SPACE)
}

/// Keyboard.
impl App {
    fn far_key(&mut self, scene: u64, key: Key) -> Option<Missed> {
        if key.is_aimed() {
            self.look_again();
            let writes = key.usage == keys::SPACE && self.is_space_a_letter();
            if !writes && !self.is_meant(scene, key) {
                return Some(Missed::Key);
            }
            if !writes && presses(key) {
                // The person knows what it does now, so the view does not ask once more.
                self.automation.knows_focus();
            }
        }
        self.window(WindowEvent::Key(key));
        None
    }

    /// Whether the key does what the person saw.
    fn is_meant(&mut self, scene: u64, key: Key) -> bool {
        let Some((outline, focus)) = self.scene_seen.told(scene) else {
            return false;
        };
        if outline != self.outline_now() {
            return false;
        }
        let now = self.focus_mark();
        if !presses(key) || now == self.hands.chosen {
            return true;
        }
        // The program moved it. The next key counts, if the person saw it by then.
        let knows = self.hands.warned.replace(now) == Some(now);
        knows && focus == now
    }

    /// A person chose what has the focus now.
    pub(crate) fn has_chosen(&mut self) {
        self.hands.chosen = self.focus_mark();
        self.hands.warned = None;
    }

    /// A view in its cell gets this key, and may give it back later.
    pub(crate) fn has_sent(&mut self, key: Key) {
        let outline = self.hands.is_far.then(|| self.outline_now());
        if self.hands.sent.len() == MOST_SENT {
            self.hands.sent.pop_front();
        }
        self.hands.sent.push_back((key, outline));
    }

    /// The open view gave this key back. Whether it still means what it did then.
    pub(crate) fn still_means(&mut self, key: Key) -> bool {
        let mut sent = take(&mut self.hands.sent);
        let place = sent.iter().position(|(one, _)| *one == key);
        let outline = place.and_then(|place| sent.drain(..=place).next_back()?.1);
        self.hands.sent = sent;
        outline.is_none_or(|outline| outline == self.outline_now())
    }
}
