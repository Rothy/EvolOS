//! Asks one device whom it lets use its outputs, and which outputs of other
//! devices it uses: docs/adr/0050-devices-talk-directly.md

use core::net::{Ipv4Addr, Ipv6Addr};
use evolos_device::{Permits, Targets};

use super::*;
use crate::updating::number;

/// The first firmware that works with this on every chip, and that has enough
/// places for connections.
const FIRST: [u32; 3] = [0, 6, 4];
/// After a failure. It doubles with each further one.
const PAUSE: Duration = Duration::from_secs(1);
const LONGEST_PAUSE: Duration = Duration::from_secs(60);

/// What a device has now. It answers each of these wishes with a whole list.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Neighbors {
    Permits(Permits),
    Targets(Targets),
}

#[derive(Default)]
pub(super) struct Asking {
    heard: Option<Result<Neighbors, DeviceProblem>>,
    /// Somebody can have changed something there.
    is_new: bool,
    failures: u32,
    /// Until then, only what a person waits for.
    due: Duration,
}

impl Asking {
    pub(super) fn is_new(&mut self) {
        self.is_new = true;
    }

    pub(super) fn connected(&mut self) {
        self.is_new = true;
        (self.failures, self.due) = (0, Duration::ZERO);
    }
}

impl Wish {
    pub(super) fn is_about_neighbors(&self) -> bool {
        matches!(
            self,
            Wish::Permits
                | Wish::Permit(_)
                | Wish::Forbid(_)
                | Wish::Targets
                | Wish::SetTarget(_)
                | Wish::RemoveTarget(_)
        )
    }

    /// The list in the answer, if it shows that the device did it.
    fn neighbors(&self, reply: Reply) -> Option<Neighbors> {
        match reply {
            Reply::Permits(all) => {
                let has = |permit: &Permit| {
                    let mut all = all.iter();
                    all.any(|one| one.key == permit.key && is_same(&one.function, &permit.function))
                };
                let is_done = match self {
                    Wish::Permits => true,
                    Wish::Permit(permit) => has(permit),
                    Wish::Forbid(permit) => !has(permit),
                    _ => false,
                };
                is_done.then_some(Neighbors::Permits(all))
            }
            Reply::Targets(all) => {
                let is_done = match self {
                    Wish::Targets => true,
                    Wish::SetTarget(target) => all.contains(target),
                    Wish::RemoveTarget(name) => !all.iter().any(|one| is_same(&one.name, name)),
                    _ => false,
                };
                is_done.then_some(Neighbors::Targets(all))
            }
            _ => None,
        }
    }
}

/// A device can say any address. EvolOS itself connects only to these, and sends
/// no other device anywhere else.
fn at_home(address: &IpAddr) -> Option<Ipv4Addr> {
    match address {
        IpAddr::V4(four) => four.is_private().then_some(*four),
        IpAddr::V6(_) => None,
    }
}

impl Device {
    /// Asks as soon as it can. The answer waits in [`Device::take_heard`].
    pub fn ask_neighbors(&mut self, wish: Wish, now: Duration) -> Outcome {
        let mut outcome = Outcome::default();
        self.add(None, wish, now);
        self.go_on(&mut outcome, now);
        outcome
    }

    /// Whether such a wish has no answer yet, or one that nobody took.
    pub fn is_asked(&self) -> bool {
        let mut jobs = self.jobs.iter();
        self.has_heard() || jobs.any(|job| job.wish.is_about_neighbors())
    }

    pub fn has_heard(&self) -> bool {
        self.asking.heard.is_some()
    }

    pub fn take_heard(&mut self) -> Option<Result<Neighbors, DeviceProblem>> {
        self.asking.heard.take()
    }

    /// It could not answer something for which nobody waits, so that has time.
    pub fn ask_later(&mut self, now: Duration) {
        let pause = PAUSE * (1 << self.asking.failures.min(6));
        self.asking.failures += 1;
        self.asking.due = now + pause.min(LONGEST_PAUSE);
    }

    /// Whether what it has can be different since the last question.
    pub fn take_news(&mut self) -> bool {
        core::mem::take(&mut self.asking.is_new)
    }

