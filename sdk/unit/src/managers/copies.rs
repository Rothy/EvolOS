//! How the passive managers get the list of the active one. It is always sent as
//! a whole, so there is nothing to merge.

use super::{parts::is_with_active, *};
use crate::{follower::Follower, talk::KNOWS_PARTS};

impl<P: Part> Managers<P> {
    /// Only one line for each manager. The newest one counts.
    pub(super) fn connected(&mut self, id: u32, other: PublicKey, part: &mut P) {
        let is_old = |line: &Line| line.id != id && line.other() == Some(other);
        for line in self.lines.extract_if(.., |line| is_old(line)) {
            let close = UnitConnectionRequest::Close { id: line.id };
            self.acts.push(Act::Network(close));
        }
        part.seat_mut().seen(other).contact = Contact::Connected;
    }

    /// This manager no longer belongs to the unit.
    pub(super) fn end_with(&mut self, key: PublicKey) {
        for line in self.lines.extract_if(.., |line| line.other() == Some(key)) {
            let close = UnitConnectionRequest::Close { id: line.id };
            self.acts.push(Act::Network(close));
        }
    }

    pub(super) fn have(&self, part: &P) -> Talk {
        Talk::Have {
            version: part.seat().unit().map(|unit| unit.role.version),
            cannot_save: self.cannot_save,
        }
    }

    pub(super) fn talk(
        &mut self,
        id: u32,
        mut open: Box<Open>,
        message: &[u8],
        part: &mut P,
        now: Duration,
    ) -> bool {
        let other = open.secured.other;
        let talk = match open.secured.read(message) {
            Heard::Talk(talk) => Some(talk),
            // From a newer EvolOS, which does without an answer.
            Heard::Unknown => {
                self.set(id, State::Open(open));
                return true;
            }
            Heard::Broken => None,
        };
        if talk.is_some() {
            self.is_there(id, other, part);
        }
        let is_active = id >= FIRST_ACCEPTED;
        let is_fine = match talk {
            // Only a sign, so it says nothing about the list.
            Some(Talk::Have {
                version: Some(KNOWS_PARTS),
                ..
            }) if is_active => {
                open.parts.is_known = true;
                true
            }
            Some(Talk::Have {
                version,
                cannot_save,
            }) if is_active => {
                open.leaving.take_if(|list| list.is_sent());
                open.parts.has_answered = true;
                let seen = part.seat_mut().seen(other);
                (seen.has, seen.cannot_save) = (version, cannot_save);
                // Otherwise the list follows.
                if version == part.seat().shared().map(|(newest, _)| newest) {
                    let newest = open.secured.write(&Talk::Newest);
                    let known = Talk::Known(part.known(other));
                    self.send(id, [newest, open.secured.write(&known)]);
                }
                true
            }
            Some(Talk::More) if is_active => {
                let parts = open.leaving.as_mut().map(Leaving::next);
                for piece in parts.into_iter().flatten() {
                    let piece = open.secured.write(&piece);
                    self.send(id, [piece]);
                }
                true
            }
            Some(Talk::Leave) if is_active => {
                part.seat_mut().remove(other);
                false
            }
            Some(Talk::AskLead) if is_active => {
                self.set(id, State::Open(open));
                if let Err(problem) = self.begin(other, part, now) {
                    self.write(id, &Talk::NotNow(problem));
                }
                return true;
            }
            Some(Talk::Leads(number)) if is_active => self.step_down(other, number, part, now),
            Some(Talk::Message(name, data)) => {
                self.hear_message((id, &open), (name, data), part);
                true
            }
            Some(Talk::NotNow(problem)) => {
                self.not_now(other, problem, part);
                true
            }
            Some(Talk::Known(known)) if !is_active => {
                if let Some(me) = part.seat().me() {
                    part.seat_mut().seen(me).known = known;
                }
                true
            }
            Some(Talk::Lead(version)) if !is_active => {
                self.set(id, State::Open(open));
                let answer = self.asked_to_lead(version, other, part, now);
                self.write(id, &answer);
                return true;
            }
            Some(Talk::Newest) if !is_active => {
                self.failures = 0;
                true
            }
            Some(Talk::List(size)) if !is_active => {
                open.arriving = Arriving::new(size, P::MOST).map(|list| (What::List, list));
                open.arriving.is_some()
            }
            Some(Talk::Copy(PartName::Automation, size))
                if !is_active && is_with_active(part.seat(), id, other) =>
            {
                open.arriving = Arriving::new(size, Follower::MOST).map(|copy| (What::Copy, copy));
                open.arriving.is_some()
            }
            Some(Talk::Part(piece)) if !is_active => {
                let arriving = open.arriving.as_mut();
                match arriving.and_then(|(what, all)| Some((what, all.add(&piece)?))) {
                    Some((_, Arrived::Part)) => true,
                    Some((_, Arrived::Window)) => {
                        let more = open.secured.write(&Talk::More);
                        self.send(id, [more]);
                        true
                    }
                    Some((What::List, Arrived::Whole(list))) => {
                        open.arriving = None;
                        self.take_list(id, &mut open, &list, part, now)
                    }
                    Some((What::Copy, Arrived::Whole(copy))) => {
                        open.arriving = None;
                        self.take_copy(id, &mut open, &copy, part);
                        true
                    }
                    None => false,
                }
            }
            _ => false,
        };
        self.set(id, State::Open(open));
        is_fine
    }

