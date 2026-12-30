//! What is plugged in over USB, and what it is.

use alloc::{
    collections::BTreeMap,
    string::{String, ToString},
    vec::Vec,
};
use core::time::Duration;

use evolos_protocol::{
    Board, DevicesEvent, MAX_SERIAL, Plugged, PluggedState, SerialEvent, SerialRequest,
};
use evolos_recognize::{Adapter, Answer, Firmware, Look, MEMORY, SPEED, Todo, adapter};

use crate::installing::Place;

/// How often a look needs to know the time.
pub const STEP: Duration = Duration::from_millis(5);
/// More ports than any PC has. A device that claims to have more is ignored.
const MAX_PORTS: usize = 64;

#[derive(Default)]
pub struct Ports {
    all: BTreeMap<u32, Port>,
}

struct Port {
    adapter: Option<Adapter>,
    name: String,
    state: PluggedState,
    look: Option<Look>,
    /// The driver has opened the port.
    is_open: bool,
}

/// What to tell the driver and the chat.
#[derive(Default)]
pub struct Told {
    pub driver: Vec<SerialRequest>,
    pub chat: Vec<DevicesEvent>,
}

impl Ports {
    /// The driver is new or gone. It tells about all ports again.
    pub fn disconnected(&mut self) -> Told {
        let gone = core::mem::take(&mut self.all).into_keys();
        Told {
            chat: gone.map(DevicesEvent::Unplugged).collect(),
            ..Told::default()
        }
    }

    pub fn show_all(&self) -> Vec<DevicesEvent> {
        let all = self.all.iter();
        all.map(|(&number, port)| port.event(number)).collect()
    }

    pub fn deadline(&self, now: Duration) -> Option<Duration> {
        let is_looking = self.all.values().any(|port| port.look.is_some());
        is_looking.then_some(now + STEP)
    }

    /// Whether pairing may use this port now. Then its events belong to the
    /// pairing, except [`SerialEvent::Gone`], which belongs to both.
    pub fn can_pair(&self, number: u32) -> bool {
        let is_ready = |port: &Port| {
            port.look.is_none() && matches!(port.state, PluggedState::Embedded { .. })
        };
        self.all.get(&number).is_some_and(is_ready)
    }

    /// What can get EvolOS Embedded there. `None` if nothing can.
    pub fn place(&self, number: u32) -> Option<Place> {
        let port = self.all.get(&number).filter(|port| port.look.is_none())?;
        let (chip, runs) = match &port.state {
            PluggedState::Board(board) => {
                let has_room = board.memory.is_some_and(|memory| memory >= MEMORY);
                let is_open = !board.is_locked && !board.is_encrypted;
                (board.is_supported && is_open && has_room).then_some((&board.chip, None))?
            }
            PluggedState::Embedded { chip, firmware, .. } => (chip, Some(firmware.clone())),
            // It cannot say which chip it has. Before the first piece, the chip
            // has to say it itself.
            PluggedState::OtherVersion => (&String::from("ESP32-C3"), None),
            _ => return None,
        };
        Some(Place {
            port: number,
            adapter: port.adapter,
            chip: chip.clone(),
            runs,
        })
    }

    /// A person wants to know what is there. It may start again by that.
    pub fn look(&mut self, number: u32) -> Told {
        let mut told = Told::default();
        if let Some(port) = self.all.get_mut(&number)
            && port.look.is_none()
            && !matches!(port.state, PluggedState::Unsupported(_))
        {
            port.start(number, &mut told);
        }
        told
    }

