//! How another manager becomes the active one: planned, with both of them, or
//! by a person if the active one is gone. A higher number always counts, so two
//! that both believe to be active find out who is right.

use super::*;
use evolos_protocol::ChangeProblem;

/// Orders that are on their way to devices are finished until then.
const FINISHING: Duration = Duration::from_secs(10);
/// Until the next one has said that it is active.
const ANSWER: Duration = Duration::from_secs(10);
/// So long, the next one waits at most for its own stick. The active one waits for
/// [`ANSWER`], and has to hear in time.
const SAVING: Duration = Duration::from_secs(5);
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

/// The active manager wants this one to take its place.
pub(super) struct Promotion {
    line: u32,
    version: Version,
    pub until: Duration,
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

    /// This one may be the active manager already.
    pub fn is_sent_to(&self, key: PublicKey) -> bool {
        self.is_sent && self.to == key
    }
}

impl<P: Part> Managers<P> {
    fn changing(&mut self, changing: Changing) {
        self.acts.push(Act::News(News::Changing(changing)));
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
    pub(super) fn change_active(&mut self, to: PublicKey, part: &mut P, now: Duration) {
        if !part.seat().is_passive() {
            match self.begin(to, part, now) {
                Ok(()) => self.changing(Changing::Waiting),
                Err(problem) => self.not_changed(problem),
            }
            return;
        }
        let active = part.seat().unit().map(|unit| unit.role.active);
        let line = active.and_then(|active| self.line_to(active, false));
        if part.seat().me() != Some(to) {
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
        part: &mut P,
        now: Duration,
    ) -> Result<(), ChangeProblem> {
        if part.seat_mut().own_unit().is_none() || self.line_to(to, true).is_none() {
            return Err(ChangeProblem::NotConnected);
        }
        let newest = part.seat().shared().map(|(version, _)| version);
        let seen = *part.seat_mut().seen(to);
        if seen.cannot_save {
            return Err(ChangeProblem::CannotSave);
        }
        if self.handover.is_some() || newest.is_none() || seen.has != newest {
            return Err(ChangeProblem::NotReady);
        }
        part.seat_mut().pause(true);
        self.handover = Some(Handover {
            to,
            until: now + FINISHING,
            is_sent: false,
        });
        Ok(())
    }

    /// The next manager may be the active one already, and gets nothing new from here.
    pub fn may_be_replaced(&self) -> bool {
        self.handover.as_ref().is_some_and(|it| it.is_sent)
    }

    /// The next step of a handover, or its end.
    pub(super) fn hand_over(&mut self, part: &mut P, now: Duration) {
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
                self.lead(part, 2, now);
                self.not_changed(ChangeProblem::NoAnswer);
            }
            return;
        }
        let newest = part.seat().shared().map(|(version, _)| version);
        let is_ready =
            newest.is_some() && part.seat_mut().seen(to).has == newest && !part.has_orders();
        // What was wanted last goes along.
        let lacks_copy = line.is_some_and(|id| self.lacks_copy(id, part));
        match (line, newest) {
            (Some(id), Some(version)) if is_ready && !lacks_copy => {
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
                self.stay(problem, part);
            }
        }
    }

    /// Nothing happened, so the active manager goes on as before.
    fn stay(&mut self, problem: ChangeProblem, part: &mut P) {
        self.handover = None;
        part.seat_mut().pause(false);
        self.not_changed(problem);
    }

    /// This EvolOS is the active manager, with a number that is higher by `step`.
    fn lead(&mut self, part: &mut P, step: u32, now: Duration) {
        let number = part.seat().unit().map(|unit| unit.role.version.number);
        if let (Some(me), Some(number)) = (part.seat().me(), number) {
            let mut stamp = [0; 4];
            // Without it, only two that take over at once matter.
            (self.random)(&mut stamp);
            let stamp = u32::from_be_bytes(stamp);
            part.seat_mut().lead(me, number.saturating_add(step), stamp);
        }
        self.handover = None;
        self.asked = None;
        self.failures = 0;
        self.looks_done = 0;
        self.due = now;
        for other in self.lines.iter().filter_map(Line::other) {
            part.seat_mut().seen(other).contact = Contact::Connected;
        }
    }

    /// A person says that the active manager is gone.
    pub(super) fn take_over(&mut self, part: &mut P, now: Duration) {
        let active = part.seat().unit().map(|unit| unit.role.active);
        let Some(active) = active.filter(|_| part.seat().is_passive()) else {
            return;
        };
        if self.line_to(active, false).is_some() {
            return self.not_changed(ChangeProblem::StillThere);
        }
        self.end_calls();
        self.lead(part, 1, now);
        self.changing(Changing::Done);
    }

