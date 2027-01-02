//! What a person said and waits to hear that it is saved, in its order. A state that
//! device management saves can answer several of them at once.

use alloc::{collections::VecDeque, vec::Vec};
use core::time::Duration;
use evolos_protocol::{Group, Net, Plan, RoomView, ThingId};

use crate::{
    groups::have_room,
    memory::{Saved, has_room},
    purpose::Purpose,
    watching::MOST_PURPOSES,
};

/// Answers that wait to be saved. A person never gives more at once.
pub const MOST_ANSWERS: usize = 32;
/// If nothing says by then whether an answer was saved, the person hears a no.
const PATIENCE: Duration = Duration::from_secs(60);

/// `None` ends it. With `is_new`, the number was given for it.
pub enum Said {
    Sensor(ThingId, Option<Purpose>),
    Group {
        number: u32,
        group: Option<Group>,
        is_new: bool,
    },
    Net {
        number: u32,
        net: Option<Net>,
        is_new: bool,
    },
    Plan {
        number: u32,
        plan: Option<Plan>,
        is_new: bool,
    },
    View {
        number: u32,
        view: Option<RoomView>,
        is_new: bool,
    },
}

/// What an answer is about, for the log.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum About {
    Sensor,
    Group,
    Net,
    Plan,
    View,
}

impl Said {
    pub fn about(&self) -> About {
        match self {
            Said::Sensor(..) => About::Sensor,
            Said::Group { .. } => About::Group,
            Said::Net { .. } => About::Net,
            Said::Plan { .. } => About::Plan,
            Said::View { .. } => About::View,
        }
    }

    /// Changes `all` to what is saved with this answer.
    pub fn change(&self, all: &mut Saved) {
        match self {
            Said::Sensor(sensor, Some(purpose)) => {
                all.purposes.insert(sensor.clone(), purpose.clone());
            }
            Said::Sensor(sensor, None) => _ = all.purposes.remove(sensor),
            Said::Group { number, group, .. } => match group {
                Some(group) => _ = all.groups.insert(*number, group.clone()),
                None => _ = all.groups.remove(number),
            },
            Said::Net { number, net, .. } => all.planned.put_net(*number, net.clone()),
            Said::Plan { number, plan, .. } => all.planned.put_plan(*number, plan.clone()),
            Said::View { number, view, .. } => all.planned.put_view(*number, view.clone()),
        }
    }

    /// Whether it still fits to `known`, which changed since the person said it. `last` has
    /// the last numbers of the state that changed it.
    fn fits(&self, known: &Saved, last: &Saved) -> bool {
        // Somebody else can have given a new number too, unless it is saved already. And an
        // old one can be gone.
        fn is_free<T: PartialEq>(is_new: bool, is_given: bool, old: Option<&T>, new: &T) -> bool {
            match is_new {
                true => !is_given || old == Some(new),
                false => old.is_some(),
            }
        }
        let (nets, plans) = (&known.planned.nets, &known.planned.plans);
        let views = &known.planned.views;
        match self {
            Said::Sensor(..) => true,
            Said::Group {
                number,
                group: Some(group),
                is_new,
            } => {
                let is_given = *number <= last.last_group;
                is_free(*is_new, is_given, known.groups.get(number), group)
            }
            Said::Net {
                number,
                net: Some(net),
                is_new,
            } => {
                let is_given = *number <= last.planned.last_net;
                is_free(*is_new, is_given, nets.get(number), net)
            }
            Said::Plan {
                number,
                plan: Some(plan),
                is_new,
            } => {
                let is_given = *number <= last.planned.last_plan;
                is_free(*is_new, is_given, plans.get(number), plan) && nets.contains_key(&plan.net)
            }
            Said::View {
                number,
                view: Some(view),
                is_new,
            } => {
                let is_given = *number <= last.planned.last_view;
                is_free(*is_new, is_given, views.get(number), view) && nets.contains_key(&view.net)
            }
            // One net always stays.
            Said::Net { number, .. } => nets.keys().any(|other| other != number),
            // What is gone already is what the person wanted.
            Said::Group { .. } | Said::Plan { .. } | Said::View { .. } => true,
        }
    }
}

struct Answer {
    /// `None` if the chat that asked is gone, or heard a no already.
    asked: Option<u32>,
    said: Said,
    /// Otherwise it is only here because its state is on its way.
    counts: bool,
    is_sent: bool,
    /// Set at the first look after it came.
    since: Option<Duration>,
}

#[derive(Default)]
pub struct Answers {
    all: Vec<Answer>,
    /// How many answers each state has that device management still has to save.
    sent: VecDeque<usize>,
}

