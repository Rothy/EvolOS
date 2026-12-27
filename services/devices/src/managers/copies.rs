//! How the passive managers get the list of the active one. It is always sent as
//! a whole, so there is nothing to merge.

use super::*;

impl Managers {
    /// Only one line for each manager. The newest one counts.
    pub(super) fn connected(&mut self, id: u32, other: PublicKey, devices: &mut Devices) {
        let is_old = |line: &Line| line.id != id && line.other() == Some(other);
        for line in self.lines.extract_if(.., |line| is_old(line)) {
            let close = UnitConnectionRequest::Close { id: line.id };
            self.acts.push(Act::Network(close));
        }
        devices.seen(other).contact = Contact::Connected;
    }

    /// This manager no longer belongs to the unit.
    pub(super) fn end_with(&mut self, key: PublicKey) {
        for line in self.lines.extract_if(.., |line| line.other() == Some(key)) {
            let close = UnitConnectionRequest::Close { id: line.id };
            self.acts.push(Act::Network(close));
        }
    }

    pub(super) fn have(&self, devices: &Devices) -> Talk {
        Talk::Have {
            version: devices.unit().map(|unit| unit.version),
            cannot_save: self.cannot_save,
        }
    }

    pub(super) fn talk(
        &mut self,
        id: u32,
        mut open: Box<Open>,
        message: &[u8],
        devices: &mut Devices,
        now: Duration,
    ) -> bool {
        let other = open.secured.other;
        let talk = open.secured.read(message);
        let is_active = id >= FIRST_ACCEPTED;
        let is_fine = match talk {
            Some(Talk::Have {
                version,
                cannot_save,
            }) if is_active => {
                open.leaving.take_if(|list| list.is_sent());
                let seen = devices.seen(other);
                (seen.has, seen.cannot_save) = (version, cannot_save);
                // Otherwise the list follows.
                if version == devices.shared().map(|(newest, _)| newest) {
                    let newest = open.secured.write(&Talk::Newest);
                    let known = Talk::Known(devices.known(other));
                    self.send(id, [newest, open.secured.write(&known)]);
                }
                true
            }
            Some(Talk::More) if is_active => {
                let parts = open.leaving.as_mut().map(Leaving::next);
                for part in parts.into_iter().flatten() {
                    let part = open.secured.write(&part);
                    self.send(id, [part]);
                }
                true
            }
            Some(Talk::Leave) if is_active => {
                if let Some(unit) = devices.own_unit() {
                    unit.remove(other);
                }
                false
            }
            Some(Talk::AskLead) if is_active => {
                self.set(id, State::Open(open));
                if let Err(problem) = self.begin(other, devices, now) {
                    self.write(id, &Talk::NotNow(problem));
                }
                return true;
            }
            Some(Talk::Leads(number)) if is_active => self.step_down(other, number, devices, now),
            Some(Talk::NotNow(problem)) => {
                self.not_now(other, problem, devices);
                true
            }
            Some(Talk::Known(known)) if !is_active => {
                if let Some(me) = devices.me() {
                    devices.seen(me).known = known;
                }
                true
            }
            Some(Talk::Lead(version)) if !is_active => {
                self.set(id, State::Open(open));
                let answer = self.asked_to_lead(version, other, devices, now);
                self.write(id, &answer);
                return true;
            }
            Some(Talk::Newest) if !is_active => {
                self.failures = 0;
                true
            }
            Some(Talk::List(size)) if !is_active => {
                open.arriving = Arriving::new(size);
                open.arriving.is_some()
            }
            Some(Talk::Part(part)) if !is_active => {
                match open.arriving.as_mut().and_then(|list| list.add(&part)) {
                    Some(Arrived::Part) => true,
                    Some(Arrived::Window) => {
                        let more = open.secured.write(&Talk::More);
                        self.send(id, [more]);
                        true
                    }
                    Some(Arrived::Whole(list)) => {
                        open.arriving = None;
                        self.take_list(id, &mut open, &list, devices, now)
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
        devices: &mut Devices,
        now: Duration,
    ) -> bool {
        let other = open.secured.other;
        let unit = match &self.wanted {
            Some(wanted) => Some(wanted.unit),
            None => devices.unit().map(|unit| unit.id),
        };
        let taken = unit.map(|unit| devices.adopt(list, other, unit, now));
        let Some(Ok((outputs, overruled))) = taken else {
            return false;
        };
        self.acts.push(Act::List(outputs));
        if let Some(Overruled(lost)) = overruled {
            self.overruled(lost);
        }
        let have = open.secured.write(&self.have(devices));
        self.send(id, [have]);
        if core::mem::take(&mut open.joins) {
            self.wanted = None;
            self.connected(id, other, devices);
            self.joining(Joining::Joined);
        }
        true
    }

    /// Sends the list to those who do not have the newest one.
    pub(super) fn share(&mut self, devices: &mut Devices) {
        let Some((version, list)) = devices.shared() else {
            return;
        };
        let list = list.to_vec();
        let mut messages = Vec::new();
        for line in &mut self.lines {
            let State::Open(open) = &mut line.state else {
                continue;
            };
            let has = devices.seen(open.secured.other).has;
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
    pub(super) fn pulse(&mut self, devices: &Devices, now: Duration) {
        let have = self.have(devices);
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
