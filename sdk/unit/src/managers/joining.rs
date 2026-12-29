//! How another EvolOS becomes a passive manager: one try that a person allows,
//! the same digits on both screens, and two people who agree.

use super::*;

impl<P: Part> Managers<P> {
    pub(super) fn join(&mut self, unit: [u8; 16], part: &P, me: Option<&Identity>, now: Duration) {
        self.stop_joining();
        if part.seat().unit().is_some() || !part.is_empty() {
            return self.failed(JoinProblem::NotEmpty);
        }
        if me.is_none() {
            return self.failed(JoinProblem::NoKey);
        }
        self.joining(Joining::Connecting);
        let places = self.places(unit);
        self.wanted = Some(Wanted { unit, places });
        self.try_next(now);
    }

    /// Where this unit was found, IPv6 last, because it is taken from the end.
    pub(super) fn places(&self, unit: [u8; 16]) -> Vec<SocketAddr> {
        let found = self.found.iter().filter(|(one, _)| one.id == unit);
        let mut places: Vec<SocketAddr> = found.map(|(_, at)| *at).collect();
        places.sort_by_key(SocketAddr::is_ipv6);
        places
    }

    /// Tries to join at the next address.
    pub(super) fn try_next(&mut self, now: Duration) {
        let Some(wanted) = &mut self.wanted else {
            return;
        };
        match wanted.places.pop() {
            Some(to) => self.open(to, None, now),
            None => {
                self.wanted = None;
                self.failed(JoinProblem::Unreachable);
            }
        }
    }

    pub(super) fn allow(&mut self, name: &str, part: &mut P, me: Option<&Identity>, now: Duration) {
        self.stop_joining();
        let Some(unit) = part.seat_mut().own_unit() else {
            return;
        };
        let Some(name) = unit_name(name) else {
            return self.failed(JoinProblem::Name);
        };
        if unit.members.all.len() >= evolos_protocol::MAX_MANAGERS {
            return self.failed(JoinProblem::Full);
        }
        if me.is_none() {
            return self.failed(JoinProblem::NoKey);
        }
        let until = now + PERMISSION;
        self.permission = Some(Permission { name, until });
        self.joining(Joining::Allowed);
    }

    pub(super) fn stop_joining(&mut self) {
        self.permission = None;
        self.wanted = None;
        let is_joining = |line: &Line| match &line.state {
            State::Opening(callee) => callee.is_none(),
            State::Open(open) => open.joins,
            State::Meeting { .. } | State::Comparing { .. } => true,
            _ => false,
        };
        for line in self.lines.extract_if(.., |line| is_joining(line)) {
            let close = UnitConnectionRequest::Close { id: line.id };
            self.acts.push(Act::Network(close));
        }
    }

    pub(super) fn same_digits(&mut self, part: &mut P, now: Duration) {
        let mut lines = self.lines.iter_mut();
        let found = lines.find_map(|line| match &mut line.state {
            State::Comparing {
                secured,
                here,
                there,
            } => Some((line.id, secured, here, *there)),
            _ => None,
        });
        let Some((id, secured, here, there)) = found else {
            return;
        };
        *here = true;
        let is_called = id >= FIRST_ACCEPTED;
        if is_called && there {
            return self.welcome(id, part, now);
        }
        // The active manager says it with the list.
        let message = (!is_called).then(|| secured.write(&Talk::Agreed));
        self.send(id, message);
        self.joining(Joining::OtherScreen);
    }

    /// Both people agreed, so the caller belongs to the unit.
    pub(super) fn welcome(&mut self, id: u32, part: &mut P, now: Duration) {
        let Some(line) = self.lines.iter_mut().find(|line| line.id == id) else {
            return;
        };
        let State::Comparing { secured, .. } = core::mem::replace(&mut line.state, State::Done)
        else {
            return;
        };
        let other = secured.other;
        let name = core::mem::take(&mut self.newcomer);
        let is_added = part
            .seat_mut()
            .own_unit()
            .map(|unit| unit.members.add(other, name));
        if is_added != Some(true) {
            self.close(id);
            return self.failed(JoinProblem::Full);
        }
        line.state = State::Open(Open::new(secured, false, now).into());
        line.heard = now;
        self.connected(id, other, part);
        // The caller counts on a list, also if it is not the newest any more.
        part.seat_mut().seen(other).has = None;
        self.joining(Joining::Joined);
    }

