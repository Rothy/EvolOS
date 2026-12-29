//! Where Automation runs, and which way its wishes go. Usually, that is where the
//! devices are managed: docs/adr/0056-automation-beside-devices.md

use alloc::{collections::VecDeque, vec::Vec};
use core::time::Duration;
use evolos_device::PublicKey;
use evolos_protocol::{
    ControlEvent, ControlRequest, DeviceProblem, DevicesEvent, MAX_TEXT, Question, STATE_FORM,
};
use evolos_unit::{MOST_MESSAGE, Part, Seat};
use serde::{Deserialize, Serialize};

use crate::{
    control::Control,
    devices::{Devices, Output},
    guest::Guest,
    host::{Host, Visit},
    keeper::{Keeper, Parts, in_parts},
};

/// The stick and all copies get a new state at most that often.
const TO_THE_STICK: Duration = Duration::from_secs(10);
/// On the way to the active manager, a state may come more often. The next one gets
/// it as often during a handover, but has to confirm each copy before that ends.
const TO_THE_LEADER: Duration = Duration::from_secs(2);

/// Follows from the unit and the record of the [`Seat`], so it is never saved.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Place {
    /// With the devices, or without a unit.
    Here,
    /// The devices are here, but this member runs Automation.
    There(PublicKey),
    /// Automation is here, and this active manager has the devices.
    Through(PublicKey),
    /// This EvolOS has neither of them.
    Elsewhere,
}

impl Place {
    fn of(seat: &Seat) -> Place {
        let active = seat.unit().map(|unit| unit.role.active);
        match (active, seat.runs_on()) {
            (Some(active), _) if seat.is_passive() => match seat.runs_here() {
                true => Place::Through(active),
                false => Place::Elsewhere,
            },
            (Some(_), Some(other)) if !seat.runs_here() => Place::There(other),
            _ => Place::Here,
        }
    }

    fn has_devices(self) -> bool {
        matches!(self, Place::Here | Place::There(_))
    }

    fn is_through(self) -> bool {
        matches!(self, Place::Through(_))
    }
}

/// What has to happen because of Automation.
#[derive(Debug, Default)]
pub struct Results {
    pub outputs: Vec<Output>,
    /// To Automation on this other EvolOS.
    pub messages: Vec<(PublicKey, Vec<u8>)>,
    /// For the log.
    pub notes: Vec<&'static str>,
}

impl Results {
    pub fn say(&mut self, to: PublicKey, message: &impl Serialize) {
        let message = postcard::to_allocvec(message).expect("a message can always be written");
        debug_assert!(message.len() <= MOST_MESSAGE);
        self.messages.push((to, message));
    }
}

impl From<Vec<Output>> for Results {
    fn from(outputs: Vec<Output>) -> Results {
        Results {
            outputs,
            ..Results::default()
        }
    }
}

pub struct Automation {
    /// The list and the record of Automation were read from the stick, or cannot be.
    has_list: bool,
    has_record: bool,
    /// `None` until both are known.
    place: Option<Place>,
    /// The cell `automate` is there.
    is_connected: bool,
    control: Control,
    guest: Guest,
    host: Host,
    keeper: Keeper,
    /// Of the state that Automation here is sending.
    parts: Parts,
    /// What Automation heard so far came from somewhere else.
    is_moved: bool,
    /// The state for it, in parts.
    state: VecDeque<ControlEvent>,
    /// It is active as far as it knows, and got the state with that.
    is_told: bool,
    is_paused: bool,
    /// No handover makes a state leave at once before that.
    hurry_at: Duration,
}

impl Automation {
    pub fn new() -> Self {
        Automation {
            has_list: false,
            has_record: false,
            place: None,
            is_connected: false,
            control: Control::default(),
            guest: Guest::new(),
            host: Host::default(),
            keeper: Keeper::default(),
            parts: Parts::default(),
            is_moved: false,
            state: VecDeque::new(),
            is_told: false,
            is_paused: false,
            hurry_at: Duration::ZERO,
        }
    }

    pub fn list_read(&mut self) {
        self.has_list = true;
    }

