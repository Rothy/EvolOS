//! What the chat wants and has no answer to yet, in its order. Device management
//! takes only a few wishes at once, so the others wait here.

use alloc::vec::Vec;
use evolos_protocol::{ControlRequest, MAX_WISHES, ThingId};

/// All together. Nobody wants more at once.
pub const MOST_WISHES: usize = 64;

pub struct Wish {
    /// For device management, `None` until it was sent. The numbers of the chat
    /// may come twice.
    number: Option<u32>,
    /// The number of the chat, `None` if that chat is gone.
    pub asked: Option<u32>,
    pub thing: ThingId,
    pub on: bool,
    /// For the answer of a person, as far as Automation knows.
    pub is_waiting: bool,
    /// Something was measured since it was sent.
    pub has_news: bool,
}

#[derive(Default)]
pub struct Wishes {
    all: Vec<Wish>,
    last_number: u32,
}

impl Wishes {
    /// False if there are too many.
    pub fn add(&mut self, asked: u32, thing: ThingId, on: bool) -> bool {
        let has_room = self.all.len() < MOST_WISHES;
        if has_room {
            self.all.push(Wish {
                number: None,
                asked: Some(asked),
                thing,
                on,
                is_waiting: false,
                has_news: false,
            });
        }
        has_room
    }

    pub fn next(&mut self) -> Option<ControlRequest> {
        let sent = self.all.iter().filter(|wish| wish.number.is_some());
        if sent.count() >= MAX_WISHES {
            return None;
        }
        let wish = self.all.iter_mut().find(|wish| wish.number.is_none())?;
        self.last_number = self.last_number.wrapping_add(1);
        wish.number = Some(self.last_number);
        Some(ControlRequest::Switch {
            id: self.last_number,
            thing: wish.thing.clone(),
            on: wish.on,
        })
    }

    pub fn is_open(&self, thing: &ThingId) -> bool {
        self.all.iter().any(|wish| wish.thing == *thing)
    }

    pub fn measured(&mut self, thing: &ThingId) {
        for wish in &mut self.all {
            wish.has_news |= wish.number.is_some() && wish.thing == *thing;
        }
    }

    /// The wish, if this is news.
    pub fn waits(&mut self, number: u32) -> Option<&Wish> {
        let mut all = self.all.iter_mut();
        let wish = all.find(|wish| wish.number == Some(number) && !wish.is_waiting)?;
        wish.is_waiting = true;
        Some(wish)
    }

    /// Only what was sent can have an answer. After it, nobody is asked any more.
    pub fn end(&mut self, number: u32) -> Option<Wish> {
        let mut all = self.all.iter();
        let index = all.position(|wish| wish.number == Some(number))?;
        let mut wish = self.all.remove(index);
        wish.is_waiting = false;
        Some(wish)
    }

    pub fn end_sent(&mut self) -> Vec<Wish> {
        self.all
            .extract_if(.., |wish| wish.number.is_some())
            .collect()
    }

    pub fn end_unsent(&mut self) -> Vec<Wish> {
        self.all
            .extract_if(.., |wish| wish.number.is_none())
            .collect()
    }

    /// What was sent still happens, but nobody waits for the answer.
    pub fn forget_chat(&mut self) {
        for wish in &mut self.all {
            wish.asked = None;
        }
    }
}
