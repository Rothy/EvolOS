//! A short talk with a device at the cable, before a person decides anything: which
//! key it has, what it can do, what it measures and in which Wi-Fi it is. It changes
//! nothing on the device. See docs/adr/0076-wi-fi-for-devices.md

use alloc::{boxed::Box, string::String, vec::Vec};
use core::time::Duration;

use evolos_device::{Change, Function, Kind, Link, NetworkStatus, PublicKey, Reply, Request};
use evolos_protocol::{MAX_MEASURED, Measured, SerialEvent, SerialRequest};

use crate::{
    device::{is_name, sensing::is_in_unit},
    wire::Wire,
};

/// For one answer.
const PATIENCE: Duration = Duration::from_millis(1500);
/// Some boards start again when somebody opens their port.
const TRIES: u32 = 6;
/// Until the same is asked once more.
const PAUSE: Duration = Duration::from_secs(1);
/// So long, a sensor may need for its first values.
const FIRST_VALUES: Duration = Duration::from_secs(6);
/// A device joins its Wi-Fi only when it gets power, that is when it is plugged in.
/// Joining and the address can take 15 seconds each.
const JOINING: Duration = Duration::from_secs(35);
/// A single failure can be bad luck, and the device tries again after 3 seconds.
const FAILING: Duration = Duration::from_secs(12);
/// The temperature of this part is the one of its own chip.
const OWN_WARMTH: &str = "MPU6050";

/// What the device said. All of it is only its word.
#[derive(Clone, PartialEq, Eq)]
pub struct Said {
    pub key: PublicKey,
    pub functions: Vec<Function>,
    pub measures: Vec<Measured>,
    pub network: NetworkStatus,
}

