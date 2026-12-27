//! How another EvolOS becomes a passive manager: one try that a person allows,
//! the same digits on both screens, and two people who agree.

use super::*;

impl Managers {
    pub(super) fn join(
        &mut self,
        unit: [u8; 16],
        devices: &Devices,
        me: Option<&Identity>,
        now: Duration,
    ) {
        self.stop_joining();
        if devices.unit().is_some() || devices.count() > 0 {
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

    pub(super) fn allow(
        &mut self,
        name: &str,
        devices: &mut Devices,
        me: Option<&Identity>,
        now: Duration,
    ) {
        self.stop_joining();
        let Some(unit) = devices.own_unit() else {
            return;
        };
        let Some(name) = unit_name(name) else {
            return self.failed(JoinProblem::Name);
        };
        if unit.managers.len() >= evolos_protocol::MAX_MANAGERS {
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

    pub(super) fn same_digits(&mut self, devices: &mut Devices, now: Duration) {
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
            return self.welcome(id, devices, now);
        }
        // The active manager says it with the list.
        let message = (!is_called).then(|| secured.write(&Talk::Agreed));
        self.send(id, message);
        self.joining(Joining::OtherScreen);
    }

    /// Both people agreed, so the caller belongs to the unit.
    pub(super) fn welcome(&mut self, id: u32, devices: &mut Devices, now: Duration) {
        let Some(line) = self.lines.iter_mut().find(|line| line.id == id) else {
            return;
        };
        let State::Comparing { secured, .. } = core::mem::replace(&mut line.state, State::Done)
        else {
            return;
        };
        let other = secured.other;
        let name = core::mem::take(&mut self.newcomer);
        let is_added = devices.own_unit().map(|unit| unit.add(other, name));
        if is_added != Some(true) {
            self.close(id);
            return self.failed(JoinProblem::Full);
        }
        line.state = State::Open(Open::new(secured, false, now).into());
        line.heard = now;
        self.connected(id, other, devices);
        // The caller counts on a list, also if it is not the newest any more.
        devices.seen(other).has = None;
        devices.ask_owners();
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
        devices: &mut Devices,
        now: Duration,
    ) -> bool {
        let is_called = id >= FIRST_ACCEPTED;
        match secured.read(message) {
            Some(Talk::Agreed) if is_called && !there => {
                let there = true;
                let state = State::Comparing {
                    secured,
                    here,
                    there,
                };
                self.set(id, state);
                if here {
                    self.welcome(id, devices, now);
                }
                true
            }
            // Before the person here has agreed, nobody can send a list.
            Some(Talk::List(size)) if !is_called && here => {
                let mut open = Open::new(secured, true, now);
                open.arriving = Arriving::new(size);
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
