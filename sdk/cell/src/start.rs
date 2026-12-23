//! Start of a cell, its heap and its end after an error.

use core::{
    alloc::{GlobalAlloc, Layout},
    panic::PanicInfo,
    ptr::{self, NonNull},
};
use linked_list_allocator::Heap;

use crate::{Handle, exit, log, sync::Mutex};

struct CellHeap(Mutex<Heap>);

#[global_allocator]
static HEAP: CellHeap = CellHeap(Mutex::new(Heap::empty()));

// SAFETY: Passes everything on to an allocator with the same contract.
unsafe impl GlobalAlloc for CellHeap {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        let place = self.0.lock().allocate_first_fit(layout);
        place.map_or(ptr::null_mut(), NonNull::as_ptr)
    }

    unsafe fn dealloc(&self, address: *mut u8, layout: Layout) {
        if let Some(address) = NonNull::new(address) {
            // SAFETY: The address came from `alloc`.
            unsafe { self.0.lock().deallocate(address, layout) }
        }
    }
}

pub fn start(main: fn(), heap_bytes: u64) -> ! {
    let memory = Handle::memory(heap_bytes).and_then(|memory| memory.map(true));
    let Ok(memory) = memory else {
        log!("no memory for the heap");
        exit(102)
    };
    // SAFETY: The memory is new and mapped until the cell ends.
    unsafe { HEAP.0.lock().init(memory, heap_bytes as usize) }
    main();
    exit(0)
}

#[panic_handler]
fn panic(info: &PanicInfo) -> ! {
    match info.location() {
        Some(place) => log!("stopped at {place}: {}", info.message()),
        None => log!("stopped: {}", info.message()),
    }
    exit(101)
}