    pub fn event(&mut self, event: SerialEvent, now: Duration) -> Told {
        let mut told = Told::default();
        match event {
            SerialEvent::Found {
                port: number,
                vendor,
                product,
                name,
            } => {
                if self.all.len() >= MAX_PORTS {
                    return told;
                }
                let mut port = Port {
                    adapter: adapter(vendor, product, &name),
                    name,
                    state: PluggedState::Waiting,
                    look: None,
                    is_open: false,
                };
                // Only here it is sure that no other machine is behind it.
                if port.adapter == Some(Adapter::Espressif) {
                    port.start(number, &mut told);
                } else {
                    if let Some(Adapter::Other(what)) = port.adapter {
                        port.state = PluggedState::Unsupported(what.into());
                    }
                    told.chat.push(port.event(number));
                }
                self.all.insert(number, port);
            }
            SerialEvent::Gone { port } => {
                if self.all.remove(&port).is_some() {
                    told.chat.push(DevicesEvent::Unplugged(port));
                }
            }
            SerialEvent::Opened { port } => {
                if let Some(found) = self.all.get_mut(&port) {
                    found.is_open = true;
                    found.go_on(port, &[], now, &mut told);
                }
            }
            SerialEvent::Refused { port } => {
                if let Some(found) = self.all.get_mut(&port)
                    && found.look.take().is_some()
                {
                    found.is_open = false;
                    found.state = PluggedState::Failed;
                    told.chat.push(found.event(port));
                }
            }
            SerialEvent::Data { port, bytes } => {
                if let Some(found) = self.all.get_mut(&port) {
                    found.go_on(port, &bytes, now, &mut told);
                }
            }
            // The second one matters only for a password that EvolOS knows, and pairing
            // does not ask for one yet.
            SerialEvent::Written { .. } | SerialEvent::BesideInput { .. } => {}
        }
        told
    }

    pub fn time(&mut self, now: Duration) -> Told {
        let mut told = Told::default();
        for (&number, port) in &mut self.all {
            port.go_on(number, &[], now, &mut told);
        }
        told
    }
}

impl Port {
    fn event(&self, port: u32) -> DevicesEvent {
        DevicesEvent::Plugged(Plugged {
            port,
            name: self.name.clone(),
            state: self.state.clone(),
        })
    }

    fn start(&mut self, port: u32, told: &mut Told) {
        self.look = Some(Look::new(self.adapter));
        self.is_open = false;
        self.state = PluggedState::Looking;
        told.driver.push(SerialRequest::Open { port, speed: SPEED });
        told.chat.push(self.event(port));
    }

    fn go_on(&mut self, port: u32, arrived: &[u8], now: Duration, told: &mut Told) {
        let Some(look) = self.look.as_mut().filter(|_| self.is_open) else {
            return;
        };
        let progress = look.next(now, arrived);
        to_driver(port, progress.todo, &mut told.driver);
        if let Some(answer) = progress.answer {
            self.look = None;
            self.is_open = false;
            self.state = state(answer);
            told.driver.push(SerialRequest::Close { port });
            told.chat.push(self.event(port));
        }
    }
}

pub fn to_driver(port: u32, all: Vec<Todo>, driver: &mut Vec<SerialRequest>) {
    for todo in all {
        match todo {
            Todo::Send(bytes) => {
                let parts = bytes.chunks(MAX_SERIAL).map(Vec::from);
                driver.extend(parts.map(|bytes| SerialRequest::Write { port, bytes }));
            }
            Todo::Speed(speed) => driver.push(SerialRequest::Open { port, speed }),
            Todo::Lines { dtr, rts } => driver.push(SerialRequest::SetLines { port, dtr, rts }),
        }
    }
}