    /// Also if the stick has no record that can be read.
    pub fn record_read(&mut self) {
        self.has_record = true;
    }

    /// The first record is here. It may be late, and then Automation has to know what
    /// is in it. What it said until now is only about what happened since the start,
    /// so it must not replace the rest.
    pub fn record_came(&mut self, devices: &mut Devices) -> Results {
        self.record_read();
        self.keeper = Keeper::default();
        self.parts.drop_begun();
        let before = self.place;
        let results = self.look(devices);
        if self.place == before {
            self.tell_state(devices);
        }
        results
    }

    /// Somebody has left the unit who may have left a state here that Automation
    /// cannot read. It never writes over such a one, so it would remember nothing any
    /// more.
    pub fn member_left(&mut self, devices: &mut Devices) {
        let record = devices.seat().follower();
        let is_foreign = record.is_some_and(|record| !is_readable(record.state()));
        if self.place == Some(Place::Here) && is_foreign {
            devices.seat_mut().keep(Vec::new());
            self.tell_state(devices);
        }
    }

    /// Whether its wishes go to another EvolOS.
    pub fn is_through(&self) -> bool {
        self.place.is_some_and(Place::is_through)
    }

    /// Looks where Automation runs now. Whatever was open at the old place ends.
    pub fn look(&mut self, devices: &mut Devices) -> Results {
        let seat = devices.seat();
        // A copy can come before the own record was read.
        let is_known = self.has_list && (self.has_record || seat.follower().is_some());
        let new = Place::of(seat);
        if !is_known || self.place == Some(new) {
            return Results::default();
        }
        let old = self.place.replace(new);
        let mut results = Results::default();
        results.notes.extend(note(new, old, seat));
        self.move_state(old, new, devices);
        self.guest.end(devices);
        results.outputs.extend(self.host.end());
        if new.is_through() {
            results.outputs.extend(self.control.lost(devices));
        } else {
            self.control.serve(new == Place::Here, devices);
            if old.is_some_and(Place::is_through) && self.is_connected {
                results.outputs.extend(self.control.connected(devices));
            }
        }
        self.is_moved |= new.is_through() || old.is_some_and(Place::is_through);
        results
    }

    /// What Automation has to remember goes along with it.
    fn move_state(&mut self, old: Option<Place>, new: Place, devices: &mut Devices) {
        if new.is_through() && old.is_some_and(Place::is_through) {
            // The next active manager gets it.
            return;
        }
        // Those of a unit that this EvolOS has left are about things that stay there.
        let has_left = old.is_some_and(Place::is_through) && devices.unit().is_none();
        if new.has_devices()
            && !has_left
            && let Some(newest) = self.keeper.newest()
        {
            devices.seat_mut().keep(newest.into());
        }
        self.keeper = Keeper::default();
        self.parts.drop_begun();
    }

    pub fn connected(&mut self, devices: &mut Devices) -> Vec<Output> {
        let mut outputs = self.lost(devices);
        self.is_connected = true;
        self.is_moved = self.is_through();
        if !self.is_through() {
            outputs.extend(self.control.connected(devices));
        }
        outputs
    }

    pub fn lost(&mut self, devices: &mut Devices) -> Vec<Output> {
        self.is_connected = false;
        self.is_told = false;
        self.state.clear();
        self.parts = Parts::default();
        let mut outputs = self.control.lost(devices);
        outputs.extend(self.host.end());
        outputs
    }

    fn runs_here(&self) -> bool {
        matches!(self.place, Some(Place::Here | Place::Through(_)))
    }

    /// Whether Automation may ask for more.
    pub fn hears(&self) -> bool {
        match self.place {
            Some(Place::Through(_)) => self.is_connected && self.host.hears(),
            _ => self.control.hears(),
        }
    }

    /// The next message for Automation. Asked for only while it reads.
    pub fn next(&mut self, devices: &Devices) -> Option<ControlEvent> {
        let place = self.place.filter(|_| self.is_connected)?;
        if let Some(part) = self.state.pop_front() {
            return Some(part);
        }
        if core::mem::take(&mut self.is_moved) {
            self.is_told = false;
            return Some(ControlEvent::Away);
        }
        let event = match place {
            Place::Through(_) => self.host.next(),
            _ => self.control.next(devices),
        };
        if let Some(ControlEvent::Active(is_active)) = event {
            self.is_told = is_active;
            if is_active {
                self.give_state(devices);
            }
        }
        event
    }

