//! The introductions that EvolOS knows, and what the devices say about them.

use alloc::vec::Vec;
use core::{net::Ipv4Addr, time::Duration};
use evolos_device::{MAX_PERMITS, MAX_TARGETS, PublicKey, Refusal, Target};
use evolos_protocol::{
    DeviceProblem, DevicesEvent, Introduction, IntroductionInfo, IntroductionState, MAX_DEVICES,
};

use super::Introducing;
use crate::{
    device::{Device, introducing::Neighbors, is_name, is_same},
    devices::Output,
    saved::{SavedIntroduction, SavedState},
};

/// More on the stick make no sense.
const MOST: usize = MAX_DEVICES * MAX_TARGETS;
/// Between two new addresses for the same introduction. It doubles with each
/// further one, because every time the first device writes to its flash memory.
const FIRST_PAUSE: Duration = Duration::from_secs(60);
const LONGEST_PAUSE: Duration = Duration::from_secs(60 * 60);
/// After this time without a new one, the pause is short again.
const QUIET: Duration = Duration::from_secs(24 * 60 * 60);

/// The last new address of the other device that the first one got.
struct Moved {
    to: Option<Ipv4Addr>,
    at: Duration,
    /// Until the next one.
    pause: Duration,
}

pub(super) struct Entry {
    pub(super) what: Introduction,
    pub(super) state: IntroductionState,
    /// What the chat knows.
    told: Option<IntroductionState>,
    /// What each device says since it is connected.
    pub(super) has_target: Option<bool>,
    pub(super) has_permit: Option<bool>,
    /// The only place where the first device looks for the other one, if that
    /// can get old.
    pub(super) looks_at: Option<Ipv4Addr>,
    moved: Option<Moved>,
}

impl Entry {
    pub(super) fn new(what: Introduction, state: IntroductionState) -> Entry {
        Entry {
            what,
            state,
            told: None,
            has_target: None,
            has_permit: None,
            looks_at: None,
            moved: None,
        }
    }

    pub(super) fn has(&self, device: PublicKey) -> bool {
        self.what.asks == device || self.what.acts == device
    }

    pub(super) fn is_ending(&self) -> bool {
        matches!(self.state, IntroductionState::Ending { .. })
    }

    /// Whether the first device still has to hear of the end, and the other one.
    pub(super) fn ends(&self) -> Sides {
        match self.state {
            IntroductionState::Ending { asks, acts } => Sides { asks, acts },
            _ => Sides::default(),
        }
    }

    pub(super) fn end(&mut self, sides: Sides) {
        let Sides { asks, acts } = sides;
        self.state = IntroductionState::Ending { asks, acts };
    }

    pub(super) fn forget_answers(&mut self) {
        (self.has_target, self.has_permit) = (None, None);
    }

    /// From when on the first device can get this address. The same one again only
    /// repeats what did not work.
    pub(super) fn can_move_from(&self, to: Option<Ipv4Addr>) -> Duration {
        let last = self.moved.as_ref().filter(|last| last.to != to);
        last.map_or(Duration::ZERO, |last| last.at + last.pause)
    }

    pub(super) fn moves(&mut self, to: Option<Ipv4Addr>, now: Duration) {
        let pause = match &self.moved {
            Some(last) if last.to == to => return,
            Some(last) if now < last.at + QUIET => (last.pause * 2).min(LONGEST_PAUSE),
            _ => FIRST_PAUSE,
        };
        self.moved = Some(Moved { to, at: now, pause });
    }

    pub(super) fn is_mine(&self, target: &Target) -> bool {
        is_same(&target.name, &self.what.name)
            && target.key == self.what.acts
            && is_same(&target.function, &self.what.function)
    }

    fn needs_same_permit(&self, other: &Introduction) -> bool {
        uses_same_output(&self.what, other)
    }
}

#[derive(Clone, Copy, Default)]
pub(super) struct Sides {
    pub(super) asks: bool,
    pub(super) acts: bool,
}

pub(super) const BOTH: Sides = Sides {
    asks: true,
    acts: true,
};