fn state(answer: Answer) -> PluggedState {
    let details = match answer {
        Answer::Silent => return PluggedState::Silent,
        Answer::Evolos(None) => return PluggedState::OtherVersion,
        Answer::Evolos(Some(about)) => {
            return PluggedState::Embedded {
                name: about.name.to_string(),
                chip: about.chip.to_string(),
                firmware: about.firmware.to_string(),
                id: about.id,
            };
        }
        Answer::Chip(details) => details,
    };
    let has_firmware = match details.firmware {
        Firmware::None => Some(false),
        Firmware::Named { .. } | Firmware::Unknown => Some(true),
        Firmware::Unreadable => None,
    };
    PluggedState::Board(Board {
        chip: details
            .chip
            .map(|chip| chip.name.into())
            .unwrap_or_default(),
        is_supported: details.chip.is_some_and(|chip| chip.is_supported),
        id: details.id,
        memory: details.memory,
        is_locked: details.is_locked,
        is_encrypted: details.is_encrypted,
        has_firmware,
        firmware: details.firmware.title(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    const INSIDE: (u16, u16) = (0x303A, 0x1001);
    const BRIDGE: (u16, u16) = (0x10C4, 0xEA60);

    fn found(port: u32, (vendor, product): (u16, u16)) -> SerialEvent {
        SerialEvent::Found {
            port,
            vendor,
            product,
            name: "a port".into(),
        }
    }

    fn states(told: &Told) -> Vec<&PluggedState> {
        let states = told.chat.iter().map(|event| match event {
            DevicesEvent::Plugged(plugged) => &plugged.state,
            other => panic!("{other:?}"),
        });
        states.collect()
    }

    #[test]
    fn nothing_opens_a_port_with_an_unknown_machine() {
        let mut ports = Ports::default();
        for (number, numbers) in [(1, BRIDGE), (2, (0x1234, 0x5678))] {
            let told = ports.event(found(number, numbers), Duration::ZERO);
            assert_eq!(states(&told), [&PluggedState::Waiting]);
            assert!(told.driver.is_empty());
        }
        for seconds in 0..10 {
            assert!(ports.time(Duration::from_secs(seconds)).driver.is_empty());
        }
        let told = ports.look(1);
        assert_eq!(states(&told), [&PluggedState::Looking]);
        let open = SerialRequest::Open {
            port: 1,
            speed: SPEED,
        };
        assert_eq!(told.driver, [open]);
        assert!(ports.look(1).driver.is_empty(), "one look at a time");
        assert!(ports.look(7).driver.is_empty());
    }

    #[test]
    fn a_board_can_say_over_usb_that_it_does_not_fit() {
        let mut ports = Ports::default();
        let sphere = SerialEvent::Found {
            port: 1,
            vendor: 0x0403,
            product: 0x6011,
            name: "MSFT MT3620 Std Interface".into(),
        };
        let told = ports.event(sphere, Duration::ZERO);
        let [PluggedState::Unsupported(what)] = states(&told)[..] else {
            panic!("{:?}", told.chat);
        };
        assert!(what.contains("Azure Sphere"));
        assert!(ports.look(1).driver.is_empty());
    }

    #[test]
    fn a_silent_port_is_looked_at_and_closed() {
        let mut ports = Ports::default();
        let told = ports.event(found(1, INSIDE), Duration::ZERO);
        assert_eq!(states(&told), [&PluggedState::Looking]);
        assert!(ports.time(Duration::ZERO).driver.is_empty(), "not open yet");
        ports.event(SerialEvent::Opened { port: 1 }, Duration::ZERO);
        for step in 0..100_000 {
            let told = ports.time(STEP * step);
            if !told.chat.is_empty() {
                assert_eq!(states(&told), [&PluggedState::Silent]);
                let close = SerialRequest::Close { port: 1 };
                assert_eq!(told.driver.last(), Some(&close));
                assert_eq!(ports.deadline(STEP), None);
                return;
            }
        }
        panic!("the look never ends");
    }

    #[test]
    fn a_port_can_go_at_any_time() {
        let mut ports = Ports::default();
        ports.event(found(1, INSIDE), Duration::ZERO);
        ports.event(SerialEvent::Opened { port: 1 }, Duration::ZERO);
        let told = ports.event(SerialEvent::Gone { port: 1 }, Duration::ZERO);
        assert_eq!(told.chat, [DevicesEvent::Unplugged(1)]);
        let late = SerialEvent::Data {
            port: 1,
            bytes: Vec::from([1]),
        };
        assert!(ports.event(late, Duration::ZERO).driver.is_empty());

        ports.event(found(2, INSIDE), Duration::ZERO);
        let told = ports.event(SerialEvent::Refused { port: 2 }, Duration::ZERO);
        assert_eq!(states(&told), [&PluggedState::Failed]);
        assert_eq!(ports.disconnected().chat, [DevicesEvent::Unplugged(2)]);
        assert!(ports.show_all().is_empty());
    }
}