    fn give_state(&mut self, devices: &Devices) {
        let record = devices.seat().follower();
        let record = record.map_or(&[][..], |record| record.state());
        if self.is_through() {
            // The other side may have lost what it got last.
            self.keeper.repeat(record);
        }
        let state = self.keeper.newest().unwrap_or(record);
        if !state.is_empty() {
            self.state = events(state).collect();
        }
    }

    /// The state is another one than Automation heard. One that it did not hear yet
    /// comes with the word that it is active.
    fn tell_state(&mut self, devices: &Devices) {
        if self.is_told {
            let record = devices.seat().follower();
            let record = record.map_or(&[][..], |record| record.state());
            let state = self.keeper.newest().unwrap_or(record);
            self.state.extend(events(state));
        }
    }

    pub fn ask(
        &mut self,
        request: ControlRequest,
        devices: &mut Devices,
        now: Duration,
    ) -> Results {
        match request {
            ControlRequest::Keep { data, last } => {
                // The parts count from the first one, wherever Automation runs.
                let state = self.parts.add(&data, last);
                let can_be_kept = |state: &Vec<u8>| self.runs_here() && is_readable(state);
                if let Some(state) = state.filter(can_be_kept) {
                    self.keeper.add(state);
                }
                Results::default()
            }
            ControlRequest::Switch { id, thing, on } => match self.place {
                Some(Place::Through(leader)) => self.host.wish(id, thing, on, leader),
                _ => self.control.wish(id, thing, on, devices, now).into(),
            },
        }
    }

    /// What the person here said. A question of another EvolOS has a number that
    /// belongs to nothing here.
    pub fn answer(
        &mut self,
        number: u32,
        agreed: bool,
        devices: &mut Devices,
        now: Duration,
    ) -> Results {
        match self.place {
            Some(Place::Through(leader)) => self.host.answer(number, agreed, leader),
            _ => self.control.answer(number, agreed, devices, now).into(),
        }
    }

    /// For a chat that is new.
    pub fn question(&self) -> Option<Question> {
        self.control.question().or_else(|| self.host.question())
    }

    /// From the same part on another EvolOS. It came on this line. What cannot be
    /// read is from a newer version, and nobody else than the partner has a say.
    pub fn receive(
        &mut self,
        from: PublicKey,
        data: &[u8],
        line: u32,
        devices: &mut Devices,
        now: Duration,
    ) -> Vec<Output> {
        match self.place {
            Some(Place::There(member)) if member == from => match read(data) {
                Some(message) => {
                    let keeper = &mut self.keeper;
                    self.guest.receive(message, line, keeper, devices, now)
                }
                None => Vec::new(),
            },
            Some(Place::Through(leader)) if leader == from => match read(data) {
                Some(message) => self.host.receive(message, line, now),
                None => Vec::new(),
            },
            _ => Vec::new(),
        }
    }

    /// The chat hears of each change, and so does this.
    pub fn heard(&mut self, event: &DevicesEvent) {
        self.control.heard(event);
        self.guest.heard(event);
    }

    /// The sensors of this device have something new.
    pub fn measured(&mut self, device: PublicKey) {
        self.control.measured(device);
        self.guest.measured(device);
    }

    /// What a device answered to a wish.
    pub fn answered(&mut self, number: u32, result: Result<bool, DeviceProblem>) {
        if Control::is_of_another(number) {
            self.guest.answered(number, result);
        } else {
            self.control.answered(number, result);
        }
    }

    pub fn settle(&mut self, devices: &Devices, now: Duration) -> Vec<Output> {
        self.control.settle(devices, now)
    }

    /// The part that is about to move gets the newest state first.
    pub fn hurry(&mut self, devices: &mut Devices, now: Duration) {
        self.keeper.hurry();
        self.keep(devices, now);
    }

