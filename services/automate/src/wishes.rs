//! What the chat and the plans want and have no answer to yet, in its order. Device management
//! takes only a few wishes at once, so the others wait here.

use alloc::vec::Vec;
use core::time::Duration;
use evolos_protocol::{ControlRequest, MAX_WISHES, ThingId};

/// All together. Nobody wants more at once.
pub const MOST_WISHES: usize = 64;
/// Of plans. The rest waits there, so a person never waits behind many of them.
const MOST_OF_PLANS: usize = 8;

pub struct Wish {
    /// For device management, `None` until it was sent. The numbers of the chat
    /// may come twice.
    number: Option<u32>,
    /// The number of the chat, `None` if that chat is gone.
    pub asked: Option<u32>,
    /// The number of the job if a plan wants it, and nobody else.
    pub job: Option<u32>,
    /// When somebody wanted it.
    pub at: Duration,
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
    pub fn add(&mut self, asked: u32, thing: ThingId, on: bool, now: Duration) -> bool {
        let has_room = self.all.len() < MOST_WISHES;
        if has_room {
            self.push(Some(asked), None, thing, on, now);
        }
        has_room
    }

    /// Whether [`Wishes::add_job`] may come.
    pub fn has_room_for_job(&self) -> bool {
        let jobs = self.all.iter().filter(|wish| wish.job.is_some()).count();
        self.all.len() < MOST_WISHES && jobs < MOST_OF_PLANS
    }

    pub fn add_job(&mut self, job: u32, thing: ThingId, on: bool, now: Duration) {
        self.push(None, Some(job), thing, on, now);
    }

    fn push(
        &mut self,
        asked: Option<u32>,
        job: Option<u32>,
        thing: ThingId,
        on: bool,
        at: Duration,
    ) {
        self.all.push(Wish {
            number: None,
            asked,
            job,
            at,
            thing,
            on,
            is_waiting: false,
            has_news: false,
        });
    }

    /// Whether device management takes one more. `others` is what it has besides these.
    pub fn can_send(&self, others: usize) -> bool {
        let sent = self.all.iter().filter(|wish| wish.number.is_some());
        sent.count() + others < MAX_WISHES
    }

    /// The next one that can leave, with its job if a plan wants it. Only after
    /// [`Wishes::can_send`].
    pub fn next(&mut self) -> Option<(ControlRequest, Option<u32>)> {
        let wish = self.all.iter_mut().find(|wish| wish.number.is_none())?;
        // The other half belongs to the rules on devices.
        self.last_number = self.last_number.wrapping_add(1) & (u32::MAX >> 1);
        wish.number = Some(self.last_number);
        let request = ControlRequest::Switch {
            id: self.last_number,
            thing: wish.thing.clone(),
            on: wish.on,
        };
        Some((request, wish.job))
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

    /// Those of the chat. A plan does not need one.
    pub fn end_unsent_of_chat(&mut self) -> Vec<Wish> {
        self.all
            .extract_if(.., |wish| wish.number.is_none() && wish.job.is_none())
            .collect()
    }

    /// Those of plans that may not happen any more.
    pub fn end_unsent_jobs(&mut self, may_not: impl Fn(u32, &ThingId) -> bool) -> Vec<Wish> {
        self.all
            .extract_if(.., |wish| {
                wish.number.is_none() && wish.job.is_some_and(|job| may_not(job, &wish.thing))
            })
            .collect()
    }

    /// What was sent still happens, but nobody waits for the answer.
    pub fn forget_chat(&mut self) {
        for wish in &mut self.all {
            wish.asked = None;
        }
    }
}
