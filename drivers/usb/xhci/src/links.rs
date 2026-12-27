//! What this driver is connected to: the manager, the display, the storage and
//! the cell for devices.

use alloc::{collections::BTreeMap, string::String, vec::Vec};
use core::{
    ops::{Deref, DerefMut},
    time::Duration,
};
use evolos_cell::{Handle, Registers, wait};
use evolos_protocol::{
    BLOCK, BlockEvent, BlockRequest, FromManager, InputDriver, Link, MANY_BLOCKS, SerialEvent,
    SerialRequest, Service, ToManager, UsbDevice, UsbEvent, UsbRequest, VERSION,
};

type Storage = Link<BlockEvent, BlockRequest>;
type Ports = Link<SerialEvent, SerialRequest>;
type Trial = Link<UsbEvent, UsbRequest>;

#[derive(Default)]
pub struct Links {
    input: InputDriver,
    storage: Option<Storage>,
    /// Counts connections, because an answer belongs to the one that asked.
    connection: u32,
    /// For requests with many blocks.
    shared: Option<Registers<'static>>,
    disks: BTreeMap<u32, (u64, String)>,
    last_disk: u32,
    ports: Option<Ports>,
    /// Like `connection`, for the serial ports.
    ports_connection: u32,
    /// Vendor, product and name of each serial port.
    found: BTreeMap<u32, (u16, u16, String)>,
    last_port: u32,
    /// The driver that has a device on loan.
    trial: Option<Trial>,
    /// Like `connection`, for that driver.
    trial_connection: u32,
    /// The place of the device that it waits for.
    wanted: Option<Vec<u8>>,
    /// What the manager knows, by place.
    attached: BTreeMap<Vec<u8>, UsbDevice>,
}

impl Deref for Links {
    type Target = InputDriver;

    fn deref(&self) -> &InputDriver {
        &self.input
    }
}

impl DerefMut for Links {
    fn deref_mut(&mut self) -> &mut InputDriver {
        &mut self.input
    }
}

impl Links {
    /// Accepts connections and returns every other message of the manager.
    pub fn next_grant(&mut self) -> Option<(FromManager, Option<Handle>)> {
        loop {
            match self.input.next_grant()? {
                (
                    FromManager::Connect {
                        service: Service::Blocks,
                        version: VERSION,
                    },
                    Some(channel),
                ) => {
                    self.storage = Some(Link::new(channel));
                    self.connection += 1;
                    self.shared = None;
                    for (disk, (blocks, name)) in self.disks.clone() {
                        self.tell(&BlockEvent::Disk {
                            disk,
                            blocks,
                            name,
                            read_only: false,
                        });
                    }
                }
                (
                    FromManager::Connect {
                        service: Service::Serial,
                        version: VERSION,
                    },
                    Some(channel),
                ) => {
                    self.ports = Some(Link::new(channel));
                    self.ports_connection += 1;
                    for (port, (vendor, product, name)) in self.found.clone() {
                        self.tell_everybody(&SerialEvent::Found {
                            port,
                            vendor,
                            product,
                            name,
                        });
                    }
                }
                (FromManager::Lend { place }, Some(channel)) => {
                    self.trial = Some(Link::new(channel));
                    self.trial_connection += 1;
                    self.wanted = Some(place);
                }
                other => return Some(other),
            }
        }
    }

    pub fn flush(&mut self) {
        self.input.flush();
        if self.storage.as_mut().is_some_and(|it| it.flush().is_err()) {
            self.storage = None;
        }
        if self.ports.as_mut().is_some_and(|it| it.flush().is_err()) {
            self.ports = None;
        }
        if self.trial.as_mut().is_some_and(|it| it.flush().is_err()) {
            self.trial = None;
        }
    }

    pub fn wait(&self, limit: Duration) {
        let mut handles = Vec::from([self.input.handle()]);
        handles.extend(self.storage.as_ref().map(Link::handle));
        handles.extend(self.ports.as_ref().map(Link::handle));
        handles.extend(self.trial.as_ref().map(Link::handle));
        let _ = wait(&handles, Some(limit));
    }

    fn tell(&mut self, event: &BlockEvent) {
        if self
            .storage
            .as_mut()
            .is_some_and(|it| it.send(event).is_err())
        {
            self.storage = None;
        }
    }

    pub fn add_disk(&mut self, blocks: u64, name: String) -> u32 {
        self.last_disk += 1;
        let disk = self.last_disk;
        self.disks.insert(disk, (blocks, name.clone()));
        self.tell(&BlockEvent::Disk {
            disk,
            blocks,
            name,
            read_only: false,
        });
        disk
    }

    pub fn remove_disk(&mut self, disk: u32) {
        self.disks.remove(&disk);
        self.tell(&BlockEvent::Gone { disk });
    }

