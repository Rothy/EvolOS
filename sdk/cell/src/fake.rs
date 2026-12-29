//! Memory for tests on a development computer.

use crate::{DeviceMemory, Memory, Word};
use alloc::{rc::Rc, vec::Vec};
use core::cell::UnsafeCell;

/// Takes the place of registers or of memory shared with a device. A clone
/// is the same memory, for the other side.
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
        unsafe { self.words.as_ptr().byte_add(offset).cast::<T>().cast_mut() }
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

    fn flush(&self, _offset: usize, _bytes: usize) {}
}
