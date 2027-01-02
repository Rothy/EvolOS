//! What the parts on the bus measure, for Automation. An open page asks more
//! often, and Automation gets that too.
//!
//! By itself, it reads them in rounds: it compares the functions, then it looks for
//! the parts, and then it asks each one.

use evolos_device::{AllHealth, Values};
use evolos_protocol::DeviceSensor;

use super::*;
use crate::updating::number;

/// From the start of one round to the next.
const ROUND: Duration = Duration::from_secs(30);
/// At least so long after a round. A slow device needs longer than [`ROUND`] for one,
/// and others wait for its line.
const PAUSE: Duration = Duration::from_secs(10);
/// All parts with a driver have fewer together. A device that always invents new
/// names gets no further, until a person accepts it anew.
pub(crate) const MAX_SENSORS: usize = 32;
/// The first firmware that drops a part without new values, after ten seconds. So
/// what it answers is no older.
const DROPS_SILENT: [u32; 3] = [0, 5, 0];
/// The first firmware that says how old the values are.
const KNOWS_AGE: [u32; 3] = [0, 8, 0];

#[derive(Default)]
pub(super) struct Sensing {
    due: Duration,
    round: Round,
    /// When the part at each address had new values, as the device said last.
    times: Vec<(u8, Duration)>,
    /// In the order in which they came. One that is known stays.
    sensors: Vec<Sensor>,
}

#[derive(Default, PartialEq, Eq)]
enum Round {
    /// None is running.
    #[default]
    None,
    /// The parts follow if the device still is what a person accepted.
    Compares,
    /// Each part that is found gets a question.
    Reads,
}

struct Sensor {
    address: u8,
    /// For the [`ThingId`].
    name: String,
    what: String,
    unit: String,
    part: String,
    is_certain: bool,
    /// And when it was measured, if somebody knows it.
    value: Option<(i32, Option<Duration>)>,
    /// How often it was measured, to tell apart what looks the same.
    count: u32,
    /// Not measured since a person accepted the device anew, so it gives its place to
    /// a new one if there is no other.
    can_go: bool,
}

impl Sensing {
    /// Nobody may know the values any more. They are asked for as soon as somebody
    /// may.
    pub(super) fn forget(&mut self) {
        (self.due, self.round) = (Duration::ZERO, Round::None);
        self.sensors.iter_mut().for_each(|one| one.value = None);
    }

    /// Returns whether one of them had a value.
    fn end_values(&mut self, is_ended: impl Fn(&Sensor) -> bool) -> bool {
        let ended = self.sensors.iter_mut().filter(|one| is_ended(one));
        ended.filter_map(|one| one.value.take()).count() > 0
    }
}

impl Job {
    /// Nobody waits for it, and the next round asks again.
    fn is_of_round(&self) -> bool {
        self.id.is_none() && matches!(self.wish, Wish::Search | Wish::Health | Wish::Measure(_))
    }
}

impl Device {
    pub(super) fn bus(&self) -> Option<&Function> {
        let mut all = self.known.iter().map(|known| &known.function);
        all.find(|function| matches!(function.kind, Kind::Bus { .. }))
    }

    pub fn has_bus(&self) -> bool {
        self.bus().is_some()
    }

    /// Only what a person accepted counts.
    fn may_sense(&self) -> bool {
        self.rights.observe && self.changed.is_none() && self.has_bus()
    }

    /// An open page asks more often, but not while the device gets new firmware.
    fn page_asks(&self) -> bool {
        self.watch.is_some() && !self.jobs.iter().any(|job| job.wish.is_update())
    }

    /// Whether it asks the parts by itself, once that is due.
    fn asks_parts(&self) -> bool {
        let is_free = self.jobs.iter().all(Job::can_wait);
        self.has_line && self.has_looked && !self.page_asks() && is_free && self.may_sense()
    }

    pub(super) fn sensing_deadline(&self) -> Option<Duration> {
        self.asks_parts().then_some(self.sensing.due)
    }

