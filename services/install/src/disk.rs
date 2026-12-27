//! One disk at the other end of a channel.

use alloc::vec::Vec;
use core::time::Duration;
use evolos_cell::{Handle, Registers, api::Rights, now, wait};
use evolos_protocol::{BLOCK, BlockEvent, BlockRequest, Link, MANY_BLOCKS};
use evolos_storage::fat::Disk;

/// Whoever has the disk gives up earlier than this.
const LONGEST: Duration = Duration::from_secs(60);
const RETRY: Duration = Duration::from_millis(1);

pub struct Lent {
    link: Link<BlockRequest, BlockEvent>,
    number: u32,
    pub blocks: u64,
    shared: Registers<'static>,
}

impl Lent {
    /// `None` if there is no disk.
    pub fn open(mut link: Link<BlockRequest, BlockEvent>) -> Option<Self> {
        let BlockEvent::Disk { disk, blocks, .. } = next(&mut link)? else {
            return None;
        };
        let memory = Handle::memory((MANY_BLOCKS * BLOCK) as u64).ok()?;
        let shared = Registers::map(&memory).ok()?;
        let rights = Rights::READ.union(Rights::WRITE);
        link.give(&BlockRequest::Share, memory, rights).ok()?;
        (next(&mut link)? == BlockEvent::Done).then_some(Lent {
            link,
            number: disk,
            blocks,
            shared,
        })
    }

    fn ask(&mut self, request: &BlockRequest) -> Option<BlockEvent> {
        self.link.send(request).ok()?;
        next(&mut self.link)
    }

    fn is_done(&mut self, request: &BlockRequest) -> Option<()> {
        (self.ask(request)? == BlockEvent::Done).then_some(())
    }
}

fn next(link: &mut Link<BlockRequest, BlockEvent>) -> Option<BlockEvent> {
    let deadline = now() + LONGEST;
    loop {
        link.flush().ok()?;
        if let Some((event, _)) = link.receive().ok()? {
            return Some(event);
        }
        let left = deadline.checked_sub(now())?;
        let limit = if link.is_behind() { RETRY } else { left };
        let _ = wait(&[link.handle()], Some(limit));
    }
}

impl Disk for Lent {
    fn read(&mut self, block: u64) -> Option<Vec<u8>> {
        let disk = self.number;
        match self.ask(&BlockRequest::Read { disk, block })? {
            BlockEvent::Data(data) if data.len() == BLOCK => Some(data),
            _ => None,
        }
    }

    fn write(&mut self, block: u64, data: &[u8]) -> Option<()> {
        self.write_many(block, data)
    }

    fn flush(&mut self) -> Option<()> {
        let disk = self.number;
        self.is_done(&BlockRequest::Flush { disk })
    }

    fn read_many(&mut self, block: u64, count: usize) -> Option<Vec<u8>> {
        let (disk, blocks) = (self.number, count as u32);
        self.is_done(&BlockRequest::ReadMany {
            disk,
            block,
            count: blocks,
        })?;
        let words = (0..count * BLOCK).step_by(8);
        let words = words.map(|place| self.shared.read::<u64>(place));
        Some(words.flat_map(u64::to_le_bytes).collect())
    }

    fn write_many(&mut self, block: u64, data: &[u8]) -> Option<()> {
        for (index, word) in data.as_chunks().0.iter().enumerate() {
            self.shared.write(index * 8, u64::from_le_bytes(*word));
        }
        let (disk, count) = (self.number, (data.len() / BLOCK) as u32);
        self.is_done(&BlockRequest::WriteMany { disk, block, count })
    }
}