    /// Whom this EvolOS was calling, to become a passive manager. A direct call goes on.
    fn end_calls(&mut self) {
        let is_over = |line: &Line| line.id < FIRST_ACCEPTED && !line.is_direct();
        for line in self.lines.extract_if(.., |line| is_over(line)) {
            let close = UnitConnectionRequest::Close { id: line.id };
            self.acts.push(Act::Network(close));
        }
    }

    /// The active manager wants this one to take its place.
    pub(super) fn promote(&mut self, line: u32, version: Version, part: &mut P, now: Duration) {
        let until = now + SAVING;
        self.promotion = Some(Promotion {
            line,
            version,
            until,
        });
        self.answer_promotion(part, now);
    }

    /// Whether [`Managers::is_saving`] has to be known now.
    pub fn waits_for_stick(&self) -> bool {
        self.promotion.is_some()
    }

    /// After a power cut, this one would be the active one with what its stick has. So it
    /// first gets there what the last one has confirmed.
    pub(super) fn answer_promotion(&mut self, part: &mut P, now: Duration) {
        let waits = self.is_saving && !self.cannot_save;
        let ready = |it: &mut Promotion| !waits || now >= it.until;
        let Some(Promotion { line, version, .. }) = self.promotion.take_if(ready) else {
            return;
        };
        let mut lines = self.lines.iter();
        // Without the line, the other one stays the active manager.
        if let Some(from) = lines.find(|it| it.id == line).and_then(Line::other) {
            let answer = self.asked_to_lead(version, from, part, now);
            self.write(line, &answer);
        }
    }

    fn asked_to_lead(
        &mut self,
        version: Version,
        from: PublicKey,
        part: &mut P,
        now: Duration,
    ) -> Talk {
        let unit = part.seat().unit();
        let is_right =
            unit.is_some_and(|unit| unit.role.active == from && unit.role.version == version);
        if !is_right {
            return Talk::NotNow(ChangeProblem::NotReady);
        }
        if self.cannot_save {
            return Talk::NotNow(ChangeProblem::CannotSave);
        }
        self.lead(part, 1, now);
        self.changing(Changing::Done);
        Talk::Leads(version.number.saturating_add(1))
    }

    /// The other one is active now, so this one becomes passive.
    pub(super) fn step_down(
        &mut self,
        from: PublicKey,
        number: u32,
        part: &mut P,
        now: Duration,
    ) -> bool {
        let is_right = self
            .handover
            .as_ref()
            .is_some_and(|it| it.is_sent && it.to == from)
            && part
                .seat()
                .unit()
                .is_some_and(|unit| unit.role.version.number.checked_add(1) == Some(number));
        if is_right {
            self.handover = None;
            // Not what the other one has, so that its list comes.
            part.seat_mut().lead(from, number, 0);
            self.failures = 0;
            self.due = now + FIRST_PAUSE;
            self.changing(Changing::Done);
        }
        is_right
    }

    /// The other side cannot do it now.
    pub(super) fn not_now(&mut self, from: PublicKey, problem: ChangeProblem, part: &mut P) {
        if self.asked.take().is_some() {
            self.not_changed(problem);
        } else if self.handover.as_ref().is_some_and(|it| it.to == from) {
            self.stay(problem, part);
        }
    }

    /// Another manager took over while this one was away.
    pub(super) fn overruled(&mut self, mut lost: Vec<String>) {
        self.handover = None;
        let more = lost.len().saturating_sub(MAX_LOST) as u16;
        lost.truncate(MAX_LOST);
        self.acts.push(Act::News(News::Overruled { lost, more }));
    }

    /// Whether this EvolOS has to find another manager: the active one, or one
    /// that became active without its knowledge.
    pub(super) fn looks(&self, part: &P) -> bool {
        let has_others = part
            .seat()
            .unit()
            .is_some_and(|unit| unit.members.all.len() > 1);
        self.has_network
            && (part.seat().is_passive() || has_others)
            && !self.searching
            && !self
                .lines
                .iter()
                .any(|line| line.id < FIRST_ACCEPTED && !line.is_direct())
    }

    /// Calls the manager that is right, wherever it was found.
    pub(super) fn visit(&mut self, part: &P, now: Duration) {
        if !self.looks(part) {
            return;
        }
        let callees = self.callees(part);
        if callees.is_empty() && !part.seat().is_passive() {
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
    fn callees(&self, part: &P) -> Vec<(SocketAddr, Callee)> {
        let (Some(unit), Some(me)) = (part.seat().unit(), part.seat().me()) else {
            return Vec::new();
        };
        let number = unit.role.version.number;
        let mut all = Vec::new();
        for (found, at) in self
            .found
            .iter()
            .filter(|(one, _)| one.id == unit.members.id)
        {
            let is_newer = found.number > number;
            for one in unit.members.all.iter().filter(|one| one.key != me) {
                let is_active = one.key == unit.role.active;
                let can_be = is_newer
                    || found.number == number && (is_active || one.key.0 > unit.role.active.0);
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
