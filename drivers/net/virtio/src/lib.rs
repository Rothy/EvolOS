//! Driver logic for VirtIO network cards, without the hardware.
//! `SOURCES.md` names the source of every constant.
#![cfg_attr(not(test), no_std)]

extern crate alloc;

pub mod card;
pub mod queue;

use evolos_cell::{Shared, Word};

/// Memory of the device, or memory shared with it.
pub trait Memory {
    fn read<T: Word>(&self, offset: usize) -> T;
    fn write<T: Word>(&self, offset: usize, value: T);
}

/// Memory of this cell that the device reaches as well.
pub trait DeviceMemory: Memory {
    /// Address as the device sees it.
    fn bus(&self) -> u64;
}

impl Memory for Shared {
    fn read<T: Word>(&self, offset: usize) -> T {
        Shared::read(self, offset)
    }

    fn write<T: Word>(&self, offset: usize, value: T) {
        Shared::write(self, offset, value);
    }
}

impl DeviceMemory for Shared {
    fn bus(&self) -> u64 {
        Shared::bus(self)
    }
}

#[cfg(test)]
mod fake {
    use super::*;
    use std::{cell::UnsafeCell, rc::Rc};

    #[derive(Clone)]
    pub struct Ram {
        words: Rc<Vec<UnsafeCell<u64>>>,
        bus: u64,
    }

    impl Ram {
        pub fn new(bytes: usize, bus: u64) -> Ram {
            let words = (0..bytes.div_ceil(8)).map(|_| UnsafeCell::new(0)).collect();
            Ram {
                words: Rc::new(words),
                bus,
            }
        }

        fn place<T>(&self, offset: usize) -> *mut T {
            assert!(offset + size_of::<T>() <= self.words.len() * 8);
            assert!(offset.is_multiple_of(align_of::<T>()));
            // SAFETY: Checked to be inside.
            unsafe { self.words[0].get().byte_add(offset).cast() }
        }
    }

    impl Memory for Ram {
        fn read<T: Word>(&self, offset: usize) -> T {
            // SAFETY: `place` checked the address.
            unsafe { T::load(self.place(offset)) }
        }

        fn write<T: Word>(&self, offset: usize, value: T) {
            // SAFETY: `place` checked the address, and nobody holds references.
            unsafe { value.store(self.place(offset)) }
        }
    }

    impl DeviceMemory for Ram {
        fn bus(&self) -> u64 {
            self.bus
        }
    }
}