    pub(super) fn ask_parts(&mut self, now: Duration) {
        if self.asks_parts() && now >= self.sensing.due {
            self.sensing.due = now + ROUND;
            self.sensing.round = Round::Compares;
            self.add(None, Wish::Look, now);
        }
    }

    /// The device has just said its functions. After a connection, this is a round too.
    pub(super) fn compared(&mut self, now: Duration) {
        let is_next = match self.sensing.round {
            Round::None => now >= self.sensing.due && !self.page_asks(),
            Round::Compares => true,
            Round::Reads => false,
        };
        if is_next && self.may_sense() {
            self.sensing.due = now + ROUND;
            self.sensing.round = Round::Reads;
            self.add(None, Wish::Search, now);
        }
    }

    /// Right after the last answer, so that others can get the line then.
    pub(super) fn end_round(&mut self, now: Duration) {
        if self.sensing.round != Round::None && self.jobs.iter().all(Job::can_wait) {
            self.sensing.round = Round::None;
            self.sensing.due = self.sensing.due.max(now + PAUSE);
        }
    }

    /// The line is gone, and the rest of the round with it.
    pub(super) fn stop_round(&mut self) {
        self.sensing.round = Round::None;
        self.jobs.retain(|job| !job.is_of_round());
    }

    /// Whether nothing but a round keeps its line.
    pub fn is_only_measured(&self) -> bool {
        let is_needed = self.is_updating() || self.wifi.is_on_turn;
        self.jobs.iter().all(Job::is_of_round) && !is_needed
    }

    /// When the next visit is due because of its sensors. `None` if none of them
    /// has a value.
    pub fn measures_at(&self) -> Option<Duration> {
        let mut sensors = self.sensing.sensors.iter();
        let has_value = self.may_sense() && sensors.any(|one| one.value.is_some());
        has_value.then_some(self.sensing.due)
    }

    /// Asks each of these parts that works. The age comes first, so that a value is
    /// never older than it looks.
    pub(super) fn measure(&self, is_wanted: impl Fn(&PartInfo) -> bool) -> Vec<Wish> {
        let working = self.parts.iter().filter(|one| one.part.works);
        let working = working.filter(|one| is_wanted(one));
        let mut wishes: Vec<Wish> = working.map(|one| Wish::Measure(one.part.address)).collect();
        if !wishes.is_empty() && self.is_since(KNOWS_AGE) {
            wishes.insert(0, Wish::Health);
        }
        wishes
    }

    pub(super) fn is_since(&self, first: [u32; 3]) -> bool {
        number(&self.firmware).is_some_and(|version| version >= first)
    }

    /// The device has looked for its parts, or cannot do that.
    pub(super) fn found_parts(&mut self, now: Duration, outcome: &mut Outcome) {
        let is_round = self.sensing.round == Round::Reads;
        for wish in self.measure(|one| is_round || one.values.is_empty()) {
            self.add(None, wish, now);
        }
        let parts = &self.parts;
        let works = |at| {
            parts
                .iter()
                .any(|one| one.part.works && one.part.address == at)
        };
        outcome.has_measured |= self.sensing.end_values(|one| !works(one.address));
    }

    pub(super) fn told_health(&mut self, health: &AllHealth, now: Duration) {
        let times = health.iter().filter_map(|one| {
            // Older than this clock, so it cannot say when.
            let age = Duration::from_secs(one.age?.into());
            Some((one.address, now.checked_sub(age)?))
        });
        self.sensing.times = times.collect();
    }

    fn measured_at(&self, address: u8, now: Duration) -> Option<Duration> {
        if self.is_since(KNOWS_AGE) {
            let mut times = self.sensing.times.iter();
            return times.find(|(at, _)| *at == address).map(|(_, time)| *time);
        }
        self.is_since(DROPS_SILENT).then_some(now)
    }

