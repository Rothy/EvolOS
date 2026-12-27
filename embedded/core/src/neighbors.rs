//! Other devices: what they may do here, and which of their outputs this one
//! uses. The one that wants something sends it directly to the one that does
//! it, and gets back what really happened. EvolOS asks both later.

use core::net::IpAddr;

use evolos_device::{
    By, Desired, Event, Events, Functions, MAX_TARGETS, Name, Permit, Permits, Problem, PublicKey,
    Refusal, Reply, Request, Rules, Status, Stopped, Target, Targets,
};
use heapless::Vec;
use serde::{Deserialize, Serialize};

use crate::{
    Board, Node, is_name,
    kept::{self, Place},
    rules::Output,
};

/// Between two looks at an output that does what it should. The other device can
/// have started again.
const CHECK: u64 = 60_000;
/// After the first failure. It doubles up to the longest.
const PAUSE: u64 = 1000;
const LONGEST_PAUSE: u64 = 5000;

#[derive(Clone, Default, Serialize, Deserialize)]
struct Known {
    permits: Permits,
    targets: Targets,
}

#[derive(Default)]
pub struct Neighbors {
    known: Known,
    /// In the order of the targets.
    far: Vec<Far, MAX_TARGETS>,
    events: Events,
    /// The number of the last event.
    number: u32,
}

/// An output of another device, as far as this one knows.
struct Far {
    output: Output,
    /// What the other device took last.
    taken: Option<bool>,
    reported: Option<bool>,
    failures: u8,
    is_refused: bool,
    /// When to call it next.
    due: u64,
}

impl Far {
    fn new(target: &Target) -> Self {
        Self {
            output: Output::new(target.safe),
            taken: None,
            reported: None,
            failures: 0,
            is_refused: false,
            due: 0,
        }
    }
}

/// Something to ask another device. [`Node::answered`] takes the answer.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Order {
    pub key: PublicKey,
    /// Where to look for it, the best place first.
    pub places: Vec<IpAddr, 2>,
    pub request: Request,
    /// The target here.
    name: Name,
}

fn is_same(one: &str, other: &str) -> bool {
    one.eq_ignore_ascii_case(other)
}

impl Neighbors {
    fn position(&self, name: &str) -> Option<usize> {
        let mut targets = self.known.targets.iter();
        targets.position(|target| is_same(&target.name, name))
    }

    pub fn note(&mut self, time: u64, output: &Name, desired: Desired, reported: Option<bool>) {
        if self.events.is_full() {
            self.events.remove(0);
        }
        self.number += 1;
        // There is room now.
        let _ = self.events.push(Event {
            number: self.number,
            time: (time / 1000) as u32,
            output: output.clone(),
            desired: desired.on,
            by: desired.by,
            reported,
        });
    }
}

impl<B: Board> Node<B> {
    /// Damaged ones allow nothing and call nobody.
    pub(crate) fn load_neighbors(&mut self) {
        let known = kept::load::<Known>(&mut self.board, Place::Neighbors);
        let known = known.ok().flatten().unwrap_or_default();
        self.neighbors.far = known.targets.iter().map(Far::new).collect();
        self.neighbors.known = known;
    }

    fn keep_neighbors(&mut self, known: Known) -> Result<(), Refusal> {
        self.keep_only(Place::Neighbors, &known)?;
        self.neighbors.known = known;
        Ok(())
    }

    pub(crate) fn forget_neighbors(&mut self) -> Result<(), Refusal> {
        self.keep_neighbors(Known::default())?;
        self.neighbors = Neighbors::default();
        // Some of them are for a target.
        self.drop_rules(|_| false)
    }

    pub(crate) fn is_neighbor(&self, key: &PublicKey) -> bool {
        let mut permits = self.neighbors.known.permits.iter();
        permits.any(|permit| permit.key == *key)
    }

    /// Whether another device may ask this.
    pub(crate) fn is_permitted(&self, key: &PublicKey, request: &Request) -> bool {
        let (Request::Switch { name, .. } | Request::Read { name } | Request::Status(name)) =
            request
        else {
            return false;
        };
        let mut permits = self.neighbors.known.permits.iter();
        permits.any(|permit| permit.key == *key && is_same(&permit.function, name))
    }