/// Which device has the problem, `None` for both.
pub(super) type Trouble = (Option<PublicKey>, DeviceProblem);

impl Introducing {
    /// What makes no sense is dropped, because anybody can write to a stick.
    pub fn from_saved(saved: Vec<SavedIntroduction>, devices: &[Device]) -> Introducing {
        let is_there = |key| devices.iter().any(|device| device.key == key);
        let mut new = Introducing::default();
        for one in saved {
            let what = Introduction {
                asks: one.asks,
                name: one.name,
                acts: one.acts,
                function: one.function,
            };
            let there = Sides {
                asks: is_there(what.asks),
                acts: is_there(what.acts),
            };
            let state = match one.state {
                SavedState::Ending { asks, acts } => IntroductionState::Ending {
                    asks: asks && there.asks,
                    acts: acts && there.acts,
                },
                _ if !there.asks || !there.acts => IntroductionState::Ending {
                    asks: there.asks,
                    acts: there.acts,
                },
                SavedState::Beginning => IntroductionState::Beginning,
                SavedState::Known => IntroductionState::Known,
                SavedState::Lost => IntroductionState::Lost,
            };
            let mut entry = Entry::new(what, state);
            // The chat gets all of them after a new list.
            entry.told = Some(state);
            if new.all.len() < MOST && new.fits(&entry) {
                new.all.push(entry);
            }
        }
        new
    }

    fn fits(&self, new: &Entry) -> bool {
        let what = &new.what;
        let is_possible = is_name(&what.name) && is_name(&what.function) && what.asks != what.acts;
        let Sides { asks, acts } = new.ends();
        let is_over = new.is_ending() && !asks && !acts;
        let is_new = self.position(what).is_none();
        is_possible && !is_over && is_new && (new.is_ending() || self.has_room(what).is_ok())
    }

    pub fn to_saved(&self) -> Vec<SavedIntroduction> {
        let all = self.all.iter().map(|entry| SavedIntroduction {
            asks: entry.what.asks,
            name: entry.what.name.clone(),
            acts: entry.what.acts,
            function: entry.what.function.clone(),
            state: match entry.state {
                IntroductionState::Beginning => SavedState::Beginning,
                IntroductionState::Known => SavedState::Known,
                IntroductionState::Lost => SavedState::Lost,
                IntroductionState::Ending { asks, acts } => SavedState::Ending { asks, acts },
            },
        });
        all.collect()
    }

    pub fn show(&self) -> impl Iterator<Item = DevicesEvent> {
        self.all.iter().map(introduced)
    }

    /// What the chat has to hear if another list takes the place of this one.
    pub fn replaced_by(&self, new: &Introducing) -> Vec<DevicesEvent> {
        let is_gone = |entry: &Entry| new.all.iter().all(|other| other.what != entry.what);
        let gone = self.all.iter().filter(|entry| is_gone(entry));
        gone.map(|entry| DevicesEvent::IntroductionEnded(entry.what.clone()))
            .collect()
    }

    pub(super) fn position(&self, what: &Introduction) -> Option<usize> {
        self.all.iter().position(|entry| {
            uses_same_output(&entry.what, what) && is_same(&entry.what.name, &what.name)
        })
    }

    /// All that are not over, without this one.
    fn others(&self, what: &Introduction) -> impl Iterator<Item = &Introduction> + Clone {
        let own = self.position(what);
        let all = self.all.iter().enumerate();
        let others = all.filter(move |(index, entry)| Some(*index) != own && !entry.is_ending());
        others.map(|(_, entry)| &entry.what)
    }

    /// Whether the devices can have it beside all others that EvolOS knows.
    pub(super) fn has_room(&self, new: &Introduction) -> Result<(), Trouble> {
        let (asks, acts) = (Some(new.asks), Some(new.acts));
        if self.others(new).any(|other| uses_same_output(other, new)) {
            return Err((asks, DeviceProblem::AlreadyIntroduced));
        }
        let targets = self.others(new).filter(|other| other.asks == new.asks);
        if targets.clone().any(|one| is_same(&one.name, &new.name)) {
            return Err((asks, DeviceProblem::NameTaken));
        }
        if targets.count() >= MAX_TARGETS {
            return Err((asks, DeviceProblem::Refused(Refusal::TooManyTargets)));
        }
        let permits = self.others(new).filter(|other| other.acts == new.acts);
        if permits.count() >= MAX_PERMITS {
            return Err((acts, DeviceProblem::Refused(Refusal::TooManyPermits)));
        }
        Ok(())
    }

