//! What the person here wants from the manager that keeps the list, until it is answered.

use alloc::{collections::VecDeque, vec::Vec};
use core::mem::{Discriminant, discriminant, take};
use evolos_device::PublicKey;
use evolos_protocol::{DeviceProblem, DevicesEvent, DevicesRequest, MAX_DEVICES};

use crate::desk::{MOST_ASKED, Taken, ToDesk, id_of_answer, id_of_request, refused};

/// One tag for each device, and some more.
const MOST_WAITING: usize = MAX_DEVICES + 8;

#[derive(Default)]
pub(super) struct Wishes {
    /// The oldest one first.
    all: VecDeque<Wish>,
    /// The number of the last one that left.
    number: u32,
}

struct Wish {
    request: DevicesRequest,
    /// Its own one, for the answer.
    id: Option<u32>,
    /// See [`ToDesk::Ask`].
    seen: u32,
    step: Step,
}

enum Step {
    /// It has not left, so nothing happened.
    Waits,
    /// Under this number, and nobody knows what became of it.
    Asked(u32),
    /// Its answer follows.
    Taken,
    /// The answer is here, and the chat has not taken it yet.
    Answered,
    /// It is done. The chat does not see that yet: it comes after the event with this number.
    /// With how many functions the device has, once their block has begun.
    Done(u32, Option<u8>),
}

/// What a request replaces as a whole, made from what the screen shows. A second one before
/// the news of the first one would take that back.
fn replaces(request: &DevicesRequest) -> Option<(Discriminant<DevicesRequest>, Option<PublicKey>)> {
    let device = match request {
        DevicesRequest::Tag { device, .. }
        | DevicesRequest::Allow { device, .. }
        | DevicesRequest::Describe { device, .. }
        | DevicesRequest::Say { device, .. } => Some(*device),
        DevicesRequest::Folders(_) => None,
        _ => return None,
    };
    Some((discriminant(request), device))
}

impl Wishes {
    /// Takes one that can leave as soon as there is room. Otherwise it gives the answer.
    pub(super) fn add(&mut self, mut request: DevicesRequest, seen: u32) -> Option<DevicesEvent> {
        let part = replaces(&request);
        let mut all = self.all.iter();
        let is_twice = part.is_some() && all.any(|wish| replaces(&wish.request) == part);
        if is_twice || self.waiting() >= MOST_WAITING {
            return refused(&request, DeviceProblem::Busy);
        }
        self.all.push_back(Wish {
            id: id_of_request(&mut request).copied(),
            request,
            seen,
            step: Step::Waits,
        });
        None
    }

    /// Which page is open. Only the newest one counts, and nobody hears an answer.
    pub(super) fn watch(&mut self, device: Option<PublicKey>, seen: u32) {
        self.all.retain(|wish| {
            let is_page = matches!(wish.request, DevicesRequest::Watch(_));
            !(is_page && matches!(wish.step, Step::Waits))
        });
        self.all.push_back(Wish {
            request: DevicesRequest::Watch(device),
            id: None,
            seen,
            step: Step::Waits,
        });
    }

    #[cfg(test)]
    pub(super) fn kept(&self) -> usize {
        self.all.len()
    }

    fn waiting(&self) -> usize {
        let waits = |wish: &&Wish| matches!(wish.step, Step::Waits);
        self.all.iter().filter(waits).count()
    }

    pub(super) fn can_leave(&self) -> bool {
        let is_asked = |wish: &&Wish| matches!(wish.step, Step::Asked(_));
        self.waiting() > 0 && self.all.iter().filter(is_asked).count() < MOST_ASKED
    }

    /// The next one that leaves.
    pub(super) fn leave(&mut self, stream: u32) -> Option<ToDesk> {
        if !self.can_leave() {
            return None;
        }
        let mut all = self.all.iter_mut();
        let wish = all.find(|wish| matches!(wish.step, Step::Waits))?;
        self.number = self.number.wrapping_add(1);
        wish.step = Step::Asked(self.number);
        Some(ToDesk::Ask {
            stream,
            number: self.number,
            seen: wish.seen,
            request: wish.request.clone(),
        })
    }

    /// The first word to one of them. `arrived`: the number of the last event before it.
    /// Returns what the chat hears now.
    pub(super) fn took(
        &mut self,
        number: u32,
        result: Taken,
        arrived: u32,
    ) -> Option<DevicesEvent> {
        let mut all = self.all.iter();
        let is_it = |wish: &Wish| matches!(wish.step, Step::Asked(one) if one == number);
        let at = all.position(is_it)?;
        let wish = &mut self.all[at];
        let problem = match result {
            Taken::Yes if wish.id.is_some() => {
                wish.step = Step::Taken;
                return None;
            }
            Taken::Yes if replaces(&wish.request).is_some() => {
                wish.step = Step::Done(arrived, None);
                return None;
            }
            Taken::Yes => None,
            Taken::No(problem) => Some(problem),
        };
        let wish = self.all.remove(at)?;
        refused(&wish.request, problem?)
    }

    /// Whether somebody still waits for this answer. Nobody does afterwards.
    pub(super) fn answered(&mut self, id: u32) -> bool {
        let is_open =
            |wish: &Wish| wish.id == Some(id) && matches!(wish.step, Step::Asked(_) | Step::Taken);
        let Some(at) = self.all.iter().position(is_open) else {
            return false;
        };
        if replaces(&self.all[at].request).is_some() {
            self.all[at].step = Step::Answered;
        } else {
            self.all.remove(at);
        }
        true
    }

    /// The chat takes this event, which came with this number on the line.
    pub(super) fn saw(&mut self, number: u32, event: &mut DevicesEvent) {
        let answer = id_of_answer(event).copied();
        self.all.retain_mut(|wish| match &mut wish.step {
            Step::Answered => wish.id != answer,
            Step::Done(before, functions) if number > *before => {
                !shows(&wish.request, functions, event)
            }
            _ => true,
        });
    }

    /// Nobody waits for them any more. The numbers still count up.
    pub(super) fn forget(&mut self) {
        self.all.clear();
    }

    /// Nobody answers any more. Returns what the chat hears about each one.
    pub(super) fn end(&mut self) -> Vec<DevicesEvent> {
        let all = take(&mut self.all).into_iter();
        let answer = |wish: Wish| {
            let problem = match (wish.step, &wish.request) {
                (Step::Answered | Step::Done(..), _) => return None,
                // Reading changes nothing.
                (Step::Waits, _) | (_, DevicesRequest::Read { .. }) => DeviceProblem::NotReached,
                (Step::Asked(_) | Step::Taken, _) => DeviceProblem::LineEnded,
            };
            refused(&wish.request, problem)
        };
        all.filter_map(answer).collect()
    }
}

/// Whether the chat has all news about the thing with this event. A device comes with all of
/// its functions behind it.
fn shows(request: &DevicesRequest, functions: &mut Option<u8>, event: &DevicesEvent) -> bool {
    let thing = replaces(request).and_then(|(_, device)| device);
    match event {
        DevicesEvent::Folders(_) => thing.is_none(),
        DevicesEvent::Removed(device) => thing == Some(*device),
        DevicesEvent::Device(info) if thing == Some(info.key) => {
            *functions = Some(info.functions);
            info.functions == 0
        }
        DevicesEvent::Function { device, index, .. } if thing == Some(*device) => {
            functions.is_some_and(|all| usize::from(*index) + 1 >= usize::from(all))
        }
        _ => false,
    }
}
