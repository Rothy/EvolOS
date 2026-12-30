//! Mouse and keyboard of the person far away on the way to the display, and the answers on
//! the way back: docs/adr/0073-operate-another-evolos.md

use alloc::collections::VecDeque;
use core::mem::take;
use evolos_protocol::{Hand, Missed, ShowRequest};
use evolos_remote_sdk::{Sender, ToLooker};

/// The button far away.
#[derive(Clone, Copy, Default, PartialEq, Eq)]
enum Button {
    #[default]
    Up,
    Down,
    /// It was let go, and is no new press until it was up once.
    LetGo,
}

/// Only in a session with `What::Operate`.
#[derive(Default)]
pub struct Hands {
    /// What the display has not got yet: the number, the picture that the person saw, and
    /// what they did.
    row: VecDeque<(u32, u32, Hand)>,
    button: Button,
    took: Option<(u32, Option<Missed>)>,
    is_hand_there: bool,
    knows_hand_there: bool,
}

impl Hands {
    pub fn arrived(&mut self, count: u32, picture: u32, hand: Hand) {
        self.row.push_back((count, picture, hand));
    }

    /// Nothing that still waits happens any more.
    pub fn end(&mut self) {
        self.row.clear();
    }

    /// The next one for the display, with the scene that the person saw. Only after
    /// [`Sender::watch`].
    pub fn next(&mut self, sender: &Sender) -> Option<ShowRequest> {
        let (count, picture, hand) = self.row.pop_front()?;
        let mut moved = false;
        match hand {
            Hand::Pointer { x, y, pressed } => {
                if pressed && self.button == Button::Up {
                    self.button = Button::Down;
                    moved = sender.has_moved(x, y, picture);
                } else if !pressed {
                    self.button = Button::Up;
                }
            }
            Hand::LetGo if self.button == Button::Down => self.button = Button::LetGo,
            Hand::LetGo | Hand::Key(_) | Hand::Wheel(_) => {}
        }
        Some(ShowRequest::Hand {
            count,
            scene: sender.scene_of(picture).number,
            moved,
            hand,
        })
    }

    /// From the display. If the line is slow, only the newest number leaves, with the first
    /// reason, as in the display.
    pub fn took(&mut self, count: u32, missed: Option<Missed>) {
        let before = self.took.and_then(|(_, missed)| missed);
        self.took = Some((count, before.or(missed)));
    }

    pub fn hand_there(&mut self, is_there: bool) {
        self.is_hand_there = is_there;
    }

    /// What the person far away has to hear, in this order. It goes before the picture, or a
    /// slow line would look even slower than it is.
    pub fn says(&mut self) -> impl Iterator<Item = ToLooker> + use<> {
        let is_there = self.is_hand_there;
        let is_new = self.knows_hand_there != is_there;
        self.knows_hand_there = is_there;
        let (count, missed) = take(&mut self.took).unzip();
        let there = is_new.then_some(ToLooker::HandThere(is_there));
        let missed = missed.flatten().map(ToLooker::Missed);
        [there, missed, count.map(ToLooker::Took)]
            .into_iter()
            .flatten()
    }
}
