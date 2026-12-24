//! All disks of all controllers, as the storage service sees them.

use crate::controller::{About, Controller, Disk, Fault};
use alloc::{string::String, vec::Vec};
use core::time::Duration;
use evolos_cell::{DeviceMemory, Memory};
use evolos_protocol::{BlockEvent, BlockRequest};

struct Entry {
    number: u32,
    controller: usize,
    name: String,
    disk: Disk,
}

impl Entry {
    fn event(&self) -> BlockEvent {
        BlockEvent::Disk {
            disk: self.number,
            blocks: self.disk.blocks,
            name: self.name.clone(),
            read_only: true,
        }
    }
}

pub struct Disks<R, M, P> {
    /// With what its PCI device is called.
    controllers: Vec<(String, Controller<R, M, P>)>,
    entries: Vec<Entry>,
    last_number: u32,
}

/// A controller stopped working.
#[derive(Debug, PartialEq, Eq)]
pub struct Loss {
    pub disks: Vec<u32>,
    pub reason: String,
}

impl<R, M, P> Default for Disks<R, M, P> {
    fn default() -> Self {
        Disks {
            controllers: Vec::new(),
            entries: Vec::new(),
            last_number: 0,
        }
    }
}

impl<R: Memory, M: DeviceMemory, P: FnMut(Duration) -> Duration> Disks<R, M, P> {
    /// Returns what is new.
    pub fn add(
        &mut self,
        device: String,
        controller: Controller<R, M, P>,
        about: About,
    ) -> impl Iterator<Item = BlockEvent> {
        let known = self.entries.len();
        for disk in about.disks {
            self.last_number += 1;
            self.entries.push(Entry {
                number: self.last_number,
                controller: self.controllers.len(),
                name: about.name.clone(),
                disk,
            });
        }
        self.controllers.push((device, controller));
        self.entries[known..].iter().map(Entry::event)
    }

    /// For a new connection.
    pub fn all(&self) -> impl Iterator<Item = BlockEvent> {
        self.entries.iter().map(Entry::event)
    }

    /// Prepares for the loss of power. Returns the controllers that do not.
    pub fn switch_off(&mut self) -> Vec<&str> {
        for (_, controller) in &mut self.controllers {
            controller.announce_power_off();
        }
        let mut end = None;
        let all = self.controllers.iter_mut();
        let busy = all.filter_map(|(device, controller)| {
            let is_ready = controller.wait_for_rest(&mut end);
            (!is_ready).then_some(&**device)
        });
        busy.collect()
    }

    pub fn answer(&mut self, request: &BlockRequest) -> (BlockEvent, Option<Loss>) {
        let (disk, block) = match *request {
            BlockRequest::Read { disk, block } => (disk, block),
            // Nothing was written that could get lost.
            BlockRequest::Flush { .. } => return (BlockEvent::Done, None),
            BlockRequest::Write { .. }
            | BlockRequest::Share
            | BlockRequest::ReadMany { .. }
            | BlockRequest::WriteMany { .. } => return (BlockEvent::Failed, None),
        };
        let mut entries = self.entries.iter();
        let is_there = |entry: &&Entry| entry.number == disk && block < entry.disk.blocks;
        let Some(entry) = entries.find(is_there) else {
            return (BlockEvent::Failed, None);
        };
        let index = entry.controller;
        let (device, controller) = &mut self.controllers[index];
        match controller.read(&entry.disk, block) {
            Ok(data) => (BlockEvent::Data(data), None),
            Err(Fault::Refused(_)) => (BlockEvent::Failed, None),
            Err(Fault::Stopped(reason)) => {
                controller.stop();
                let reason = alloc::format!("{device} {reason}");
                let gone = self
                    .entries
                    .extract_if(.., |entry| entry.controller == index);
                let disks = gone.map(|entry| entry.number).collect();
                (BlockEvent::Failed, Some(Loss { disks, reason }))
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::fake::{Behavior, Fake, Namespace, content};

    fn read(disk: u32, block: u64) -> BlockRequest {
        BlockRequest::Read { disk, block }
    }

    #[test]
    fn a_loss_only_concerns_its_own_controller() {
        let two = Behavior {
            namespaces: vec![Namespace::default(); 2],
            ..Behavior::default()
        };
        let fakes = [Fake::new(two), Fake::new(Behavior::default())];
        let mut disks = Disks::default();
        for (index, fake) in fakes.iter().enumerate() {
            let (controller, about) = fake.start().unwrap();
            let new = disks.add(format!("card {index}"), controller, about);
            assert_eq!(new.count(), 2 - index);
        }
        let numbers = |disks: &Disks<_, _, _>| -> Vec<u32> {
            let numbers = disks.all().map(|event| match event {
                BlockEvent::Disk {
                    disk,
                    blocks,
                    name,
                    read_only: true,
                } => {
                    assert_eq!((blocks, &*name), (1000, "Fast Disk 1"));
                    disk
                }
                other => panic!("{other:?}"),
            });
            numbers.collect()
        };
        assert_eq!(numbers(&disks), [1, 2, 3]);
        for (disk, namespace) in [(1, 1), (2, 2), (3, 1)] {
            let expected = BlockEvent::Data(content(namespace, 9));
            assert_eq!(disks.answer(&read(disk, 9)), (expected, None));
        }
        fakes[0].is_silent.set(true);
        let (answer, loss) = disks.answer(&read(2, 0));
        assert_eq!(answer, BlockEvent::Failed);
        let loss = loss.unwrap();
        assert_eq!(loss.disks, [1, 2]);
        assert!(loss.reason.starts_with("card 0 does not answer to"));
        assert_eq!(numbers(&disks), [3]);
        assert_eq!(disks.answer(&read(1, 0)), (BlockEvent::Failed, None));
        assert!(matches!(
            disks.answer(&read(3, 0)),
            (BlockEvent::Data(_), None)
        ));
        assert_eq!(disks.switch_off(), ["card 0"]);
    }

    #[test]
    fn nothing_is_ever_written() {
        let fake = Fake::new(Behavior::default());
        let (controller, about) = fake.start().unwrap();
        let mut disks = Disks::default();
        let _ = disks.add("card".into(), controller, about);
        let before = fake.commands.borrow().len();
        let write = BlockRequest::Write {
            disk: 1,
            block: 0,
            data: vec![0; 512],
        };
        assert_eq!(disks.answer(&write), (BlockEvent::Failed, None));
        let write_many = BlockRequest::WriteMany {
            disk: 1,
            block: 0,
            count: 1,
        };
        for refused in [BlockRequest::Share, write_many] {
            assert_eq!(disks.answer(&refused), (BlockEvent::Failed, None));
        }
        let flush = BlockRequest::Flush { disk: 1 };
        assert_eq!(disks.answer(&flush), (BlockEvent::Done, None));
        for nonsense in [read(0, 0), read(2, 0), read(1, 1000), read(1, u64::MAX)] {
            assert_eq!(disks.answer(&nonsense), (BlockEvent::Failed, None));
        }
        assert_eq!(fake.commands.borrow().len(), before);
    }
}