impl Said {
    /// It has an output.
    pub fn steers(&self) -> bool {
        let is_output = |one: &Function| matches!(one.kind, Kind::Output { .. });
        self.functions.iter().any(is_output)
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Step {
    /// Until the driver has opened the port.
    Opening,
    Key,
    Functions,
    Search,
    /// The part with this place in the list.
    Measure(usize),
    Network,
}

/// How a talk ended. The port is closed then.
pub enum End {
    Said(Box<Said>),
    /// The device does not answer, or its firmware does not know the questions.
    Silent,
}

#[derive(Default)]
pub struct Heard {
    pub driver: Vec<SerialRequest>,
    pub end: Option<End>,
}

pub struct Meeting {
    wire: Wire,
    step: Step,
    tries: u32,
    due: Duration,
    /// Since when the device can be asked.
    since: Duration,
    /// Since when its Wi-Fi does not work.
    fails_since: Option<Duration>,
    key: Option<PublicKey>,
    functions: Vec<Function>,
    /// The address of each part that works, and whether it measures its own warmth.
    parts: Vec<(u8, bool)>,
    measures: Vec<Measured>,
    /// Something at the bus has no values yet.
    is_waiting: bool,
    is_over: bool,
}

impl Meeting {
    /// Send what comes back to the driver.
    pub fn new(port: u32, now: Duration) -> (Meeting, SerialRequest) {
        let meeting = Meeting {
            wire: Wire::new(port),
            step: Step::Opening,
            tries: 0,
            due: now + PATIENCE * TRIES,
            since: now,
            fails_since: None,
            key: None,
            functions: Vec::new(),
            parts: Vec::new(),
            measures: Vec::new(),
            is_waiting: false,
            is_over: false,
        };
        let open = meeting.wire.open();
        (meeting, open)
    }

    pub fn deadline(&self) -> Duration {
        self.due
    }

    /// Only events of its own port belong here.
    pub fn event(&mut self, event: &SerialEvent, now: Duration) -> Heard {
        let mut heard = Heard::default();
        match event {
            SerialEvent::Opened { .. } if self.step == Step::Opening => {
                self.since = now;
                self.begin(Step::Key, now);
            }
            SerialEvent::Gone { .. } | SerialEvent::Refused { .. } => {
                self.end(End::Silent, &mut heard);
            }
            SerialEvent::Data { bytes, .. } => {
                for reply in self.wire.answers(bytes.clone()) {
                    match reply {
                        _ if self.is_over => {}
                        Some(reply) => self.answered(reply, now, &mut heard),
                        None => self.end(End::Silent, &mut heard),
                    }
                }
            }
            _ => {}
        }
        self.go_on(now, &mut heard);
        heard
    }

    pub fn time(&mut self, now: Duration) -> Heard {
        let mut heard = Heard::default();
        self.go_on(now, &mut heard);
        heard
    }

    /// Somebody else needs the port.
    pub fn stop(&mut self) -> SerialRequest {
        self.is_over = true;
        self.wire.close()
    }

    fn begin(&mut self, step: Step, now: Duration) {
        (self.step, self.tries, self.due) = (step, 0, now);
    }

    /// Asks the same later.
    fn wait(&mut self, step: Step, now: Duration) {
        self.begin(step, now + PAUSE);
    }

    fn go_on(&mut self, now: Duration, heard: &mut Heard) {
        if self.is_over || now < self.due {
            return;
        }
        let request = match self.step {
            _ if self.tries >= TRIES => None,
            Step::Opening => None,
            Step::Key => Some(Request::Owners),
            Step::Functions => Some(Request::Functions),
            Step::Search => Some(Request::Search),
            Step::Measure(at) => self.parts.get(at).map(|(at, _)| Request::Measure(*at)),
            Step::Network => Some(Request::Network),
        };
        self.tries += 1;
        self.due = now + PATIENCE;
        match request.and_then(|request| self.wire.ask(&request)) {
            Some(requests) => heard.driver.extend(requests),
            None => self.end(End::Silent, heard),
        }
    }

    fn answered(&mut self, reply: Reply, now: Duration, heard: &mut Heard) {
        match (self.step, reply) {
            (Step::Key, Reply::Owners { key: Some(key), .. }) => {
                self.key = Some(key);
                self.begin(Step::Functions, now);
            }
            // It makes its key only once it has secure random numbers.
            (Step::Key, Reply::Owners { key: None, .. }) if now < self.since + JOINING => {
                self.wait(Step::Key, now);
            }
            (Step::Functions, Reply::Functions(functions)) => {
                self.functions = functions.into_iter().collect();
                let is_bus = |one: &Function| matches!(one.kind, Kind::Bus { .. });
                let has_bus = self.functions.iter().any(is_bus);
                let next = if has_bus { Step::Search } else { Step::Network };
                self.begin(next, now);
            }
            (Step::Search, Reply::Found(found)) => {
                let working = found.iter().filter(|part| part.works);
                self.parts = working
                    .map(|part| (part.address, part.name == OWN_WARMTH))
                    .collect();
                self.measures.clear();
                self.is_waiting = self.parts.is_empty();
                self.measure(0, now);
            }
            // An older firmware.
            (Step::Search, Reply::Refused(_)) => self.begin(Step::Network, now),
            (Step::Measure(at), Reply::Measured(values)) => {
                self.is_waiting |= values.is_empty();
                let is_own = self.parts.get(at).is_some_and(|(_, is_own)| *is_own);
                for value in values {
                    let is_wrong = is_own && value.what == "temperature";
                    let measured = Measured {
                        what: value.what.as_str().into(),
                        unit: value.unit.chars().filter(is_in_unit).collect::<String>(),
                    };
                    // A device can claim anything, and people read this.
                    let fits = is_name(&measured.what) && self.measures.len() < MAX_MEASURED;
                    if fits && !is_wrong && !self.measures.contains(&measured) {
                        self.measures.push(measured);
                    }
                }
                self.measure(at + 1, now);
            }
            (Step::Measure(at), Reply::Refused(_)) => {
                self.is_waiting = true;
                self.measure(at + 1, now);
            }
            (Step::Network, Reply::Network(network)) => {
                let is_settled = self.is_settled(&network, now);
                match self.key {
                    Some(key) if is_settled => {
                        let said = Said {
                            key,
                            functions: core::mem::take(&mut self.functions),
                            measures: core::mem::take(&mut self.measures),
                            network,
                        };
                        self.end(End::Said(said.into()), heard);
                    }
                    _ => self.wait(Step::Network, now),
                }
            }
            (_, Reply::Refused(_)) | (Step::Key, _) => self.end(End::Silent, heard),
            // It answers something else than asked. The question comes again.
            _ => {}
        }
    }

    /// Asks this part, or goes on behind the last one.
    fn measure(&mut self, at: usize, now: Duration) {
        if at < self.parts.len() {
            self.begin(Step::Measure(at), now);
        } else if self.is_waiting && now < self.since + FIRST_VALUES {
            self.wait(Step::Search, now);
        } else {
            self.begin(Step::Network, now);
        }
    }

    /// Whether the device will not get much further with its Wi-Fi by itself.
    fn is_settled(&mut self, status: &NetworkStatus, now: Duration) -> bool {
        let is_late = now >= self.since + JOINING;
        match (&status.change, &status.link) {
            (Change::Trying(_), _) => is_late,
            (_, Link::Off | Link::Connected { .. }) => true,
            (_, Link::Connecting(None)) => {
                self.fails_since = None;
                is_late
            }
            (_, Link::Connecting(Some(_))) => {
                is_late || now >= *self.fails_since.get_or_insert(now) + FAILING
            }
        }
    }

    fn end(&mut self, end: End, heard: &mut Heard) {
        if !self.is_over {
            heard.driver.push(self.stop());
            heard.end = Some(end);
        }
    }
}
