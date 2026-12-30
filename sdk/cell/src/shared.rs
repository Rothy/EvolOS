use crate::{Handle, Registers, Word, api::Error};

const PAGE: usize = crate::api::PAGE as usize;

/// Registers of a device, or memory shared with it.
pub trait Memory {
    fn read<T: Word>(&self, offset: usize) -> T;
    fn write<T: Word>(&self, offset: usize, value: T);
}

/// Memory of this cell that the device reaches as well.
pub trait DeviceMemory: Memory {
    /// Address as the device sees it.
    fn bus(&self) -> u64;

    /// Takes these bytes out of the caches of the processor. Only a device that
    /// does not look into them needs this, after writing and before reading.
    fn flush(&self, offset: usize, bytes: usize);
}

/// Memory that the cell and its device both reach.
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

    pub fn clear(&self, bytes: usize) {
        for offset in (0..bytes).step_by(8) {
            self.write(offset, 0u64);
        }
    }
}

impl Memory for Shared {
    fn read<T: Word>(&self, offset: usize) -> T {
        self.memory.read(self.start + offset)
    }

    fn write<T: Word>(&self, offset: usize, value: T) {
        self.memory.write(self.start + offset, value);
    }
}

impl DeviceMemory for Shared {
    fn bus(&self) -> u64 {
        self.bus + self.start as u64
    }

    fn flush(&self, offset: usize, bytes: usize) {
        self.memory.flush(self.start + offset, bytes);
    }
}

impl Memory for Registers<'_> {
    fn read<T: Word>(&self, offset: usize) -> T {
        Registers::read(self, offset)
    }

    fn write<T: Word>(&self, offset: usize, value: T) {
        Registers::write(self, offset, value);
    }
}
