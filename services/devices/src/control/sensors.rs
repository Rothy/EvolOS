//! Which sensors have something new for Automation. They change all the time, so
//! each one is looked up only when its turn comes: then the newest value counts,
//! and an Automation that is slow still hears of every device.

use alloc::{
    collections::{BTreeMap, BTreeSet},
    vec::Vec,
};
use core::ops::Bound;
use evolos_device::PublicKey;
use evolos_protocol::{ControlEvent, DeviceSensor};

use crate::{device::things::owner, devices::Devices};

type Key = [u8; 32];

#[derive(Default)]
pub struct Sensors {
    /// What Automation knows, and which measurement that was.
    told: BTreeMap<Key, Vec<(u32, DeviceSensor)>>,
    /// The devices that have a bus, as far as it knows.
    buses: BTreeSet<Key>,
    stale: BTreeSet<Key>,
    /// The device whose turn it is, and the next one of its sensors.
    turn: Option<(Key, usize)>,
    /// The device that had the last turn.
    last: Option<Key>,
}

impl Sensors {
    pub fn is_quiet(&self) -> bool {
        self.stale.is_empty() && self.turn.is_none()
    }

    pub fn changed(&mut self, device: PublicKey) {
        self.stale.insert(device.0);
    }

    pub fn all_changed(&mut self, devices: &Devices) {
        self.stale = devices.keys().map(|key| key.0).collect();
        (self.turn, self.last) = (None, None);
    }

    pub fn removed(&mut self, device: PublicKey) -> impl Iterator<Item = ControlEvent> + use<> {
        self.stale.remove(&device.0);
        self.turn.take_if(|(key, _)| *key == device.0);
        let gone = self.told.remove(&device.0).unwrap_or_default();
        let gone = gone.into_iter();
        let gone = gone.map(|(_, sensor)| ControlEvent::SensorGone(sensor.id));
        let had_bus = self.buses.remove(&device.0);
        gone.chain(had_bus.then(|| bus(device, false)))
    }

    /// The first time, each device has one turn. With `again`, they begin anew.
    pub fn next(
        &mut self,
        devices: &Devices,
        is_active: bool,
        again: bool,
    ) -> Option<ControlEvent> {
        loop {
            let Some((key, index)) = self.turn else {
                let key = self.after_last(again)?;
                self.stale.remove(&key);
                (self.turn, self.last) = (Some((key, 0)), Some(key));
                continue;
            };
            let Some(device) = devices.all.iter().find(|device| device.key.0 == key) else {
                self.turn = None;
                continue;
            };
            if device.has_bus() && self.buses.insert(key) {
                return Some(bus(device.key, true));
            }
            let told = self.told.entry(key).or_default();
            let gone = told
                .iter()
                .position(|(_, old)| !device.has_sensor(&old.id.name));
            if let Some(gone) = gone {
                let (_, old) = told.swap_remove(gone);
                return Some(ControlEvent::SensorGone(old.id));
            }
            if !device.has_bus() && self.buses.remove(&key) {
                return Some(bus(device.key, false));
            }
            let Some(new) = device.sensor(index, is_active) else {
                self.turn = None;
                continue;
            };
            self.turn = Some((key, index + 1));
            match told.iter_mut().find(|(_, old)| old.id == new.1.id) {
                Some(old) if *old == new => continue,
                Some(old) => *old = new.clone(),
                None => told.push(new.clone()),
            }
            return Some(ControlEvent::Sensor(new.1));
        }
    }

    fn after_last(&self, again: bool) -> Option<Key> {
        let start = self.last.map_or(Bound::Unbounded, Bound::Excluded);
        let next = self.stale.range((start, Bound::Unbounded)).next();
        next.or_else(|| self.stale.first().filter(|_| again))
            .copied()
    }
}

fn bus(device: PublicKey, is_accepted: bool) -> ControlEvent {
    ControlEvent::Bus {
        owner: owner(&device),
        is_accepted,
    }
}
