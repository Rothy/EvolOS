//! Measures and listens on an unknown board, with a device at USB as the
//! helper. The cable has all rights, so it does not have to be paired. See
//! docs/adr/0071-one-helper-for-old-devices.md

use alloc::{string::String, vec::Vec};
use core::time::Duration;

use evolos_device::{Ear, LISTENING_PIN, MEASURING_PIN, Refusal, Reply, Request, readable};
use evolos_protocol::{Probe, ProbeProblem, Probed, SerialEvent, SerialRequest};

use crate::wire::Wire;

/// For one answer. Some boards start again when somebody opens their port.
const PATIENCE: Duration = Duration::from_millis(1500);
const TRIES: u32 = 4;
/// Until the next look. A person who moves a wire wants to see it at once.
const PAUSE: Duration = Duration::from_millis(150);

pub struct Probing {
    pub id: u32,
    pub port: u32,
    probe: Probe,
    is_open: bool,
    /// The device has said that it listens.
    listens: bool,
    /// The next character of what the board says.
    from: u32,
    speed: Option<u32>,
    wire: Wire,
    tries: u32,
    due: Duration,
    is_over: bool,
}

#[derive(Debug, Default, PartialEq, Eq)]
pub struct Found {
    pub driver: Vec<SerialRequest>,
    pub chat: Vec<Probed>,
    /// The port is closed.
    pub is_over: bool,
}

impl Probing {
    pub fn new(id: u32, port: u32, probe: Probe, now: Duration) -> (Self, SerialRequest) {
        let probing = Probing {
            id,
            port,
            probe,
            is_open: false,
            listens: false,
            from: 0,
            speed: None,
            wire: Wire::new(port),
            tries: 0,
            due: now + PATIENCE,
            is_over: false,
        };
        let open = probing.wire.open();
        (probing, open)
    }

    pub fn deadline(&self) -> Duration {
        self.due
    }

    /// Only events of its own port belong here.
    pub fn event(&mut self, event: SerialEvent, now: Duration) -> Found {
        let mut found = Found::default();
        match event {
            SerialEvent::Opened { .. } if !self.is_open => {
                self.is_open = true;
                self.due = now;
            }
            SerialEvent::Gone { .. } | SerialEvent::Refused { .. } => {
                self.fail(ProbeProblem::Unplugged, &mut found);
            }
            SerialEvent::Data { bytes, .. } => {
                for reply in self.wire.answers(bytes) {
                    match reply {
                        _ if self.is_over => {}
                        Some(reply) => self.answered(reply, now, &mut found),
                        None => self.fail(ProbeProblem::TooOld, &mut found),
                    }
                }
            }
            _ => {}
        }
        self.go_on(now, &mut found);
        found
    }

    pub fn time(&mut self, now: Duration) -> Found {
        let mut found = Found::default();
        self.go_on(now, &mut found);
        found
    }

    /// Nobody wants it any more. The device lets go of the wire.
    pub fn stop(&mut self) -> Vec<SerialRequest> {
        let mut last = match self.listens {
            true => self.send(&Request::Listen(None)),
            false => Vec::new(),
        };
        self.is_over = true;
        last.push(self.wire.close());
        last
    }

    fn go_on(&mut self, now: Duration, found: &mut Found) {
        if self.is_over || now < self.due {
            return;
        }
        if !self.is_open || self.tries >= TRIES {
            return self.fail(ProbeProblem::Silent, found);
        }
        self.tries += 1;
        self.due = now + PATIENCE;
        let request = match self.probe {
            Probe::Voltage => Request::Voltage(MEASURING_PIN),
            Probe::Listen if self.listens => Request::Heard(self.from),
            Probe::Listen => Request::Listen(Some(Ear {
                pin: LISTENING_PIN,
                speed: None,
            })),
        };
        found.driver.extend(self.send(&request));
    }

    fn send(&mut self, request: &Request) -> Vec<SerialRequest> {
        self.wire.ask(request).unwrap_or_default()
    }

    fn answered(&mut self, reply: Reply, now: Duration, found: &mut Found) {
        match (self.probe, reply) {
            (Probe::Voltage, Reply::Voltage(voltage)) => found.chat.push(Probed::Voltage(voltage)),
            (Probe::Listen, Reply::Listening(true)) => {
                (self.listens, self.from, self.speed) = (true, 0, None);
                found.chat.push(Probed::Listening);
            }
            (Probe::Listen, Reply::Heard(heard)) => {
                self.from = heard.start.saturating_add(heard.text.len() as u32);
                let is_new = heard.speed != self.speed || !heard.text.is_empty();
                self.speed = heard.speed;
                if let Some(speed) = heard.speed.filter(|_| is_new) {
                    let text: String = readable(&heard.text).collect();
                    let is_unclear = heard.faults > 0;
                    found.chat.push(Probed::Heard {
                        speed,
                        text,
                        is_unclear,
                    });
                }
            }
            // It started again, and forgot that it should listen.
            (Probe::Listen, Reply::Refused(Refusal::NotListening)) => self.listens = false,
            (_, Reply::Refused(Refusal::NotUnderstood | Refusal::OtherVersion)) => {
                return self.fail(ProbeProblem::TooOld, found);
            }
            (_, Reply::Refused(refusal)) => {
                return self.fail(ProbeProblem::Refused(refusal), found);
            }
            _ => return self.fail(ProbeProblem::Silent, found),
        }
        self.tries = 0;
        self.due = now + PAUSE;
    }

    fn fail(&mut self, problem: ProbeProblem, found: &mut Found) {
        if !self.is_over {
            found.driver.extend(self.stop());
            found.chat.push(Probed::Failed(problem));
            found.is_over = true;
        }
    }
}
