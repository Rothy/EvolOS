//! All disks of all controllers. The storage service only reads them. A disk
//! that the manager opened belongs to one other connection until it closes.

use crate::controller::{AT_ONCE, About, Controller, Disk, Fault, OpenDisk};
use alloc::{string::String, vec, vec::Vec};
use core::{ops::Range, time::Duration};
use evolos_cell::{DeviceMemory, Memory};
use evolos_protocol::{BLOCK, BlockEvent, BlockRequest, ChosenDisk, InnerDisk, MANY_BLOCKS};

struct Entry {
    number: u32,
    controller: usize,
    name: String,
    disk: Disk,
    /// For the connection it belongs to.
    open: Option<OpenDisk>,
}

impl Entry {
    fn event(&self) -> BlockEvent {
        BlockEvent::Disk {
            disk: self.number,
            blocks: self.disk.blocks,
            name: self.name.clone(),
            read_only: self.open.is_none(),
            inside: Some(InnerDisk {
                number: self.number,
                block: self.disk.own_block(),
            }),
        }
    }

    fn is(&self, chosen: &ChosenDisk) -> bool {
        self.number == chosen.number
            && self.disk.blocks.checked_mul(BLOCK as u64) == Some(chosen.bytes)
            && self.name == chosen.name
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
                open: None,
            });
        }
        self.controllers.push((device, controller));
        self.entries[known..].iter().map(Entry::event)
    }

    /// For a new connection of the storage service.
    pub fn all(&self) -> impl Iterator<Item = BlockEvent> {
        let mut entries = self.entries.iter();
        core::iter::from_fn(move || entries.find(|entry| entry.open.is_none())).map(Entry::event)
    }

    /// Opens a disk if it is exactly the chosen one. It gets a new number,
    /// which comes with the event.
    pub fn open(&mut self, chosen: &ChosenDisk) -> Option<(u32, BlockEvent)> {
        let mut entries = self.entries.iter_mut();
        let entry = entries.find(|entry| entry.open.is_none() && entry.is(chosen))?;
        entry.open = Some(OpenDisk::new(entry.disk.clone())?);
        self.last_number += 1;
        entry.number = self.last_number;
        Some((entry.number, entry.event()))
    }

    /// From now on, it can only be read again. The new number makes everybody
    /// look at it afresh.
    pub fn close(&mut self, number: u32) -> Option<BlockEvent> {
        let mut entries = self.entries.iter_mut();
        let entry = entries.find(|entry| entry.number == number && entry.open.is_some())?;
        entry.open = None;
        self.last_number += 1;
        entry.number = self.last_number;
        Some(entry.event())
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

    /// Answers the storage service, which can change nothing.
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
        let is_there = |entry: &&Entry| {
            entry.number == disk && entry.open.is_none() && block < entry.disk.blocks
        };
        let Some(entry) = entries.find(is_there) else {
            return (BlockEvent::Failed, None);
        };
        let index = entry.controller;
        let result = self.controllers[index].1.read(&entry.disk, block);
        self.finish(index, result.map(BlockEvent::Data))
    }

    /// Answers the connection that the disk with this number belongs to.
    pub fn answer_owner(
        &mut self,
        number: u32,
        request: &BlockRequest,
        shared: Option<&impl Memory>,
    ) -> (BlockEvent, Option<Loss>) {
        let mut entries = self.entries.iter();
        let entry = entries.find(|entry| entry.number == number);
        let Some((entry, disk)) = entry.and_then(|entry| Some((entry, entry.open.as_ref()?)))
        else {
            return (BlockEvent::Failed, None);
        };
        let index = entry.controller;
        let controller = &mut self.controllers[index].1;
        let is_there = |disk: u32, block: u64, count: u32| {
            let end = block.checked_add(count.into());
            disk == number
                && (1..=MANY_BLOCKS as u32).contains(&count)
                && end.is_some_and(|end| end <= entry.disk.blocks)
        };
        let result = match (request, shared) {
            (&BlockRequest::Read { disk: meant, block }, _) if is_there(meant, block, 1) => {
                controller.read_row(disk, block, 1).map(BlockEvent::Data)
            }
            (
                &BlockRequest::Write {
                    disk: meant,
                    block,
                    ref data,
                },
                _,
            ) if is_there(meant, block, 1) && data.len() == BLOCK => controller
                .write_row(disk, block, data)
                .map(|()| BlockEvent::Done),
            (&BlockRequest::Flush { disk: meant }, _) if meant == number => {
                controller.flush(disk).map(|()| BlockEvent::Done)
            }
            (
                &BlockRequest::ReadMany {
                    disk: meant,
                    block,
                    count,
                },
                Some(shared),
            ) if is_there(meant, block, count) => rows(count)
                .try_for_each(|row| {
                    let first = block + row.start as u64;
                    let data = controller.read_row(disk, first, row.len())?;
                    put(shared, row.start * BLOCK, &data);
                    Ok(())
                })
                .map(|()| BlockEvent::Done),
            (
                &BlockRequest::WriteMany {
                    disk: meant,
                    block,
                    count,
                },
                Some(shared),
            ) if is_there(meant, block, count) => rows(count)
                .try_for_each(|row| {
                    let data = get(shared, row.start * BLOCK, row.len() * BLOCK);
                    controller.write_row(disk, block + row.start as u64, &data)
                })
                .map(|()| BlockEvent::Done),
            _ => Ok(BlockEvent::Failed),
        };
        self.finish(index, result)
    }

    /// Everything on a controller is lost if it stopped.
    fn finish(
        &mut self,
        index: usize,
        result: Result<BlockEvent, Fault>,
    ) -> (BlockEvent, Option<Loss>) {
        match result {
            Ok(answer) => (answer, None),
            Err(Fault::Refused(_)) => (BlockEvent::Failed, None),
            Err(Fault::Stopped(reason)) => {
                let (device, controller) = &self.controllers[index];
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

/// Many blocks in parts that the page for data can hold.
fn rows(count: u32) -> impl Iterator<Item = Range<usize>> {
    let count = count as usize;
    let starts = (0..count).step_by(AT_ONCE);
    starts.map(move |start| start..count.min(start + AT_ONCE))
}

fn put(memory: &impl Memory, start: usize, data: &[u8]) {
    let (words, _) = data.as_chunks();
    for (index, word) in words.iter().enumerate() {
        memory.write(start + index * 8, u64::from_le_bytes(*word));
    }
}

fn get(memory: &impl Memory, start: usize, bytes: usize) -> Vec<u8> {
    let mut data = vec![0; bytes];
    let (words, _) = data.as_chunks_mut();
    for (index, word) in words.iter_mut().enumerate() {
        *word = memory.read::<u64>(start + index * 8).to_le_bytes();
    }
    data
}

#[cfg(test)]
mod tests;
