//! Memory for the data structures of the kernel itself.

use core::{
    alloc::{GlobalAlloc, Layout},
    cell::UnsafeCell,
    ptr::{self, NonNull},
};
use linked_list_allocator::Heap;

struct KernelHeap(UnsafeCell<Heap>);

// SAFETY: Only one processor runs until the kernel lock exists, and afterwards
// only the holder of the lock allocates.
unsafe impl Sync for KernelHeap {}

#[global_allocator]
static HEAP: KernelHeap = KernelHeap(UnsafeCell::new(Heap::empty()));

// SAFETY: Passes everything on to an allocator with the same contract.
unsafe impl GlobalAlloc for KernelHeap {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        // SAFETY: See `Sync` above.
        unsafe { &mut *self.0.get() }
            .allocate_first_fit(layout)
            .map_or(ptr::null_mut(), NonNull::as_ptr)
    }

    unsafe fn dealloc(&self, address: *mut u8, layout: Layout) {
        if let Some(address) = NonNull::new(address) {
            // SAFETY: See `Sync` above. The address came from `alloc`.
            unsafe { (*self.0.get()).deallocate(address, layout) }
        }
    }
}

pub fn free() -> usize {
    // SAFETY: See `Sync` above.
    unsafe { (*HEAP.0.get()).free() }
}

/// # Safety
/// The memory must belong to the heap from now on. Runs once.
pub unsafe fn init(start: NonNull<u8>, bytes: usize) {
    // SAFETY: Guaranteed by the caller.
    unsafe { (*HEAP.0.get()).init(start.as_ptr(), bytes) }
}
