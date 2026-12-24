//! What this driver is connected to: the manager, the display and the storage
//! service.

use alloc::{collections::BTreeMap, string::String, vec::Vec};
use core::{
    ops::{Deref, DerefMut},
    time::Duration,
};
use evolos_cell::{Handle, Registers, wait};
use evolos_protocol::{
    BLOCK, BlockEvent, BlockRequest, FromManager, InputDriver, Link, MANY_BLOCKS, Service,
    ToManager, UsbDevice, VERSION,
};

type Storage = Link<BlockEvent, BlockRequest>;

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
                other => return Some(other),
            }
        }
    }

    pub fn flush(&mut self) {
        self.input.flush();
        if self.storage.as_mut().is_some_and(|it| it.flush().is_err()) {
            self.storage = None;
        }
    }

    pub fn wait(&self, limit: Duration) {
        let _ = match &self.storage {
            Some(storage) => wait(&[self.input.handle(), storage.handle()], Some(limit)),
            None => wait(&[self.input.handle()], Some(limit)),
        };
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