impl Answers {
    /// Only if [`Answers::is_full`] says no.
    pub fn add(&mut self, asked: u32, said: Said) {
        self.all.push(Answer {
            asked: Some(asked),
            said,
            counts: true,
            is_sent: false,
            since: None,
        });
    }

    pub fn is_full(&self) -> bool {
        self.all.len() >= MOST_ANSWERS
    }

    pub fn all(&self) -> impl Iterator<Item = &Said> {
        let all = self.all.iter().filter(|answer| answer.counts);
        all.map(|answer| &answer.said)
    }

    /// The oldest one, also if it does not count any more.
    pub fn first(&self) -> Option<&Said> {
        self.all.first().map(|answer| &answer.said)
    }

    /// A state with all of them is on its way.
    pub fn sent(&mut self) {
        let new = self.all.iter_mut().filter(|answer| !answer.is_sent);
        let count = new.map(|answer| answer.is_sent = true).count();
        self.sent.push_back(count);
    }

    /// Whether one still waits to be sent.
    pub fn is_waiting(&self) -> bool {
        self.all.iter().any(|answer| !answer.is_sent)
    }

    /// Takes those that the oldest state on its way decides: who waits for it, and what
    /// it changes here.
    pub fn decided(&mut self) -> Vec<(Option<u32>, Option<Said>)> {
        let count = self.sent.pop_front().unwrap_or_default();
        let count = count.min(self.all.len());
        let answers = self.all.drain(..count);
        let answers = answers.map(|one| (one.asked, one.counts.then_some(one.said)));
        answers.collect()
    }

    /// Takes those that waited for too long. The words about their states still
    /// belong to the others. `None` if nobody has to hear of it.
    pub fn late(&mut self, now: Duration) -> Vec<Option<u32>> {
        for answer in &mut self.all {
            answer.since.get_or_insert(now);
        }
        let is_late = |answer: &Answer| answer.since.is_some_and(|at| now >= at + PATIENCE);
        let count = self.all.iter().take_while(|one| is_late(one)).count();
        let late: Vec<Answer> = self.all.drain(..count).collect();
        for _ in late.iter().filter(|answer| answer.is_sent) {
            if let Some(count) = self.sent.iter_mut().find(|count| **count > 0) {
                *count -= 1;
            }
        }
        late.into_iter().map(|answer| answer.asked).collect()
    }

    /// The chat is gone. What it asked for is still saved, but the next one counts its
    /// requests from the same number.
    pub fn forget_chat(&mut self) {
        self.all.iter_mut().for_each(|answer| answer.asked = None);
    }

    /// Another EvolOS goes on with what is on its way, so it changes nothing here any
    /// more. The person still hears whether it was saved. Returns those that never leave.
    pub fn end_role(&mut self) -> Vec<u32> {
        let unsent = self.all.extract_if(.., |answer| !answer.is_sent);
        let unsent = unsent.filter_map(|answer| answer.asked).collect();
        self.all.iter_mut().for_each(|answer| answer.counts = false);
        unsent
    }

    /// Takes those back that do not fit to what counts now. `last` has the last numbers in
    /// the state that it came with.
    pub fn check(&mut self, mut known: Saved, last: &Saved) -> Vec<u32> {
        self.refuse(|said| {
            let mut new = known.clone();
            said.change(&mut new);
            let is_possible = said.fits(&known, last)
                && new.purposes.len() <= MOST_PURPOSES
                && have_room(&new.groups)
                && new.planned.has_room()
                && has_room(&known, &new);
            if is_possible {
                known = new;
            }
            !is_possible
        })
    }

    /// Asked for each one in its order.
    fn refuse(&mut self, mut is_refused: impl FnMut(&Said) -> bool) -> Vec<u32> {
        let mut refused = Vec::new();
        self.all.retain_mut(|answer| {
            if !answer.counts || !is_refused(&answer.said) {
                return true;
            }
            refused.extend(answer.asked.take());
            answer.counts = false;
            // The word about its state still has to find it.
            answer.is_sent
        });
        refused
    }

    /// When [`Answers::late`] has something to do.
    pub fn deadline(&self) -> Option<Duration> {
        let first = self.all.first()?.since;
        Some(first.map_or(Duration::ZERO, |since| since + PATIENCE))
    }

    /// Everything comes again on the same channel, where each state that was sent
    /// still gets its answer. It decides nothing any more.
    pub fn away(&mut self) -> Vec<u32> {
        self.sent.iter_mut().for_each(|count| *count = 0);
        let all = self.all.drain(..);
        all.filter_map(|answer| answer.asked).collect()
    }

    /// Nobody answers on this channel any more.
    pub fn disconnected(&mut self) {
        self.sent.clear();
    }
}
