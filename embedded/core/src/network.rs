//! Which network a device belongs to. It keeps up to two, and tries the second
//! when the first does not work. A new one is only tried at first, and otherwise
//! the device goes back. So a mistake from far away locks nobody out.

use evolos_device::{
    Access, Addresses, Change, Failed, Link, NetworkName, NetworkProblem, NetworkStatus, Networks,
    Refusal, Trouble, Used,
};

/// A single failure can be bad luck.
const ATTEMPTS: u8 = 3;
/// How long a trial waits until somebody confirms it, in milliseconds. EvolOS
/// looks for a device every 10 seconds and tries again after 16 at most.
pub const CONFIRM: u64 = 120_000;
/// How often a device in its second network looks for the first.
pub const LOOK: u64 = 3_600_000;

/// What is saved: the first and the second.
pub type Saved = [Option<Access>; 2];

struct Trial {
    access: Access,
    /// Otherwise it is enough that the device got in.
    needs_confirm: bool,
    until: Option<u64>,
}

pub struct Network {
    kept: Saved,
    uses_second: bool,
    trial: Option<Trial>,
    attempts: u8,
    link: Link,
    change: Change,
    last: Option<Failed>,
    turn: u32,
    /// When it last looked for the first one.
    looked: Option<u64>,
    looks: bool,
}

impl Network {
    pub fn new(kept: Saved) -> Self {
        let mut network = Self {
            kept,
            uses_second: false,
            trial: None,
            attempts: 0,
            link: Link::Off,
            change: Change::None,
            last: None,
            turn: 0,
            looked: None,
            looks: false,
        };
        network.start_over();
        network
    }

    /// Another number means that the radio has to look at the target again.
    pub fn turn(&self) -> u32 {
        self.turn
    }

    pub fn target(&self) -> Option<&Access> {
        match &self.trial {
            Some(trial) => Some(&trial.access),
            None => self.kept[usize::from(self.uses_second)].as_ref(),
        }
    }

    fn used(&self) -> Option<Used> {
        self.target()?;
        Some(match (&self.trial, self.uses_second) {
            (Some(_), _) => Used::Trial,
            (None, true) => Used::Second,
            (None, false) => Used::First,
        })
    }

    fn is_connected(&self) -> bool {
        matches!(self.link, Link::Connected { .. })
    }

    fn names(&self) -> [Option<&NetworkName>; 2] {
        self.kept
            .each_ref()
            .map(|kept| kept.as_ref().map(|access| &access.name))
    }

    pub fn status(&self) -> NetworkStatus {
        NetworkStatus {
            kept: self.names()[0].cloned(),
            link: self.link.clone(),
            change: self.change.clone(),
        }
    }

    pub fn all(&self, now: u64) -> Networks {
        let [first, second] = self.names().map(Option::<&_>::cloned);
        let until = self.trial.as_ref().and_then(|trial| trial.until);
        Networks {
            first,
            second,
            used: self.used(),
            back_in: until.map(|until| (until.saturating_sub(now) / 1000) as u32),
            last: self.last.clone(),
        }
    }

    pub fn join(&mut self, access: &Access) -> Result<(), Refusal> {
        self.try_out(access, false)
    }

    /// Like joining, but only somebody who reaches the device there can say that
    /// it stays.
    pub fn go(&mut self, access: &Access) -> Result<(), Refusal> {
        self.is_settled()?;
        self.try_out(access, true)
    }

    fn try_out(&mut self, access: &Access, needs_confirm: bool) -> Result<(), Refusal> {
        check(access)?;
        self.change = Change::Trying(access.name.clone());
        self.last = None;
        self.trial = Some(Trial {
            access: access.clone(),
            needs_confirm,
            until: None,
        });
        self.start_over();
        Ok(())
    }

    /// Otherwise it would not be clear where the device goes back to.
    fn is_settled(&self) -> Result<(), Refusal> {
        match self.used() {
            Some(Used::Second | Used::Trial) => Err(Refusal::NotConfirmed),
            Some(Used::First) | None => Ok(()),
        }
    }

    pub fn prepare(
        &mut self,
        access: &Access,
        save: impl FnOnce(&Saved) -> bool,
    ) -> Result<(), Refusal> {
        check(access)?;
        self.is_settled()?;
        let first = self.kept[0].clone().ok_or(Refusal::NotInUse)?;
        self.keep([Some(first), Some(access.clone())], save)?;
        if matches!(&self.last, Some(last) if last.which == Used::Second) {
            self.last = None;
        }
        Ok(())
    }

    /// The device stays connected, whichever becomes the first.
    pub fn confirm(
        &mut self,
        which: Used,
        keep_other: bool,
        save: impl FnOnce(&Saved) -> bool,
    ) -> Result<(), Refusal> {
        if self.used() != Some(which) || !self.is_connected() {
            return Err(Refusal::NotInUse);
        }
        let [first, second] = self.kept.clone();
        let (now, other) = match (which, &self.trial) {
            (Used::Trial, Some(trial)) => (Some(trial.access.clone()), first),
            (Used::Second, _) => (second, first),
            _ => (first, second),
        };
        let name = now.as_ref().map(|access| access.name.clone());
        let new = [now, other.filter(|_| keep_other)];
        if new != self.kept {
            self.keep(new, save)?;
        }
        if self.trial.take().is_some()
            && let Some(name) = name
        {
            self.change = Change::Accepted(name);
        }
        self.uses_second = false;
        self.last = None;
        self.looks = false;
        Ok(())
    }

