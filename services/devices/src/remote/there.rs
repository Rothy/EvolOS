//! Another computer of the unit: how it is, and what a person here wants from it.

use alloc::{format, string::String, vec::Vec};
use core::time::Duration;
use evolos_device::PublicKey;
use evolos_protocol::{DevicesEvent, PcOrder, PcSays, PcState, RemoteRefusal, version_text};
use evolos_secure::Random;
use evolos_unit::{Answer, Call};

use super::{
    Step,
    session::{Looker, refusal_word},
};

/// How often an open page asks its computer.
const AGAIN: Duration = Duration::from_secs(10);

/// The page of this computer is open.
struct Watch {
    key: PublicKey,
    /// The call that is on its way.
    call: Option<u32>,
    next: Duration,
}

pub struct There {
    /// What somebody here sees of another one.
    pub looker: Looker,
    watch: Option<Watch>,
    /// The orders whose answers are not here yet, with the numbers of their calls.
    orders: Vec<(u32, PublicKey, PcOrder)>,
    /// What the log said last.
    logged: Option<(PublicKey, String)>,
}

impl There {
    pub fn new(random: Random) -> Self {
        There {
            looker: Looker::new(random),
            watch: None,
            orders: Vec::new(),
            logged: None,
        }
    }

    pub fn watch(&mut self, key: Option<PublicKey>, now: Duration) {
        let is_asking = |watch: &Watch| Some(watch.key) == key && watch.call.is_some();
        if !self.watch.as_ref().is_some_and(is_asking) {
            self.watch = key.map(|key| Watch {
                key,
                call: None,
                next: now,
            });
        }
    }

    /// Does what is due.
    pub fn go_on(&mut self, now: Duration) -> Vec<Step> {
        let mut steps = self.looker.go_on(now);
        let due = |watch: &&mut Watch| watch.call.is_none() && now >= watch.next;
        if let Some(watch) = self.watch.as_mut().filter(due) {
            watch.next = now + AGAIN;
            steps.push(Step::Call(watch.key, Call::Look));
        }
        steps
    }

    pub fn deadline(&self) -> Option<Duration> {
        let watch = self.watch.as_ref().filter(|watch| watch.call.is_none());
        let looker = self.looker.deadline();
        watch
            .map(|watch| watch.next)
            .into_iter()
            .chain(looker)
            .min()
    }

    /// The call is on its way with this number. `None`: nobody knows where to.
    pub fn called(&mut self, to: PublicKey, call: &Call, id: Option<u32>) -> Vec<Step> {
        match (call, id) {
            (Call::Look, Some(id)) => {
                let watch = self.watch.iter_mut().filter(|watch| watch.key == to);
                watch.for_each(|watch| watch.call = Some(id));
                Vec::new()
            }
            (Call::Look, None) => Vec::from([says(to, Err(RemoteRefusal::Unreachable))]),
            (Call::Order(order), Some(id)) => {
                self.orders.push((id, to, *order));
                Vec::new()
            }
            (Call::Order(order), None) => ended(to, *order, Err(RemoteRefusal::Unreachable)),
            (Call::Open { .. } | Call::Why, id) => self.looker.called(id),
        }
    }

    /// Nothing in it gets out as it is, because somebody else wrote it.
    pub fn answered(
        &mut self,
        id: u32,
        answer: Result<Answer, RemoteRefusal>,
        now: Duration,
    ) -> Vec<Step> {
        if self.looker.is_for(id) {
            return self.looker.answered(answer, now);
        }
        if let Some(watch) = self.watch.as_mut().filter(|watch| watch.call == Some(id)) {
            watch.call = None;
            let key = watch.key;
            let result = read(answer);
            let news = result.as_ref().ok().and_then(|pc| self.news(key, pc));
            return news.into_iter().chain([says(key, result)]).collect();
        }
        // Somebody has to agree there, and the end follows.
        if answer == Ok(Answer::Asks) {
            return Vec::new();
        }
        let result = match answer {
            Ok(Answer::Done) => Ok(()),
            answer => Err(refusal(answer)),
        };
        let orders = self.orders.extract_if(.., |(of, ..)| *of == id);
        orders
            .flat_map(|(_, to, order)| ended(to, order, result.clone()))
            .collect()
    }

    /// For the log, if it is another one than before.
    fn news(&mut self, key: PublicKey, pc: &PcSays) -> Option<Step> {
        let failed = pc.state.as_ref().map(|state| state.failed.len());
        let failed = failed.map_or("unknown".into(), |count| format!("{count}"));
        let version = &pc.version;
        let line =
            format!("remote: another computer has version {version}, failed cells: {failed}");
        let new = Some((key, line.clone()));
        (core::mem::replace(&mut self.logged, new.clone()) != new).then_some(Step::Log(line))
    }
}

fn says(key: PublicKey, says: Result<PcSays, RemoteRefusal>) -> Step {
    Step::Chat(DevicesEvent::Pc { key, says })
}

fn ended(to: PublicKey, order: PcOrder, result: Result<(), RemoteRefusal>) -> Vec<Step> {
    let line = match &result {
        Ok(()) => format!("remote: {order:?} was accepted"),
        Err(why) => format!("remote: refused: {}", refusal_word(why)),
    };
    let event = DevicesEvent::Ordered { to, order, result };
    Vec::from([Step::Log(line), Step::Chat(event)])
}

fn read(answer: Result<Answer, RemoteRefusal>) -> Result<PcSays, RemoteRefusal> {
    match answer {
        Ok(Answer::Here {
            level,
            version,
            choice,
            state,
        }) => Ok(PcSays {
            version: version_text(&version),
            level,
            choice,
            state: PcState::read(&state),
        }),
        answer => Err(refusal(answer)),
    }
}

/// Why nothing came of it. An answer to another question is none.
fn refusal(answer: Result<Answer, RemoteRefusal>) -> RemoteRefusal {
    match answer {
        Err(own) => own,
        // The other side cannot know the last one, and the others are for a session,
        // with a text that it chose.
        Ok(Answer::Refused(
            RemoteRefusal::Busy(_)
            | RemoteRefusal::TooLarge
            | RemoteRefusal::Unreachable
            | RemoteRefusal::Elsewhere(_),
        )) => RemoteRefusal::NotNow,
        Ok(Answer::Refused(why)) => why,
        Ok(_) => RemoteRefusal::Unreachable,
    }
}
