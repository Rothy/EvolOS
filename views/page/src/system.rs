//! What `std` and the program need from the cell: a start, a heap and six functions.

use std::{
    alloc::{GlobalAlloc, Layout, alloc},
    ptr::{self, NonNull},
    slice,
};

use evolos_cell::{Handle, api::Call, exit, log, raw_call, spawn_thread, sync::Mutex};
use linked_list_allocator::Heap;

/// The heap grows by this much. It never shrinks, because a cell ends with its page.
const HEAP_STEP: usize = 16 << 20;
const MOST_PARTS: usize = 16;
/// Styles and layout go deep. The first stack of a cell has only 256 KiB.
const STACK_BYTES: u64 = 4 << 20;

struct Parts {
    parts: [Heap; MOST_PARTS],
    count: usize,
    used: usize,
    most: usize,
}

impl Parts {
    fn allocate(&mut self, layout: Layout) -> Option<NonNull<u8>> {
        let ready = &mut self.parts[..self.count];
        let place = ready
            .iter_mut()
            .find_map(|part| part.allocate_first_fit(layout).ok());
        let place = place.or_else(|| self.grow(layout)?.allocate_first_fit(layout).ok())?;
        self.used += layout.size();
        self.most = self.most.max(self.used);
        Some(place)
    }

    fn grow(&mut self, layout: Layout) -> Option<&mut Heap> {
        let part = self.parts.get_mut(self.count)?;
        // The heap keeps a few words next to what it gives away.
        let needed = layout.size().checked_add(layout.align())?;
        let bytes = needed.checked_add(4096)?.next_multiple_of(HEAP_STEP);
        let memory = Handle::memory(bytes as u64).ok()?.map(true).ok()?;
        // SAFETY: The memory is new and mapped until the cell ends.
        unsafe { part.init(memory, bytes) }
        self.count += 1;
        Some(part)
    }

    fn part_of(&mut self, address: NonNull<u8>) -> Option<&mut Heap> {
        let address = address.as_ptr();
        self.parts[..self.count]
            .iter_mut()
            .find(|part| (part.bottom()..part.top()).contains(&address))
    }
}

struct CellHeap(Mutex<Parts>);

#[global_allocator]
static HEAP: CellHeap = CellHeap(Mutex::new(Parts {
    parts: [const { Heap::empty() }; MOST_PARTS],
    count: 0,
    used: 0,
    most: 0,
}));

// SAFETY: Passes everything on to allocators with the same contract.
unsafe impl GlobalAlloc for CellHeap {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        let place = self.0.lock().allocate(layout);
        place.map_or(ptr::null_mut(), NonNull::as_ptr)
    }

    unsafe fn dealloc(&self, address: *mut u8, layout: Layout) {
        let mut parts = self.0.lock();
        if let Some(address) = NonNull::new(address)
            && let Some(part) = parts.part_of(address)
        {
            // SAFETY: The address came from this part.
            unsafe { part.deallocate(address, layout) }
            parts.used -= layout.size();
        }
    }
}

/// MiB in use now and at most.
pub fn memory() -> (usize, usize) {
    let parts = HEAP.0.lock();
    (parts.used >> 20, parts.most >> 20)
}

#[unsafe(no_mangle)]
extern "C" fn _start() -> ! {
    if spawn_thread(STACK_BYTES, crate::show).is_err() {
        log!("no memory for the stack");
        exit(102)
    }
    // SAFETY: Ends this thread, which owns nothing. `std` believes in a single
    // thread, so from now on there is only the other one.
    unsafe { raw_call(Call::ThreadExit as u64, [0; 6]) };
    unreachable!("the thread has ended")
}

/// # Safety
/// The text is valid.
unsafe fn text<'a>(start: *const u8, bytes: usize) -> std::borrow::Cow<'a, str> {
    // SAFETY: Guaranteed by the caller.
    String::from_utf8_lossy(unsafe { slice::from_raw_parts(start, bytes) })
}

#[unsafe(no_mangle)]
unsafe extern "C" fn sys_alloc_aligned(bytes: usize, align: usize) -> *mut u8 {
    match Layout::from_size_align(bytes.max(1), align) {
        // SAFETY: The size is not zero.
        Ok(layout) => unsafe { alloc(layout) },
        Err(_) => ptr::null_mut(),
    }
}

#[unsafe(no_mangle)]
unsafe extern "C" fn sys_alloc_words(words: usize) -> *mut u32 {
    // SAFETY: Same contract.
    unsafe { sys_alloc_aligned(words * size_of::<u32>(), align_of::<u32>()) }.cast()
}

#[unsafe(no_mangle)]
unsafe extern "C" fn sys_rand(target: *mut u32, words: usize) {
    for index in 0..words {
        // SAFETY: The caller has room for this many words.
        unsafe { target.add(index).write(evolos_cell::random() as u32) }
    }
}

#[unsafe(no_mangle)]
unsafe extern "C" fn sys_write(_to: u32, start: *const u8, bytes: usize) {
    // SAFETY: Guaranteed by the caller.
    for line in unsafe { text(start, bytes) }.lines() {
        log!("{line}");
    }
}

#[unsafe(no_mangle)]
unsafe extern "C" fn sys_panic(start: *const u8, bytes: usize) -> ! {
    // SAFETY: Guaranteed by the caller.
    log!("stopped: {}", unsafe { text(start, bytes) });
    exit(101)
}

/// There are no environment variables.
#[unsafe(no_mangle)]
extern "C" fn sys_getenv(_: *mut u32, _: usize, _: *const u8, _: usize) -> usize {
    usize::MAX
}
