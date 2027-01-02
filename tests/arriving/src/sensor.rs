//! A device that a person plugs in, and the Wi-Fi around it.

use std::{
    collections::BTreeMap,
    mem::take,
    net::{IpAddr, Ipv4Addr, Ipv6Addr},
    time::Duration,
};

use evolos_device::{Access, Addresses, Function, Kind, NetworkProblem, Password, Pull, Request};
use evolos_fake_device::{FakeDevice, Place, THERMOMETER};

use crate::now;

/// So long, a device needs for each try to join.
const JOINING: Duration = Duration::from_secs(3);
/// What a freezer has, in thousandths of a degree.
const COLD: i32 = -18_000;
/// The pins of what is connected.
const LIGHT: u8 = 8;
const BUTTON: u8 = 9;

/// The networks that a device finds, each with its password.
pub type Around = Vec<(&'static str, &'static str)>;

/// A connection over the network: the computer, and the number there.
pub type Line = (usize, u32);

pub struct Sensor {
    pub device: FakeDevice,
    /// The last part of its addresses.
    number: u8,
    /// The computer and its port.
    pub cable: Option<(usize, u32)>,
    pub is_open: bool,
    /// Something gives it power.
    pub is_on: bool,
    /// The access point lets nobody else reach it.
    pub is_apart: bool,
    /// Only the one with this name does that.
    pub apart_in: Option<&'static str>,
    /// Every network that it tried or was in, one after the other.
    pub been: Vec<String>,
    /// The number of what it joined, and since when it tries.
    joined: Option<u32>,
    tries: Option<Duration>,
    pub lines: BTreeMap<Line, Place>,
    /// The computers have not heard yet that these are over.
    pub ended: Vec<Line>,
}

fn bus() -> Function {
    Function {
        name: "sensors".try_into().unwrap(),
        pin: 4,
        kind: Kind::Bus { clock: 5 },
    }
}

fn light() -> Function {
    Function {
        name: "garden light".try_into().unwrap(),
        pin: LIGHT,
        kind: Kind::Output {
            active_low: false,
            safe: false,
        },
    }
}

impl Sensor {
    fn new(at: u8, functions: &[Function]) -> Sensor {
        let device = FakeDevice::new(functions);
        // Older ones said that they joined before they had.
        device.board.set_firmware("0.9.1");
        device.board.plug(THERMOMETER);
        device.board.warm(COLD);
        Sensor {
            device,
            number: 70 + at,
            cable: None,
            is_open: false,
            is_on: false,
            is_apart: false,
            apart_in: None,
            been: Vec::new(),
            joined: None,
            tries: None,
            lines: BTreeMap::new(),
            ended: Vec::new(),
        }
    }

    /// It can switch nothing.
    pub fn thermometer(at: u8) -> Sensor {
        Sensor::new(at, &[bus()])
    }

    pub fn with_light(at: u8) -> Sensor {
        Sensor::new(at, &[light(), bus()])
    }

    /// A light that can be switched at the device too, with the firmware that does that alone.
    pub fn with_button(at: u8) -> Sensor {
        let button = Function {
            name: "button".try_into().unwrap(),
            pin: BUTTON,
            kind: Kind::Input {
                active_low: true,
                pull: Pull::Up,
            },
        };
        let sensor = Sensor::new(at, &[light(), button]);
        sensor.device.board.set_firmware("0.10.1");
        sensor.device.board.force(BUTTON, true);
        sensor
    }

    /// Somebody holds the button for a moment.
    pub fn press(&mut self, around: &Around) {
        for high in [false, true] {
            self.device.board.force(BUTTON, high);
            self.go_on(Duration::from_millis(250), around);
        }
    }

    pub fn is_lit(&self) -> bool {
        self.device.board.pin(LIGHT) == Some(true)
    }

    /// The cable brings power.
    pub fn power(&mut self, is_on: bool) {
        self.is_on = is_on;
        self.is_open = false;
        self.end_lines();
        (self.joined, self.tries) = (None, None);
        if is_on {
            self.device.start();
        }
    }

    /// It was in this network before this computer knew it.
    pub fn living_in(mut self, (name, password): (&str, &str)) -> Sensor {
        self.device.over_cable(Request::Join(Access {
            name: name.try_into().unwrap(),
            password: Password(password.try_into().unwrap()),
        }));
        // It keeps only a network in which it was.
        let turn = self.device.node.network().0;
        let own = self.addresses(name);
        self.device.node.network_connected(turn, &own, -50);
        self
    }

    /// Networks with names of another length give it another address. The one that is only
    /// for its neighbours always stays the same.
    fn addresses(&self, network: &str) -> Addresses {
        let given = Ipv4Addr::new(192, 168, network.len() as u8, self.number);
        let own = Ipv6Addr::new(0xFE80, 0, 0, 0, 0, 0, 0, self.number.into());
        Addresses::from_slice(&[IpAddr::V4(given), IpAddr::V6(own)]).unwrap()
    }

    /// Whether a computer reaches it there now.
    pub fn is_at(&self, address: IpAddr) -> bool {
        let network = self
            .network()
            .filter(|_| self.is_connected() && !self.is_apart);
        let network = network.filter(|name| self.apart_in != Some(name.as_str()));
        network.is_some_and(|name| self.addresses(&name).contains(&address))
    }

    /// As if its flash had lost the Wi-Fi, and nothing else.
    pub fn forget_network(&mut self) {
        self.device.over_cable(Request::Leave);
    }

    fn end_lines(&mut self) {
        self.ended.extend(take(&mut self.lines).into_keys());
    }

    pub fn is_connected(&self) -> bool {
        self.is_on && self.joined.is_some() && self.joined == Some(self.device.node.network().0)
    }

    /// The network that it keeps or tries.
    pub fn network(&self) -> Option<String> {
        Some(self.login()?.0)
    }

    /// Name and password of it.
    pub fn login(&self) -> Option<(String, String)> {
        let access = self.device.node.network().1?;
        Some((
            access.name.as_str().into(),
            access.password.0.as_str().into(),
        ))
    }

    /// What its board does while this time passes.
    pub fn go_on(&mut self, time: Duration, around: &Around) {
        if !self.is_on {
            return;
        }
        self.device.board.pass(time);
        let network = self.device.node.network().1;
        if let Some(name) = network.map(|access| access.name.as_str().to_owned())
            && self.been.last() != Some(&name)
        {
            self.been.push(name);
        }
        let node = &mut self.device.node;
        node.work();
        node.run();
        let (turn, access) = node.network();
        let Some(access) = access else {
            (self.joined, self.tries) = (None, None);
            self.end_lines();
            return;
        };
        if self.joined == Some(turn) {
            return;
        }
        self.ended.extend(take(&mut self.lines).into_keys());
        let since = *self.tries.get_or_insert_with(now);
        if now() < since + JOINING {
            return;
        }
        self.tries = None;
        let found = around
            .iter()
            .find(|(name, _)| *name == access.name.as_str());
        match found {
            None => node.network_failed(turn, NetworkProblem::NotFound),
            Some((_, password)) if *password != access.password.0.as_str() => {
                node.network_failed(turn, NetworkProblem::Password);
            }
            Some(_) => {
                let own = self.addresses(access.name.as_str());
                self.device.node.network_connected(turn, &own, -50);
                self.joined = Some(turn);
            }
        }
    }
}