    /// From when on it can be asked something for which nobody waits. `None`
    /// while it has no line or has to say first what it is.
    pub fn is_free_from(&self) -> Option<Duration> {
        let is_free = self.has_line && self.has_looked && !self.claims && !self.is_asked();
        // Then it would only get lost.
        let is_free = is_free && !self.wifi.is_on_turn;
        is_free.then_some(self.asking.due)
    }

    /// As far as this EvolOS knows its firmware.
    pub fn can_be_introduced(&self) -> Result<(), DeviceProblem> {
        let is_old = |runs: updating::Runs| number(runs.version).is_none_or(|it| it < FIRST);
        if self.runs().is_some_and(is_old) {
            return Err(DeviceProblem::OldFirmware);
        }
        Ok(())
    }

    /// The safe state of an output that a person accepted.
    pub fn output(&self, name: &str) -> Result<bool, DeviceProblem> {
        if self.changed.is_some() {
            return Err(DeviceProblem::Changed);
        }
        match self.find(name)?.function.kind {
            Kind::Output { safe, .. } => Ok(safe),
            _ => Err(DeviceProblem::NotAnOutput),
        }
    }

    /// Whether one of its functions has this name, also one that nobody
    /// accepted yet.
    pub fn has_function(&self, name: &str) -> bool {
        let mut new = self.changed.iter().flatten();
        self.find(name).is_ok() || new.any(|function| is_same(&function.name, name))
    }

    /// Where other devices reach it. What it says itself counts most, because
    /// the other addresses can be old. If it says several, the one that worked
    /// for EvolOS comes first.
    pub fn home_addresses(&self) -> (Option<Ipv6Addr>, Option<Ipv4Addr>) {
        let mut said = self.said_addresses();
        if said.is_empty() {
            said = self.addresses.iter().map(SocketAddr::ip).collect();
        }
        let six = said.iter().find_map(|address| match address {
            IpAddr::V6(six) => six.is_unicast_link_local().then_some(*six),
            IpAddr::V4(_) => None,
        });
        let is_other = |four: &Ipv4Addr| self.reached != Some(IpAddr::V4(*four));
        let four = said.iter().filter_map(at_home).min_by_key(is_other);
        (six, four)
    }

    /// Whether it says that it has another IPv4 address at home than this one.
    pub fn has_moved_from(&self, address: Ipv4Addr) -> bool {
        let said = self.said_addresses();
        let mut said = said.iter().filter_map(at_home).peekable();
        said.peek().is_some() && said.all(|one| one != address)
    }

    fn said_addresses(&self) -> Vec<IpAddr> {
        match self.network.as_ref().map(|network| &network.link) {
            Some(Link::Connected { addresses, .. }) => addresses.iter().copied().collect(),
            _ => Vec::new(),
        }
    }

    pub(super) fn told_neighbors(&mut self, wish: &Wish, reply: Reply) {
        let heard = match reply {
            Reply::Refused(Refusal::NotUnderstood) => Err(DeviceProblem::OldFirmware),
            Reply::Refused(refusal) => {
                if matches!(refusal, Refusal::NotLeading { .. }) {
                    // It has to hear again who leads before the next try.
                    self.claims = self.lead.is_some();
                }
                Err(DeviceProblem::Refused(refusal))
            }
            reply => wish.neighbors(reply).ok_or(DeviceProblem::Nonsense),
        };
        // To look works also where nothing can be changed.
        if heard.is_ok() && !matches!(wish, Wish::Permits | Wish::Targets) {
            self.asking.failures = 0;
        }
        self.asking.heard = Some(heard);
    }

    /// The first job came to nothing.
    pub(super) fn fail_first(&mut self, problem: DeviceProblem, outcome: &mut Outcome) {
        if let Some(job) = self.jobs.pop_front() {
            self.fail(&job, problem, outcome);
        }
    }

    pub(super) fn fail(&mut self, job: &Job, problem: DeviceProblem, outcome: &mut Outcome) {
        if self.has_line {
            self.was_asked(&job.wish, outcome);
        }
        if problem == DeviceProblem::Unconfirmed {
            self.doubt(&job.wish);
        }
        if job.wish.is_about_neighbors() {
            self.asking.heard = Some(Err(problem));
        } else if let Wish::Move(_) = job.wish {
            self.gave_up_move(problem, outcome);
        } else {
            outcome.fail(job.id, problem);
        }
    }
}