    /// Takes what a device says about all introductions with it.
    pub(super) fn learn(&mut self, device: PublicKey, heard: &Neighbors) {
        for entry in &mut self.all {
            match heard {
                Neighbors::Targets(targets) if entry.what.asks == device => {
                    let target = targets.iter().find(|target| entry.is_mine(target));
                    entry.looks_at = target
                        .filter(|target| target.ipv6.is_none())
                        .and_then(|target| target.ipv4);
                    entry.has_target = Some(target.is_some());
                }
                Neighbors::Permits(permits) if entry.what.acts == device => {
                    let has_it = permits.iter().any(|permit| {
                        permit.key == entry.what.asks
                            && is_same(&permit.function, &entry.what.function)
                    });
                    entry.has_permit = Some(has_it);
                }
                _ => {}
            }
            let has = (entry.has_target, entry.has_permit);
            match entry.state {
                IntroductionState::Known if has.0 == Some(false) || has.1 == Some(false) => {
                    entry.state = IntroductionState::Lost;
                }
                IntroductionState::Lost if has == (Some(true), Some(true)) => {
                    entry.state = IntroductionState::Known;
                }
                IntroductionState::Ending { asks, acts } => entry.end(Sides {
                    asks: asks && has.0 != Some(false),
                    acts: acts && has.1 != Some(false),
                }),
                _ => {}
            }
        }
    }

    /// Somebody can have changed this device.
    pub(super) fn doubt(&mut self, device: PublicKey) {
        for entry in &mut self.all {
            if entry.what.asks == device {
                entry.has_target = None;
            }
            if entry.what.acts == device {
                entry.has_permit = None;
            }
        }
    }

    /// Whether an introduction that is not over uses the permit of this one.
    pub(super) fn is_permit_used(&self, what: &Introduction, by: &[IntroductionState]) -> bool {
        let mut all = self.all.iter();
        all.any(|other| by.contains(&other.state) && other.needs_same_permit(what))
    }

    pub(super) fn settle(&mut self) {
        for index in 0..self.all.len() {
            let entry = &self.all[index];
            let mut running = self.running.iter();
            let is_left = entry.state == IntroductionState::Beginning
                && !running.any(|running| running.what == entry.what);
            if is_left {
                // It began before a restart, or on another manager, and nobody
                // knows how far it came.
                self.all[index].end(BOTH);
                continue;
            }
            let used_by = [IntroductionState::Known, IntroductionState::Lost];
            let ends = entry.ends();
            if ends.acts && self.is_permit_used(&entry.what, &used_by) {
                self.all[index].end(Sides {
                    acts: false,
                    ..ends
                });
            }
        }
    }

    /// Tells the chat what is different now, and forgets what is over.
    pub(super) fn tell(&mut self) -> Vec<Output> {
        let mut events = Vec::new();
        self.all.retain_mut(|entry| {
            let Sides { asks, acts } = entry.ends();
            if entry.is_ending() && !asks && !acts {
                let what = entry.what.clone();
                events.push(DevicesEvent::IntroductionEnded(what));
                return false;
            }
            if entry.told.replace(entry.state) != Some(entry.state) {
                events.push(introduced(entry));
            }
            true
        });
        events.into_iter().map(Output::Chat).collect()
    }
}

/// The same output of the same device, for the same one.
fn uses_same_output(one: &Introduction, other: &Introduction) -> bool {
    one.asks == other.asks && one.acts == other.acts && is_same(&one.function, &other.function)
}

fn introduced(entry: &Entry) -> DevicesEvent {
    DevicesEvent::Introduced(IntroductionInfo {
        introduction: entry.what.clone(),
        state: entry.state,
    })
}
