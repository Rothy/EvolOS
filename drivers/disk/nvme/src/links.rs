//! Who uses the disks: the storage service, which only reads, and whoever the
//! manager opened a disk for.

use alloc::{string::String, vec::Vec};
use core::time::Duration;
use evolos_cell::{DeviceMemory, Handle, Memory, Registers};
use evolos_nvme::{
    controller::{About, Controller},
    disks::{Disks, Loss},
};
use evolos_protocol::{BLOCK, BlockEvent, BlockRequest, ChosenDisk, Link, MANY_BLOCKS};

type Blocks = Link<BlockEvent, BlockRequest>;

struct Owner {
    link: Blocks,
    disk: u32,
    /// For requests with many blocks.
    shared: Option<Registers<'static>>,
}

pub struct Links<R, M, P> {
    disks: Disks<R, M, P>,
    storage: Option<Blocks>,
    owners: Vec<Owner>,
}

impl<R, M, P> Default for Links<R, M, P> {
    fn default() -> Self {
        Links {
            disks: Disks::default(),
            storage: None,
            owners: Vec::new(),
        }
    }
}

impl<R: Memory, M: DeviceMemory, P: FnMut(Duration) -> Duration> Links<R, M, P> {
    pub fn connect(&mut self, channel: Handle) {
        let mut link = Link::new(channel);
        let is_open = self.disks.all().all(|event| link.send(&event).is_ok());
        self.storage = is_open.then_some(link);
    }

    /// Without the disk, the channel closes.
    pub fn open(&mut self, chosen: &ChosenDisk, channel: Handle) {
        let Some((disk, event)) = self.disks.open(chosen) else {
            return;
        };
        self.tell_storage(&BlockEvent::Gone {
            disk: chosen.number,
        });
        let mut link = Link::new(channel);
        // Whether anybody is there shows when it asks.
        let _ = link.send(&event);
        self.owners.push(Owner {
            link,
            disk,
            shared: None,
        });
    }

    pub fn add(&mut self, device: String, controller: Controller<R, M, P>, about: About) {
        let new: Vec<BlockEvent> = self.disks.add(device, controller, about).collect();
        new.iter().for_each(|event| self.tell_storage(event));
    }

    pub fn switch_off(&mut self) -> Vec<&str> {
        self.disks.switch_off()
    }

    /// Answers what was asked. Returns the controllers that stopped.
    pub fn answer(&mut self) -> Vec<Loss> {
        let mut losses = Vec::new();
        while let Some(link) = &mut self.storage {
            match link.receive() {
                Ok(Some((request, _))) => {
                    let (answer, loss) = self.disks.answer(&request);
                    self.tell_storage(&answer);
                    losses.extend(loss);
                }
                Ok(None) => break,
                Err(_) => self.storage = None,
            }
        }
        let mut closed = Vec::new();
        for owner in &mut self.owners {
            loop {
                let (answer, loss) = match owner.link.receive() {
                    Ok(Some((BlockRequest::Share, memory))) => {
                        (share(&mut owner.shared, memory.as_ref()), None)
                    }
                    Ok(Some((request, _))) => {
                        let shared = owner.shared.as_ref();
                        self.disks.answer_owner(owner.disk, &request, shared)
                    }
                    Ok(None) => break,
                    Err(_) => {
                        closed.push(owner.disk);
                        break;
                    }
                };
                let _ = owner.link.send(&answer);
                losses.extend(loss);
            }
        }
        for disk in closed {
            self.owners.retain(|owner| owner.disk != disk);
            if let Some(event) = self.disks.close(disk) {
                self.tell_storage(&event);
            }
        }
        for &disk in losses.iter().flat_map(|loss| &loss.disks) {
            let gone = BlockEvent::Gone { disk };
            match self.owners.iter_mut().find(|owner| owner.disk == disk) {
                Some(owner) => {
                    let _ = owner.link.send(&gone);
                }
                None => self.tell_storage(&gone),
            }
        }
        losses
    }

    /// Returns whether something is left to send.
    pub fn flush(&mut self) -> bool {
        self.storage.take_if(|link| link.flush().is_err());
        for owner in &mut self.owners {
            let _ = owner.link.flush();
        }
        self.links().any(Link::is_behind)
    }

    pub fn handles(&self) -> impl Iterator<Item = &Handle> {
        self.links().map(Link::handle)
    }

    fn links(&self) -> impl Iterator<Item = &Blocks> {
        let owners = self.owners.iter().map(|owner| &owner.link);
        self.storage.iter().chain(owners)
    }

    fn tell_storage(&mut self, event: &BlockEvent) {
        self.storage.take_if(|link| link.send(event).is_err());
    }
}

/// Only once for a connection, because it stays visible forever.
fn share(shared: &mut Option<Registers<'static>>, memory: Option<&Handle>) -> BlockEvent {
    let fits = |memory: &&Handle| memory.size() == Ok((MANY_BLOCKS * BLOCK) as u64);
    let is_new = shared.is_none();
    match memory.filter(fits).filter(|_| is_new) {
        Some(memory) => *shared = Registers::map(memory).ok(),
        None => return BlockEvent::Failed,
    }
    match shared {
        Some(_) => BlockEvent::Done,
        None => BlockEvent::Failed,
    }
}