    /// The next step to the same digits.
    pub(super) fn meet(
        &mut self,
        id: u32,
        mut meeting: Meeting,
        message: &[u8],
        now: Duration,
    ) -> bool {
        let (met, last) = match meeting.receive(message) {
            Ok(Step::Send(next)) => {
                self.send(id, [frame(&next)]);
                let state = State::Meeting {
                    meeting: meeting.into(),
                    is_answered: true,
                };
                self.set(id, state);
                return true;
            }
            Ok(Step::Met(met, last)) => (met, last),
            Err(_) => {
                self.set(
                    id,
                    State::Meeting {
                        meeting: meeting.into(),
                        is_answered: true,
                    },
                );
                return false;
            }
        };
        self.send(id, last.map(|last| frame(&last)));
        let Met {
            connection,
            other,
            digits,
        } = met;
        let state = State::Comparing {
            secured: Secured::new(connection, PublicKey(other)),
            here: false,
            there: false,
        };
        self.set(id, state);
        if let Some(line) = self.lines.iter_mut().find(|line| line.id == id) {
            // People are slower than programs.
            line.since = now;
        }
        self.joining(Joining::Digits(digits));
        true
    }

    /// Something arrives while the people compare the digits.
    pub(super) fn compared(
        &mut self,
        id: u32,
        (mut secured, here, there): (Secured, bool, bool),
        message: &[u8],
        part: &mut P,
        now: Duration,
    ) -> bool {
        let is_called = id >= FIRST_ACCEPTED;
        match secured.read(message) {
            Heard::Talk(Talk::Agreed) if is_called && !there => {
                let there = true;
                let state = State::Comparing {
                    secured,
                    here,
                    there,
                };
                self.set(id, state);
                if here {
                    self.welcome(id, part, now);
                }
                true
            }
            // Before the person here has agreed, nobody can send a list.
            Heard::Talk(Talk::List(size)) if !is_called && here => {
                let mut open = Open::new(secured, true, now);
                open.arriving = Arriving::new(size, P::MOST).map(|list| (What::List, list));
                let is_fine = open.arriving.is_some();
                self.set(id, State::Open(open.into()));
                is_fine
            }
            _ => {
                let state = State::Comparing {
                    secured,
                    here,
                    there,
                };
                self.set(id, state);
                false
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::tests::Home;

    /// Until both people have agreed, it can be anybody, so nothing is skipped.
    #[test]
    fn an_unknown_message_ends_the_comparison() {
        for (from, to) in [(0, 1), (1, 0)] {
            for has_agreed in [false, true] {
                let mut home = Home::founded(2);
                home.compare(1);
                if has_agreed {
                    home.order(to, Order::SameDigits);
                }
                let mut lines = home.pcs[from].managers.lines.iter_mut();
                let sent = lines.find_map(|line| match &mut line.state {
                    State::Comparing { secured, .. } => {
                        Some((line.id, secured.encrypt(&[99, 1, 2])))
                    }
                    _ => None,
                });
                let (id, data) = sent.unwrap();
                let send = UnitConnectionRequest::Send { id, data };
                home.carry(from, Vec::from([Act::Network(send)]));
                home.deliver();
                for pc in &home.pcs {
                    assert!(pc.managers.lines.is_empty());
                    let failed = |news: &News| matches!(news, News::Joining(Joining::Failed(_)));
                    assert!(pc.news.iter().any(failed));
                }
                for pc in [0, 1] {
                    home.order(pc, Order::SameDigits);
                }
                home.pass(4);
                assert_eq!(home.texts(), ["milk", ""]);
                let unit = home.pcs[0].note.seat.unit().unwrap();
                assert_eq!(unit.members.all.len(), 1);
            }
        }
    }
}
