//! A device that a person plugs in, and the Wi-Fi around it.

use std::{
    collections::BTreeMap,
    mem::take,
    net::{IpAddr, Ipv4Addr},
    time::Duration,
};

use evolos_device::{Addresses, Function, Kind, NetworkProblem, Request};
use evolos_fake_device::{FakeDevice, Place, THERMOMETER};

use crate::now;

/// So long, a device needs for each try to join.
const JOINING: Duration = Duration::from_secs(3);
/// What a freezer has, in thousandths of a degree.
const COLD: i32 = -18_000;

/// The networks that a device finds, each with its password.
pub type Around = Vec<(&'static str, &'static str)>;

/// A connection over the network: the computer, and the number there.
pub type Line = (usize, u32);

pub struct Sensor {
    pub device: FakeDevice,
    pub address: IpAddr,
    /// The computer and its port.
    pub cable: Option<(usize, u32)>,
    pub is_open: bool,
    /// Something gives it power.
    pub is_on: bool,
    /// The access point lets nobody else reach it.
    pub is_apart: bool,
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
        pin: 8,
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
            address: IpAddr::V4(Ipv4Addr::new(192, 168, 1, 70 + at)),
            cable: None,
            is_open: false,
            is_on: false,
            is_apart: false,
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

    /// Name and password of the network that it keeps or tries.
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
        let node = &mut self.device.node;
        self.device.board.pass(time);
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
                let own = Addresses::from_slice(&[self.address]).unwrap();
                node.network_connected(turn, &own, -50);
                self.joined = Some(turn);
            }
        }
    }
}