    pub(crate) fn permits(&self) -> Reply {
        Reply::Permits(self.neighbors.known.permits.clone())
    }

    pub(crate) fn permit(&mut self, permit: &Permit) -> Result<Reply, Refusal> {
        // Nobody passes on what belongs to a third device.
        self.output(&permit.function)?;
        if !evolos_secure::is_usable(&permit.key.0) {
            return Err(Refusal::Key);
        }
        let mut known = self.neighbors.known.clone();
        known.permits.retain(|other| !is_same_permit(other, permit));
        known
            .permits
            .push(permit.clone())
            .map_err(|_| Refusal::TooManyPermits)?;
        self.keep_neighbors(known)?;
        Ok(self.permits())
    }

    pub(crate) fn forbid(&mut self, permit: &Permit) -> Result<Reply, Refusal> {
        let mut known = self.neighbors.known.clone();
        known.permits.retain(|other| !is_same_permit(other, permit));
        self.keep_neighbors(known)?;
        Ok(self.permits())
    }

    /// Something new with an old name is not for the same devices.
    pub(crate) fn keep_fitting_permits(&mut self, new: &Functions) -> Result<(), Refusal> {
        let mut known = self.neighbors.known.clone();
        known.permits.retain(|permit| {
            self.find(&permit.function)
                .is_ok_and(|old| new.contains(old))
        });
        if known.permits != self.neighbors.known.permits {
            self.keep_neighbors(known)?;
        }
        Ok(())
    }

    pub(crate) fn targets(&self) -> Reply {
        Reply::Targets(self.neighbors.known.targets.clone())
    }

    /// A name must not mean two things.
    pub(crate) fn check_targets(&self, functions: &Functions) -> Result<(), Refusal> {
        let is_target = |name: &Name| self.neighbors.position(name).is_some();
        let index = functions
            .iter()
            .position(|function| is_target(&function.name));
        index.map_or(Ok(()), |index| {
            Err(Refusal::Description {
                index: index as u8,
                problem: Problem::NameTwice,
            })
        })
    }

    pub(crate) fn set_target(&mut self, target: &Target) -> Result<Reply, Refusal> {
        let is_taken = self.find(&target.name).is_ok();
        if is_taken || !is_name(&target.name) || !is_name(&target.function) {
            return Err(Refusal::Name);
        }
        let is_self = self
            .identity()
            .is_some_and(|me| *me.public() == target.key.0);
        if is_self || !evolos_secure::is_usable(&target.key.0) {
            return Err(Refusal::Key);
        }
        let mut known = self.neighbors.known.clone();
        let index = match self.neighbors.position(&target.name) {
            Some(index) => {
                known.targets[index] = target.clone();
                index
            }
            None => {
                let target = target.clone();
                known
                    .targets
                    .push(target)
                    .map_err(|_| Refusal::TooManyTargets)?;
                known.targets.len() - 1
            }
        };
        self.keep_neighbors(known)?;
        let far = Far::new(target);
        match self.neighbors.far.get_mut(index) {
            Some(old) => *old = far,
            // It has as much room as the list of targets.
            None => _ = self.neighbors.far.push(far),
        }
        Ok(self.targets())
    }

    pub(crate) fn remove_target(&mut self, name: &Name) -> Result<Reply, Refusal> {
        let index = self.neighbors.position(name).ok_or(Refusal::UnknownName)?;
        // First, so that no rule is left without its output.
        self.drop_rules(|rule| !is_same(&rule.output, name))?;
        let mut known = self.neighbors.known.clone();
        known.targets.remove(index);
        self.keep_neighbors(known)?;
        self.neighbors.far.remove(index);
        Ok(self.targets())
    }

    pub(crate) fn is_target(&self, name: &str) -> bool {
        self.neighbors.position(name).is_some()
    }

    /// The rule of a target is a new one. Something else than the safe state must
    /// not stay behind from the old one.
    pub(crate) fn start_target(&mut self, name: &str) {
        if let Some(index) = self.neighbors.position(name) {
            let far = &mut self.neighbors.far[index];
            far.output = Output::new(self.neighbors.known.targets[index].safe);
            if far.taken.is_some() {
                far.output.desired.by = By::Rule;
            }
            far.due = 0;
        }
    }

