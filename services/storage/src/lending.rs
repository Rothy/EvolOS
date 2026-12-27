//! Lets the installer read the disk that EvolOS started from.

use alloc::{string::String, vec::Vec};
use evolos_cell::{Handle, Registers, api::Error};
use evolos_protocol::{BLOCK, BlockEvent, BlockRequest, Link, MANY_BLOCKS};
use evolos_storage::{Disks, fat::Disk};

use crate::{Blocks, fill};

/// The number that the installer knows it by.
const DISK: u32 = 1;

pub struct Lending {
    link: Link<BlockEvent, BlockRequest>,
    /// The number and the blocks of the disk.
    disk: Option<(u32, u64)>,
    shared: Option<Registers<'static>>,
}

impl Lending {
    pub fn new(channel: Handle, disk: Option<(u32, u64)>) -> Result<Self, Error> {
        let mut link = Link::new(channel);
        link.send(&match disk {
            Some((_, blocks)) => BlockEvent::Disk {
                disk: DISK,
                blocks,
                name: String::new(),
                read_only: true,
                inside: None,
            },
            None => BlockEvent::Gone { disk: DISK },
        })?;
        Ok(Lending {
            link,
            disk,
            shared: None,
        })
    }

    pub fn handle(&self) -> &Handle {
        self.link.handle()
    }

    pub fn is_behind(&self) -> bool {
        self.link.is_behind()
    }

    /// Answers one request, so that settings never wait long.
    pub fn serve(&mut self, blocks: &mut Blocks) -> Result<(), Error> {
        self.link.flush()?;
        if self.link.is_behind() {
            return Ok(());
        }
        let Some((request, handle)) = self.link.receive()? else {
            return Ok(());
        };
        let answer = self.answer(request, handle, blocks);
        self.link.send(&answer.unwrap_or(BlockEvent::Failed))
    }

    fn answer(
        &mut self,
        request: BlockRequest,
        handle: Option<Handle>,
        blocks: &mut Blocks,
    ) -> Option<BlockEvent> {
        let (disk, size) = self.disk?;
        let mut disk = blocks.disk(disk, size);
        match request {
            BlockRequest::Read { disk: DISK, block } => disk.read(block).map(BlockEvent::Data),
            BlockRequest::Share if self.shared.is_none() => {
                let shared = Registers::map(&handle?).ok()?;
                let fits = shared.bytes() == MANY_BLOCKS * BLOCK;
                self.shared = fits.then_some(shared);
                fits.then_some(BlockEvent::Done)
            }
            BlockRequest::ReadMany {
                disk: DISK,
                block,
                count: count @ 1..,
            } if count as usize <= MANY_BLOCKS => {
                let shared = self.shared?;
                let data: Vec<u8> = disk.read_many(block, count as usize)?;
                fill(&shared, &data);
                Some(BlockEvent::Done)
            }
            _ => None,
        }
    }
}