    pub fn add_port(&mut self, device: &UsbDevice) -> u32 {
        self.last_port += 1;
        let port = self.last_port;
        let (vendor, product) = (device.vendor, device.product);
        let name = device.name.clone();
        self.found.insert(port, (vendor, product, name.clone()));
        self.tell_everybody(&SerialEvent::Found {
            port,
            vendor,
            product,
            name,
        });
        port
    }

    pub fn remove_port(&mut self, port: u32) {
        self.found.remove(&port);
        self.tell_everybody(&SerialEvent::Gone { port });
    }

    fn tell_everybody(&mut self, event: &SerialEvent) {
        self.tell_ports(self.ports_connection, event);
    }

    /// Only if it is still this connection.
    pub fn tell_ports(&mut self, connection: u32, event: &SerialEvent) {
        if connection == self.ports_connection
            && self
                .ports
                .as_mut()
                .is_some_and(|it| it.send(event).is_err())
        {
            self.ports = None;
        }
    }

    pub fn owns_ports(&self, connection: u32) -> bool {
        self.ports.is_some() && connection == self.ports_connection
    }

    /// Then nothing more is received, so that nothing gets lost.
    pub fn is_behind_with_ports(&self) -> bool {
        self.ports.as_ref().is_some_and(Link::is_behind)
    }

    /// The next request for a serial port, with the connection it came from.
    pub fn next_for_port(&mut self) -> Option<(u32, SerialRequest)> {
        match self.ports.as_mut()?.receive() {
            Ok(message) => message.map(|(request, _)| (self.ports_connection, request)),
            Err(_) => {
                self.ports = None;
                None
            }
        }
    }

    /// Which device a new driver on trial wants, only once.
    pub fn next_loan(&mut self) -> Option<Vec<u8>> {
        self.wanted.take()
    }

    pub fn trial_connection(&self) -> u32 {
        self.trial_connection
    }

    pub fn is_on_trial(&self, connection: u32) -> bool {
        self.trial.is_some() && connection == self.trial_connection
    }

    /// Its driver notices that the device is gone. A new one keeps waiting.
    pub fn end_trial(&mut self) {
        if self.wanted.is_none() {
            self.trial = None;
        }
    }

    pub fn tell_driver(&mut self, connection: u32, event: &UsbEvent) {
        if connection == self.trial_connection
            && self
                .trial
                .as_mut()
                .is_some_and(|it| it.send(event).is_err())
        {
            self.trial = None;
        }
    }

    /// The next request of the driver on trial, if it reads the answers.
    pub fn next_for_device(&mut self) -> Option<UsbRequest> {
        let trial = self.trial.as_mut().filter(|it| !it.is_behind())?;
        match trial.receive() {
            Ok(message) => message.map(|(request, _)| request),
            Err(_) => {
                self.trial = None;
                None
            }
        }
    }

    pub fn attach(&mut self, device: UsbDevice) {
        self.report(&ToManager::Attached(device.clone()));
        self.attached.insert(device.place.clone(), device);
    }

    pub fn attached(&self, place: &[u8]) -> Option<&UsbDevice> {
        self.attached.get(place)
    }

    /// Also detaches everything behind it.
    pub fn detach(&mut self, place: &[u8]) {
        let behind = |other: &&Vec<u8>| other.starts_with(place);
        let gone: Vec<Vec<u8>> = self.attached.keys().filter(behind).cloned().collect();
        for place in gone {
            self.attached.remove(&place);
            self.report(&ToManager::Detached { place });
        }
    }

    /// The next request, with the connection it came from.
    pub fn next_request(&mut self) -> Option<(u32, BlockRequest)> {
        match self.storage.as_mut()?.receive() {
            Ok(Some((BlockRequest::Share, memory))) => {
                let is_accepted = memory.is_some_and(|memory| self.share(&memory));
                self.tell(if is_accepted {
                    &BlockEvent::Done
                } else {
                    &BlockEvent::Failed
                });
                None
            }
            Ok(message) => message.map(|(request, _)| (self.connection, request)),
            Err(_) => {
                self.storage = None;
                None
            }
        }
    }

    /// Only once for a connection, because it stays visible forever.
    fn share(&mut self, memory: &Handle) -> bool {
        if self.shared.is_some() || memory.size() != Ok((MANY_BLOCKS * BLOCK) as u64) {
            return false;
        }
        self.shared = Registers::map(memory).ok();
        self.shared.is_some()
    }

    pub fn shared(&self) -> Option<Registers<'static>> {
        self.shared
    }

    pub fn answer(&mut self, connection: u32, event: &BlockEvent) {
        if connection == self.connection {
            self.tell(event);
        }
    }
}