    pub(crate) fn target_status(&self, name: &str) -> Option<Status> {
        let far = &self.neighbors.far[self.neighbors.position(name)?];
        let problem = match far.failures {
            _ if far.is_refused => Some(Stopped::Refused),
            0 => None,
            _ => Some(Stopped::NoAnswer),
        };
        Some(Status {
            desired: Some(far.output.desired),
            reported: far.reported.unwrap_or(far.output.safe),
            stopped: far.output.stopped.or(problem),
        })
    }

    /// Lets the rules decide about the outputs of other devices.
    pub(crate) fn run_targets(&mut self, now: u64) {
        for index in 0..self.neighbors.far.len() {
            let name = &self.neighbors.known.targets[index].name;
            let rule = self.outputs.rule(name);
            let (input, value) = self.asked_by(rule);
            let far = &mut self.neighbors.far[index];
            let on = far.output.step(rule, now, input, value);
            if far.output.driven != on {
                far.output.driven = on;
                if far.failures == 0 {
                    far.due = now;
                }
            }
        }
    }

    /// What to ask another device now. Only the newest wish counts, so a late
    /// message never brings back an old one.
    pub fn order(&self) -> Option<Order> {
        let now = self.board.milliseconds();
        let all = self.neighbors.far.iter().zip(&self.neighbors.known.targets);
        let due = all.filter(|(far, _)| far.output.desired.by != By::Start && now >= far.due);
        let (far, target) = due.min_by_key(|(far, _)| far.due)?;
        let on = far.output.driven;
        let function = target.function.clone();
        Some(Order {
            key: target.key,
            places: target.places().collect(),
            request: if far.taken == Some(on) {
                Request::Status(function)
            } else {
                Request::Switch { name: function, on }
            },
            name: target.name.clone(),
        })
    }

    /// `None` if the other device did not answer.
    pub fn answered(&mut self, order: &Order, reply: Option<&Reply>) {
        let now = self.board.milliseconds();
        let Some(index) = self.neighbors.position(&order.name) else {
            return;
        };
        let target = &self.neighbors.known.targets[index];
        // Somebody can have changed it in the meantime.
        if target.key != order.key {
            return;
        }
        let far = &mut self.neighbors.far[index];
        let was = (far.taken, far.reported);
        far.due = now + CHECK;
        far.is_refused = false;
        match (reply, &order.request) {
            (Some(Reply::State { on }), Request::Switch { on: wanted, .. }) => {
                (far.taken, far.reported) = (Some(*wanted), Some(*on));
                far.failures = 0;
            }
            (Some(Reply::Status(status)), Request::Status(_)) => {
                far.reported = Some(status.reported);
                far.failures = 0;
                let has_started = status.desired.is_some_and(|it| it.by == By::Start);
                if has_started && status.reported != far.output.driven {
                    far.taken = None;
                }
            }
            (Some(_), _) => far.is_refused = true,
            (None, _) => {
                let pause = PAUSE << far.failures.min(3);
                far.failures = far.failures.saturating_add(1);
                far.due = now + pause.min(LONGEST_PAUSE);
            }
        }
        // The rule can have gone on while the other device answered.
        let is_late = far.failures == 0 && !far.is_refused;
        if is_late && far.taken != Some(far.output.driven) {
            far.due = now;
        }
        if (far.taken, far.reported) != was {
            let (desired, reported) = (far.output.desired, far.reported);
            self.neighbors.note(now, &order.name, desired, reported);
        }
    }

    pub(crate) fn events(&self, after: u32) -> Reply {
        let all = &self.neighbors.events;
        let is_known = after <= self.neighbors.number;
        let new = all.iter().filter(|event| !is_known || event.number > after);
        Reply::Events(new.cloned().collect())
    }

    /// Keeps only some rules.
    fn drop_rules(
        &mut self,
        stays: impl FnMut(&evolos_device::Rule) -> bool,
    ) -> Result<(), Refusal> {
        let mut rules: Rules = self.outputs.rules.clone();
        rules.retain(stays);
        if rules != self.outputs.rules {
            self.keep_only(Place::Rules, &rules)?;
            self.outputs.rules = rules;
        }
        Ok(())
    }
}

fn is_same_permit(one: &Permit, other: &Permit) -> bool {
    one.key == other.key && is_same(&one.function, &other.function)
}
