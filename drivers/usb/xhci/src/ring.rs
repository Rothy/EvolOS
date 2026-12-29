//! The rings of commands and events in the memory shared with the controller.

use evolos_cell::{DeviceMemory, Memory, Shared};

pub const PAGE: usize = 4096;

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
    /// Without the link back to the start.
    blocks: usize,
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
            blocks: Ring::BLOCKS,
            next: 0,
            cycle: CYCLE,
        }
    }

    /// Takes over a whole zeroed page.
    pub fn with_page(memory: Shared) -> Ring {
        Ring {
            blocks: PAGE / Block::BYTES - 1,
            ..Ring::new(memory)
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
        if self.next == self.blocks {
            let chain = block.control & 1 << 4;
            let link = Block::new(LINK, self.memory.bus(), 0, TOGGLE | chain);
            self.put(self.blocks, link);
            self.next = 0;
            self.cycle ^= CYCLE;
        }
        self.memory.at(index * Block::BYTES).bus()
    }

    /// Index of a block by its address.
    pub fn index(&self, address: u64) -> Option<usize> {
        let offset = address.checked_sub(self.memory.bus())? as usize;
        let index = offset / Block::BYTES;
        (offset.is_multiple_of(Block::BYTES) && index < self.blocks).then_some(index)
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
