//! Memory shared with the controller, and the rings of commands in it.

use evolos_cell::{Handle, Registers, Word, api::Error};

pub const PAGE: usize = 4096;

/// A piece of memory the controller can reach.
#[derive(Clone, Copy)]
pub struct Shared {
    memory: Registers<'static>,
    start: usize,
    bus: u64,
}

impl Shared {
    /// The memory is new, so it is zero.
    pub fn new(dma: &Handle, pages: usize) -> Result<Shared, Error> {
        let handle = dma.dma_memory((pages * PAGE) as u64)?;
        Ok(Shared {
            memory: Registers::map(&handle)?,
            start: 0,
            bus: handle.physical()?,
        })
    }

    pub fn page(&self, number: usize) -> Shared {
        self.at(number * PAGE)
    }

    pub fn at(&self, offset: usize) -> Shared {
        Shared {
            start: self.start + offset,
            ..*self
        }
    }

    /// Address as the controller sees it.
    pub fn bus(&self) -> u64 {
        self.bus + self.start as u64
    }

    pub fn read<T: Word>(&self, offset: usize) -> T {
        self.memory.read(self.start + offset)
    }

    pub fn write<T: Word>(&self, offset: usize, value: T) {
        self.memory.write(self.start + offset, value);
    }

    pub fn clear(&self, bytes: usize) {
        for offset in (0..bytes).step_by(8) {
            self.write(offset, 0u64);
        }
    }
}

/// What the controller reads and writes: a parameter, a status and a control
/// word.
#[derive(Clone, Copy, Debug)]
pub struct Block {
    pub parameter: u64,
    pub status: u32,
    pub control: u32,
}

impl Block {
    pub const BYTES: usize = 16;

    pub const fn new(kind: u32, parameter: u64, status: u32, flags: u32) -> Block {
        Block {
            parameter,
            status,
            control: kind << 10 | flags,
        }
    }

    pub fn kind(&self) -> u32 {
        self.control >> 10 & 0x3F
    }
}

const CYCLE: u32 = 1;

/// Blocks for the controller to read.
pub struct Ring {
    memory: Shared,
    next: usize,
    cycle: u32,
}

impl Ring {
    pub const BLOCKS: usize = 16;
    /// With the link back to the start.
    pub const BYTES: usize = (Ring::BLOCKS + 1) * Block::BYTES;

    /// Takes over zeroed memory.
    pub fn new(memory: Shared) -> Ring {
        Ring {
            memory,
            next: 0,
            cycle: CYCLE,
        }
    }

    /// Where the controller has to continue, with the cycle it finds there.
    pub fn position(&self) -> u64 {
        self.memory.at(self.next * Block::BYTES).bus() | u64::from(self.cycle)
    }

    pub fn next_index(&self) -> usize {
        self.next
    }

    fn put(&self, index: usize, block: Block) {
        let offset = index * Block::BYTES;
        self.memory.write(offset, block.parameter);
        self.memory.write(offset + 8, block.status);
        // The cycle makes the block valid, so it comes last.
        self.memory.write(offset + 12, block.control | self.cycle);
    }

    /// Returns the address of the block.
    pub fn push(&mut self, block: Block) -> u64 {
        const LINK: u32 = 6;
        const TOGGLE: u32 = 1 << 1;
        let index = self.next;
        self.put(index, block);
        self.next += 1;
        if self.next == Ring::BLOCKS {
            let chain = block.control & 1 << 4;
            let link = Block::new(LINK, self.memory.bus(), 0, TOGGLE | chain);
            self.put(Ring::BLOCKS, link);
            self.next = 0;
            self.cycle ^= CYCLE;
        }
        self.memory.at(index * Block::BYTES).bus()
    }

    /// Index of a block by its address.
    pub fn index(&self, address: u64) -> Option<usize> {
        let offset = address.checked_sub(self.memory.bus())? as usize;
        let index = offset / Block::BYTES;
        (offset.is_multiple_of(Block::BYTES) && index < Ring::BLOCKS).then_some(index)
    }
}

/// What the controller reports, in one page.
pub struct Events {
    memory: Shared,
    next: usize,
    cycle: u32,
}

impl Events {
    pub const BLOCKS: usize = PAGE / Block::BYTES;

    pub fn new(memory: Shared) -> Events {
        Events {
            memory,
            next: 0,
            cycle: CYCLE,
        }
    }

    /// Address of the next event.
    pub fn position(&self) -> u64 {
        self.memory.at(self.next * Block::BYTES).bus()
    }

    pub fn next(&mut self) -> Option<Block> {
        let offset = self.next * Block::BYTES;
        let control: u32 = self.memory.read(offset + 12);
        if control & CYCLE != self.cycle {
            return None;
        }
        let block = Block {
            parameter: self.memory.read(offset),
            status: self.memory.read(offset + 8),
            control,
        };
        self.next += 1;
        if self.next == Events::BLOCKS {
            self.next = 0;
            self.cycle ^= CYCLE;
        }
        Some(block)
    }
}