    fn keep(&mut self, new: Saved, save: impl FnOnce(&Saved) -> bool) -> Result<(), Refusal> {
        if !save(&new) {
            return Err(Refusal::NotSaved);
        }
        self.kept = new;
        Ok(())
    }

    pub fn leave(&mut self) {
        self.kept = [None, None];
        self.uses_second = false;
        self.trial = None;
        self.change = Change::None;
        self.last = None;
        self.start_over();
    }

    /// `turn` is the one that the radio works on. After a new wish, it reports
    /// its old connection for a moment, which says nothing about the new one.
    /// `save` keeps the networks for the next start and returns whether it could.
    pub fn connected(
        &mut self,
        turn: u32,
        addresses: &Addresses,
        signal: i8,
        save: impl FnOnce(&Saved) -> bool,
    ) {
        if turn != self.turn {
            return;
        }
        if let Some(trial) = self.trial.take_if(|trial| !trial.needs_confirm) {
            let name = trial.access.name.clone();
            if self.keep([Some(trial.access), None], save).is_err() {
                self.give_up(name, Trouble::Problem(NetworkProblem::NotSaved));
                return;
            }
            self.uses_second = false;
            self.change = Change::Accepted(name);
            self.last = None;
        }
        // A trial that comes and goes has to end.
        if self.trial.is_none() {
            self.attempts = 0;
        }
        if matches!(&self.last, Some(last) if Some(last.which) == self.used()) {
            self.last = None;
        }
        if let Some(access) = self.target() {
            self.link = Link::Connected {
                name: access.name.clone(),
                addresses: addresses.clone(),
                signal,
            };
        }
    }

    /// The connection could not be made or is lost.
    pub fn failed(&mut self, turn: u32, problem: NetworkProblem) {
        let (Some(which), Some(access)) = (self.used(), self.target()) else {
            return;
        };
        if turn != self.turn {
            return;
        }
        let name = access.name.clone();
        self.link = Link::Connecting(Some(problem));
        self.looks = false;
        self.looked = None;
        self.attempts = self.attempts.saturating_add(1);
        // Why a trial failed must not get lost on the way back.
        if which == Used::Trial || !matches!(&self.last, Some(last) if last.which == Used::Trial) {
            self.last = Some(Failed {
                which,
                name: name.clone(),
                trouble: Trouble::Problem(problem),
            });
        }
        if self.attempts < ATTEMPTS {
            return;
        }
        if self.trial.take().is_some() {
            self.give_up(name, Trouble::Problem(problem));
        } else if self.kept.iter().all(Option::is_some) {
            self.uses_second = !self.uses_second;
            self.start_over();
            self.link = Link::Connecting(Some(problem));
        }
    }

    fn give_up(&mut self, name: NetworkName, trouble: Trouble) {
        let problem = match trouble {
            Trouble::Problem(problem) => problem,
            // An older EvolOS reads this, and knows no better word.
            Trouble::NotConfirmed => NetworkProblem::Other,
        };
        self.change = Change::Failed(name.clone(), problem);
        self.last = Some(Failed {
            which: Used::Trial,
            name,
            trouble,
        });
        self.start_over();
    }

    fn start_over(&mut self) {
        self.attempts = 0;
        self.looks = false;
        self.looked = None;
        self.turn = self.turn.wrapping_add(1);
        self.link = if self.target().is_some() {
            Link::Connecting(None)
        } else {
            Link::Off
        };
    }

    /// Call it often, with the time since the start.
    pub fn step(&mut self, now: u64) {
        let is_connected = self.is_connected();
        if let Some(trial) = &mut self.trial {
            if trial.needs_confirm && is_connected {
                trial.until.get_or_insert(now + CONFIRM);
            }
            // Also if the connection is lost just now.
            if trial.until.is_some_and(|until| now >= until) {
                let name = trial.access.name.clone();
                self.trial = None;
                self.give_up(name, Trouble::NotConfirmed);
            }
            return;
        }
        let [first, second] = self.names();
        // With the same name, it is the same router with another password. The
        // old one can only fail.
        if self.uses_second && is_connected && first != second {
            let since = *self.looked.get_or_insert(now);
            self.looks |= now - since >= LOOK;
        }
    }

    /// The radio should listen whether this network is there again.
    pub fn looks_for(&self) -> Option<&NetworkName> {
        self.names()[0].filter(|_| self.looks)
    }

    pub fn heard(&mut self, turn: u32, is_there: bool) {
        if turn != self.turn || !self.looks {
            return;
        }
        self.looks = false;
        self.looked = None;
        if is_there {
            self.uses_second = false;
            self.start_over();
        }
    }
}

/// Whether it can be tried at all.
fn check(access: &Access) -> Result<(), Refusal> {
    // WPA2 demands at least eight characters.
    if access.name.is_empty() || matches!(access.password.0.len(), 1..8) {
        return Err(Refusal::Access);
    }
    Ok(())
}
