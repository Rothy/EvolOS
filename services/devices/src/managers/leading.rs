//! How another manager becomes the active one: planned, with both of them, or
//! by a person if the active one is gone. A higher number always counts, so two
//! that both believe to be active find out who is right.

use super::*;
use evolos_protocol::{ChangeProblem, Changing};

/// Orders that are on their way to devices are finished until then.
const FINISHING: Duration = Duration::from_secs(10);
/// Until the next one has said that it is active.
const ANSWER: Duration = Duration::from_secs(10);
/// A person at the passive manager waits a little longer than the active one.
const ASKED: Duration = Duration::from_secs(25);
/// How often the active manager looks whether another one took over. After a
/// start it looks sooner, because the network may not be ready yet.
const LOOK: Duration = Duration::from_secs(60);

/// The active manager gives the unit to another one.
pub(super) struct Handover {
    to: PublicKey,
    until: Duration,
    /// The other one may be active already.
    is_sent: bool,
}

/// Which manager to expect at an address.
#[derive(Clone, Copy)]
pub(super) struct Callee {
    pub key: PublicKey,
    /// It is the active one as far as this EvolOS knows, so it has to know it.
    pub is_expected: bool,
}

impl Handover {
    pub fn until(&self) -> Duration {
        self.until
    }
}

impl Managers {
    fn changing(&mut self, changing: Changing) {
        let event = DevicesEvent::Changing(changing);
        self.acts.push(Act::Chat(event));
    }

    pub(super) fn not_changed(&mut self, problem: ChangeProblem) {
        self.changing(Changing::Failed(problem));
    }

    /// The line to this manager. With `is_called`, that one opened it.
    fn line_to(&self, key: PublicKey, is_called: bool) -> Option<u32> {
        let mut lines = self.lines.iter();
        let line = lines
            .find(|line| line.other() == Some(key) && (line.id >= FIRST_ACCEPTED) == is_called);
        line.map(|line| line.id)
    }

    pub(super) fn write(&mut self, id: u32, talk: &Talk) {
        let line = self.lines.iter_mut().find(|line| line.id == id);
        let message = line.and_then(|line| match &mut line.state {
            State::Open(open) => Some(open.secured.write(talk)),
            _ => None,
        });
        self.send(id, message);
    }

    /// A person wants this manager to become the active one, here or there.
    pub(super) fn change_active(&mut self, to: PublicKey, devices: &mut Devices, now: Duration) {
        if !devices.is_passive() {
            match self.begin(to, devices, now) {
                Ok(()) => self.changing(Changing::Waiting),
                Err(problem) => self.not_changed(problem),
            }
            return;
        }
        let active = devices.unit().map(|unit| unit.active);
        let line = active.and_then(|active| self.line_to(active, false));
        if devices.me() != Some(to) {
            return;
        }
        match line {
            Some(id) => {
                self.asked = Some(now + ASKED);
                self.changing(Changing::Waiting);
                self.write(id, &Talk::AskLead);
            }
            None => self.not_changed(ChangeProblem::NotConnected),
        }
    }

    /// Nothing new begins here until the other one is active or has failed.
    pub(super) fn begin(
        &mut self,
        to: PublicKey,
        devices: &mut Devices,
        now: Duration,
    ) -> Result<(), ChangeProblem> {
        if devices.own_unit().is_none() || self.line_to(to, true).is_none() {
            return Err(ChangeProblem::NotConnected);
        }
        let newest = devices.shared().map(|(version, _)| version);
        let seen = *devices.seen(to);
        if seen.cannot_save {
            return Err(ChangeProblem::CannotSave);
        }
        if self.handover.is_some() || newest.is_none() || seen.has != newest {
            return Err(ChangeProblem::NotReady);
        }
        devices.pause(true);
        self.handover = Some(Handover {
            to,
            until: now + FINISHING,
            is_sent: false,
        });
        Ok(())
    }

    /// The next step of a handover, or its end.
    pub(super) fn hand_over(&mut self, devices: &mut Devices, now: Duration) {
        if self.asked.take_if(|until| now >= *until).is_some() {
            self.not_changed(ChangeProblem::NoAnswer);
        }
        let Some(&Handover { to, until, is_sent }) = self.handover.as_ref() else {
            return;
        };
        let line = self.line_to(to, true);
        let is_late = now >= until;
        if is_sent {
            // The other one may have become active without being able to say so.
            // With a higher number than that, this one is right everywhere.
            if line.is_none() || is_late {
                self.lead(devices, 2, now);
                self.not_changed(ChangeProblem::NoAnswer);
            }
            return;
        }
        let newest = devices.shared().map(|(version, _)| version);
        let is_ready = newest.is_some() && devices.seen(to).has == newest && !devices.has_orders();
        match (line, newest) {
            (Some(id), Some(version)) if is_ready => {
                self.write(id, &Talk::Lead(version));
                self.handover = Some(Handover {
                    to,
                    until: now + ANSWER,
                    is_sent: true,
                });
            }
            (Some(_), _) if !is_late => {}
            _ => {
                let problem = match line {
                    Some(_) => ChangeProblem::NotReady,
                    None => ChangeProblem::NotConnected,
                };
                self.stay(problem, devices);
            }
        }
    }

    /// Nothing happened, so the active manager goes on as before.
    fn stay(&mut self, problem: ChangeProblem, devices: &mut Devices) {
        self.handover = None;
        devices.pause(false);
        self.not_changed(problem);
    }