    /// The copy is here as a whole.
    pub(super) fn take_list(
        &mut self,
        id: u32,
        open: &mut Open,
        list: &[u8],
        part: &mut P,
        now: Duration,
    ) -> bool {
        let other = open.secured.other;
        let unit = match &self.wanted {
            Some(wanted) => Some(wanted.unit),
            None => part.seat().unit().map(|unit| unit.members.id),
        };
        let taken = unit.map(|unit| part.adopt(list, other, unit, now));
        let Some(Ok((outputs, overruled))) = taken else {
            return false;
        };
        self.acts.push(Act::Changed(outputs));
        if let Some(lost) = overruled {
            self.overruled(lost);
        }
        let joins = core::mem::take(&mut open.joins);
        let knows = joins.then(|| open.secured.write(&self.knows_parts()));
        self.send(id, knows);
        let have = open.secured.write(&self.have(part));
        self.send(id, [have]);
        if joins {
            self.wanted = None;
            self.connected(id, other, part);
            self.joining(Joining::Joined);
        }
        true
    }

    /// Sends the list to those who do not have the newest one.
    pub(super) fn share(&mut self, part: &mut P) {
        let Some((version, list)) = part.seat().shared() else {
            return;
        };
        let list = list.to_vec();
        let mut messages = Vec::new();
        for line in &mut self.lines {
            let State::Open(open) = &mut line.state else {
                continue;
            };
            let has = part.seat_mut().seen(open.secured.other).has;
            if line.id < FIRST_ACCEPTED || open.leaving.is_some() || has == Some(version) {
                continue;
            }
            let (mut leaving, size) = Leaving::new(&list);
            for talk in [size].into_iter().chain(leaving.next()) {
                messages.push((line.id, open.secured.write(&talk)));
            }
            open.leaving = Some(leaving);
        }
        for (id, message) in messages {
            self.send(id, [message]);
        }
    }

    /// The passive manager says what it has.
    pub(super) fn pulse(&mut self, part: &P, now: Duration) {
        let have = self.have(part);
        let mut messages = Vec::new();
        for line in &mut self.lines {
            if let State::Open(open) = &mut line.state
                && line.id < FIRST_ACCEPTED
                && open.arriving.is_none()
                && now >= open.pulse
            {
                open.pulse = now + PULSE;
                messages.push((line.id, open.secured.write(&have)));
            }
        }
        for (id, message) in messages {
            self.send(id, [message]);
        }
    }
}
