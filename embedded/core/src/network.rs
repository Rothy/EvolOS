//! Which network a device belongs to. A new one is only tried at first. It is
//! kept when the device got an address there, and otherwise the old one stays.
//! So a wrong password sent from far away locks nobody out.

use evolos_device::{Access, Addresses, Change, Link, NetworkProblem, NetworkStatus};

/// A single failure can be bad luck.
const ATTEMPTS: u8 = 3;

pub struct Network {
    kept: Option<Access>,
    trial: Option<Access>,
    attempts: u8,
    link: Link,
    change: Change,
    turn: u32,
}

impl Network {
    pub fn new(kept: Option<Access>) -> Self {
        let mut network = Self {
            kept,
            trial: None,
            attempts: 0,
            link: Link::Off,
            change: Change::None,
            turn: 0,
        };
        network.start_over();
        network
    }

    /// Another number means that the radio has to look at the target again.
    pub fn turn(&self) -> u32 {
        self.turn
    }

    pub fn target(&self) -> Option<&Access> {
        self.trial.as_ref().or(self.kept.as_ref())
    }

    pub fn status(&self) -> NetworkStatus {
        NetworkStatus {
            kept: self.kept.as_ref().map(|access| access.name.clone()),
            link: self.link.clone(),
            change: self.change.clone(),
        }
    }

    /// Returns whether it can be tried at all.
    pub fn join(&mut self, access: &Access) -> bool {
        // WPA2 demands at least eight characters.
        if access.name.is_empty() || matches!(access.password.0.len(), 1..8) {
            return false;
        }
        self.change = Change::Trying(access.name.clone());
        self.trial = Some(access.clone());
        self.start_over();
        true
    }

    pub fn leave(&mut self) {
        self.kept = None;
        self.trial = None;
        self.change = Change::None;
        self.start_over();
    }

    /// `turn` is the one that the radio works on. After a new wish, it reports
    /// its old connection for a moment, which says nothing about the new one.
    /// `save` keeps the network for the next start and returns whether it could.
    pub fn connected(
        &mut self,
        turn: u32,
        addresses: &Addresses,
        signal: i8,
        save: impl FnOnce(&Access) -> bool,
    ) {
        if turn != self.turn {
            return;
        }
        if let Some(trial) = self.trial.take() {
            if !save(&trial) {
                self.give_up(&trial, NetworkProblem::NotSaved);
                return;
            }
            self.change = Change::Accepted(trial.name.clone());
            self.kept = Some(trial);
        }
        if let Some(kept) = &self.kept {
            self.link = Link::Connected {
                name: kept.name.clone(),
                addresses: addresses.clone(),
                signal,
            };
        }
    }

    /// The connection could not be made or is lost.
    pub fn failed(&mut self, turn: u32, problem: NetworkProblem) {
        if turn != self.turn {
            return;
        }
        if self.target().is_some() {
            self.link = Link::Connecting(Some(problem));
        }
        self.attempts += u8::from(self.trial.is_some());
        if self.attempts >= ATTEMPTS
            && let Some(trial) = self.trial.take()
        {
            self.give_up(&trial, problem);
        }
    }

    fn give_up(&mut self, trial: &Access, problem: NetworkProblem) {
        self.change = Change::Failed(trial.name.clone(), problem);
        self.start_over();
    }

    fn start_over(&mut self) {
        self.attempts = 0;
        self.turn = self.turn.wrapping_add(1);
        self.link = if self.target().is_some() {
            Link::Connecting(None)
        } else {
            Link::Off
        };
    }
}