    /// The answer of one part, without values if it does not answer.
    pub(super) fn sensed(
        &mut self,
        address: u8,
        values: &Values,
        now: Duration,
        outcome: &mut Outcome,
    ) {
        let mut parts = self.parts.iter().map(|one| &one.part);
        let Some(part) = parts.find(|part| part.address == address) else {
            return;
        };
        if !self.may_sense() {
            return;
        }
        let (part, is_certain) = (printable(&part.name), part.certain);
        let measured = self.measured_at(address, now);
        let sensing = &mut self.sensing;
        outcome.has_measured |= sensing.end_values(|one| {
            one.address == address && !values.iter().any(|value| *value.what == *one.what)
        });
        // A device that was taken over can claim anything.
        for value in values.iter().filter(|value| is_name(&value.what)) {
            let mut all = sensing.sensors.iter();
            let known = all.position(|one| one.address == address && *one.what == *value.what);
            let new = Sensor {
                address,
                name: name(address, &value.what),
                what: value.what.as_str().into(),
                unit: value.unit.chars().filter(is_in_unit).collect(),
                part: part.clone(),
                is_certain,
                value: Some((value.thousandths, measured)),
                count: known.map_or(0, |at| sensing.sensors[at].count.wrapping_add(1)),
                can_go: false,
            };
            let is_full = sensing.sensors.len() >= MAX_SENSORS;
            let place = known.or_else(|| {
                let mut all = sensing.sensors.iter().filter(|_| is_full);
                all.position(|one| one.can_go)
            });
            match place {
                Some(at) => sensing.sensors[at] = new,
                None if is_full => continue,
                None => sensing.sensors.push(new),
            }
            outcome.has_measured = true;
        }
    }

    /// What Automation gets, and a number that is new with each measurement that it
    /// may know. A passive manager only has a copy, so it knows no values.
    pub fn sensor(&self, index: usize, is_active: bool) -> Option<(u32, DeviceSensor)> {
        let sensor = self.sensing.sensors.get(index)?;
        let value = sensor.value.filter(|_| is_active && self.may_sense());
        let told = DeviceSensor {
            id: ThingId {
                owner: self.owner,
                name: sensor.name.clone(),
            },
            part: sensor.part.clone(),
            is_certain: sensor.is_certain,
            what: sensor.what.clone(),
            unit: sensor.unit.clone(),
            thousandths: value.map(|(thousandths, _)| thousandths),
            measured: value.and_then(|(_, measured)| measured),
            device: self.name.clone(),
            room: self.room(),
            is_reached: is_active && self.is_connected,
        };
        let count = value.map_or(0, |_| sensor.count);
        Some((count, told))
    }

    pub fn has_sensor(&self, name: &str) -> bool {
        self.sensing.sensors.iter().any(|one| one.name == name)
    }

    /// Another list takes the place of the one with `old`. Sensors are not in it, and
    /// they are not gone because of that.
    pub fn take_sensors(&mut self, old: &mut Device) {
        if self.has_bus() {
            self.sensing.sensors = core::mem::take(&mut old.sensing.sensors);
            self.sensing.forget();
        }
    }

    /// A person accepted what the device has now. `before` was its bus.
    pub(super) fn bus_accepted(&mut self, before: Option<&Function>) {
        match self.bus() {
            None => return self.sensing = Sensing::default(),
            Some(bus) if Some(bus) != before => self.sensing.forget(),
            Some(_) => {}
        }
        let sensors = self.sensing.sensors.iter_mut();
        sensors.for_each(|one| one.can_go = true);
    }
}

/// Its name in a [`ThingId`].
pub(super) fn name(address: u8, what: &str) -> String {
    alloc::format!("{address:02X}:{what}")
}

/// The part that measures what has this [`name`], and what it measures.
pub(super) fn place(sensor: &str) -> Option<(u8, &str)> {
    let (address, what) = sensor.split_once(':')?;
    let address = u8::from_str_radix(address, 16).ok()?;
    (is_name(what) && name(address, what) == sensor).then_some((address, what))
}

/// Also "°/s", "µT" and "%".
pub fn is_in_unit(char: &char) -> bool {
    char.is_alphanumeric() || " .-_+/%°".contains(*char)
}