    /// Gives the record what is new, if this EvolOS has it. The next active manager
    /// gets it with the record.
    pub fn keep(&mut self, devices: &mut Devices, now: Duration) {
        let is_paused = devices.seat().is_paused();
        // Another EvolOS can start one handover after the other.
        if is_paused && !self.is_paused && now >= self.hurry_at {
            self.keeper.hurry();
            self.hurry_at = now + TO_THE_STICK;
        }
        self.is_paused = is_paused;
        let pause = match is_paused {
            true => TO_THE_LEADER,
            false => TO_THE_STICK,
        };
        if self.place.is_some_and(Place::has_devices)
            && let Some(state) = self.keeper.due(now, pause)
        {
            devices.seat_mut().keep(state);
        }
    }

    /// The other EvolOS with a part of the work.
    pub fn partner(&self) -> Option<PublicKey> {
        match self.place? {
            Place::There(other) | Place::Through(other) => Some(other),
            Place::Here | Place::Elsewhere => None,
        }
    }

    /// Goes on with the partner. `line` is the way to it now, see
    /// [`evolos_unit::Managers::way`].
    pub fn go_on(&mut self, line: Option<u32>, devices: &mut Devices, now: Duration) -> Results {
        let mut results = Results::default();
        match self.place {
            Some(Place::There(member)) => {
                self.guest.go_on(member, line, devices, now, &mut results);
            }
            Some(Place::Through(leader)) => {
                let record = devices.seat().follower();
                let visit = line.zip(record).map(|(line, record)| Visit {
                    line,
                    number: record.number(),
                });
                self.visit(leader, visit, now, &mut results);
            }
            _ => {}
        }
        results
    }

    fn visit(
        &mut self,
        leader: PublicKey,
        visit: Option<Visit>,
        now: Duration,
        results: &mut Results,
    ) {
        if self.host.is_cut(visit) {
            results.outputs.extend(self.host.end());
            self.is_moved = true;
        }
        if let Some(visit) = visit.filter(|_| self.is_connected) {
            self.host.begin(leader, visit, results);
        }
        self.host.go_on(leader, results);
        if self.host.takes_state()
            && let Some(state) = self.keeper.due(now, TO_THE_LEADER)
        {
            self.host.send_state(leader, &state, results);
        }
    }

    /// When [`Automation::keep`] or [`Automation::go_on`] has something to do.
    pub fn deadline(&self) -> Option<Duration> {
        let can_keep = match self.place {
            Some(Place::Through(_)) => self.host.takes_state(),
            _ => true,
        };
        let keeper = self.keeper.deadline().filter(|_| can_keep);
        let all = [
            self.control.deadline(),
            self.guest.deadline(),
            self.host.deadline(),
            keeper,
        ];
        all.into_iter().flatten().min()
    }
}

fn events(state: &[u8]) -> impl Iterator<Item = ControlEvent> {
    in_parts(state, MAX_TEXT).map(|(data, last)| ControlEvent::State { data, last })
}

/// Whether the cell `automate` of this version can have written it. Nothing else in a
/// state is looked at.
fn is_readable(state: &[u8]) -> bool {
    state.first().is_none_or(|form| *form == STATE_FORM)
}

fn read<'a, T: Deserialize<'a>>(data: &'a [u8]) -> Option<T> {
    match postcard::take_from_bytes(data) {
        Ok((message, [])) => Some(message),
        _ => None,
    }
}

/// Whoever never separated anything sees nothing of it in the log.
fn note(new: Place, old: Option<Place>, seat: &Seat) -> Option<&'static str> {
    match new {
        Place::Here if old.is_none() && seat.unit().is_none() => None,
        Place::Here => Some("automation: runs here"),
        Place::There(_) => Some("automation: another EvolOS uses the devices here"),
        Place::Through(_) => Some("automation: uses the devices of another EvolOS"),
        Place::Elsewhere => {
            let active = seat.unit().map(|unit| unit.role.active);
            let is_apart = seat.runs_on() != active;
            is_apart.then_some("automation: runs on another EvolOS")
        }
    }
}