    /// This EvolOS is the active manager, with a number that is higher by `step`.
    fn lead(&mut self, devices: &mut Devices, step: u32, now: Duration) {
        let number = devices.unit().map(|unit| unit.version.number);
        if let (Some(me), Some(number)) = (devices.me(), number) {
            let mut stamp = [0; 4];
            // Without it, only two that take over at once matter.
            (self.random)(&mut stamp);
            let stamp = u32::from_be_bytes(stamp);
            devices.lead(me, number.saturating_add(step), stamp);
        }
        self.handover = None;
        self.asked = None;
        self.failures = 0;
        self.looks_done = 0;
        self.due = now;
        for other in self.lines.iter().filter_map(Line::other) {
            devices.seen(other).contact = Contact::Connected;
        }
    }

    /// A person says that the active manager is gone.
    pub(super) fn take_over(&mut self, devices: &mut Devices, now: Duration) {
        let active = devices.unit().map(|unit| unit.active);
        let Some(active) = active.filter(|_| devices.is_passive()) else {
            return;
        };
        if self.line_to(active, false).is_some() {
            return self.not_changed(ChangeProblem::StillThere);
        }
        self.end_calls();
        self.lead(devices, 1, now);
        self.changing(Changing::Done);
    }

    /// Whom this EvolOS was calling.
    fn end_calls(&mut self) {
        for line in self.lines.extract_if(.., |line| line.id < FIRST_ACCEPTED) {
            let close = UnitConnectionRequest::Close { id: line.id };
            self.acts.push(Act::Network(close));
        }
    }

    /// The active manager wants this one to take its place.
    pub(super) fn asked_to_lead(
        &mut self,
        version: Version,
        from: PublicKey,
        devices: &mut Devices,
        now: Duration,
    ) -> Talk {
        let unit = devices.unit();
        let is_right = unit.is_some_and(|unit| unit.active == from && unit.version == version);
        if !is_right {
            return Talk::NotNow(ChangeProblem::NotReady);
        }
        if self.cannot_save {
            return Talk::NotNow(ChangeProblem::CannotSave);
        }
        self.lead(devices, 1, now);
        self.changing(Changing::Done);
        Talk::Leads(version.number.saturating_add(1))
    }

    /// The other one is active now, so this one becomes passive.
    pub(super) fn step_down(
        &mut self,
        from: PublicKey,
        number: u32,
        devices: &mut Devices,
        now: Duration,
    ) -> bool {
        let is_right = self
            .handover
            .as_ref()
            .is_some_and(|it| it.is_sent && it.to == from)
            && devices
                .unit()
                .is_some_and(|unit| unit.version.number.checked_add(1) == Some(number));
        if is_right {
            self.handover = None;
            // Not what the other one has, so that its list comes.
            devices.lead(from, number, 0);
            self.failures = 0;
            self.due = now + FIRST_PAUSE;
            self.changing(Changing::Done);
        }
        is_right
    }

    /// The other side cannot do it now.
    pub(super) fn not_now(
        &mut self,
        from: PublicKey,
        problem: ChangeProblem,
        devices: &mut Devices,
    ) {
        if self.asked.take().is_some() {
            self.not_changed(problem);
        } else if self.handover.as_ref().is_some_and(|it| it.to == from) {
            self.stay(problem, devices);
        }
    }

    /// Another manager took over while this one was away.
    pub(super) fn overruled(&mut self, mut lost: Vec<String>) {
        self.handover = None;
        let more = lost.len().saturating_sub(MAX_LOST) as u16;
        lost.truncate(MAX_LOST);
        let event = DevicesEvent::Overruled { lost, more };
        self.acts.push(Act::Chat(event));
    }

    /// Whether this EvolOS has to find another manager: the active one, or one
    /// that became active without its knowledge.
    pub(super) fn looks(&self, devices: &Devices) -> bool {
        let has_others = devices.unit().is_some_and(|unit| unit.managers.len() > 1);
        self.has_network
            && (devices.is_passive() || has_others)
            && !self.searching
            && !self.lines.iter().any(|line| line.id < FIRST_ACCEPTED)
    }

    /// Calls the manager that is right, wherever it was found.
    pub(super) fn visit(&mut self, devices: &Devices, now: Duration) {
        if !self.looks(devices) {
            return;
        }
        let callees = self.callees(devices);
        if callees.is_empty() && !devices.is_passive() {
            self.failures = 0;
            self.looks_done += 1;
            let pause = FIRST_PAUSE * (2 << self.looks_done.min(5));
            self.due = now + pause.min(LOOK);
            return;
        }
        self.failures += 1;
        self.due = now + self.pause();
        // Each failure leads to the next one.
        let at = (self.failures as usize - 1) % callees.len().max(1);
        if let Some((to, callee)) = callees.get(at) {
            self.open(*to, Some(*callee), now);
        }
    }

    /// Everybody who can be the active manager, the most likely one first. What
    /// is found proves nothing, only the key does.
    fn callees(&self, devices: &Devices) -> Vec<(SocketAddr, Callee)> {
        let (Some(unit), Some(me)) = (devices.unit(), devices.me()) else {
            return Vec::new();
        };
        let number = unit.version.number;
        let mut all = Vec::new();
        for (found, at) in self.found.iter().filter(|(one, _)| one.id == unit.id) {
            let is_newer = found.number > number;
            for one in unit.managers.iter().filter(|one| one.key != me) {
                let is_active = one.key == unit.active;
                let can_be =
                    is_newer || found.number == number && (is_active || one.key.0 > unit.active.0);
                if can_be {
                    let callee = Callee {
                        key: one.key,
                        is_expected: is_active && !is_newer,
                    };
                    let order = (is_active == is_newer, at.is_ipv4());
                    all.push((order, (*at, callee)));
                }
            }
        }
        all.sort_by_key(|(order, _)| *order);
        all.into_iter().map(|(_, one)| one).collect()
    }
}
