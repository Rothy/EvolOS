//! A cell that was taken over must neither end the chat nor hold it up, because
//! without the chat the PC is of no use. These tests run the chat with the heap and
//! the allocator that it has as a cell.

use std::{
    alloc::{GlobalAlloc, Layout, System},
    cell::Cell,
    format,
    ptr::NonNull,
    sync::{
        Mutex,
        atomic::{AtomicBool, AtomicUsize, Ordering::Relaxed},
    },
    time::{Duration, Instant},
};

use linked_list_allocator::Heap;

use evolos_elements::paint::{Picture, damage};
use evolos_protocol::{
    AutomationEvent, DevicesState, Harm, MAX_THINGS, Thing, ThingId, ThingKind, WindowEvent,
};

use crate::app::{Action, App};

/// As in `main!` of the chat.
const HEAP_OF_THE_CHAT: usize = 48 << 20;
const MAX_MESSAGE: usize = 1024;

/// Gives the thread that asks for it the heap of a cell, with the allocator of a
/// cell. All other threads use that of the system.
struct OfCell;

thread_local! {
    // It is const already, but Clippy does not see that with the GNU tools.
    #[allow(clippy::missing_const_for_thread_local)]
    static IS_CELL: Cell<bool> = const { Cell::new(false) };
}

static CELL: Mutex<Heap> = Mutex::new(Heap::empty());
static IS_FULL: AtomicBool = AtomicBool::new(false);
static MEMORY: AtomicUsize = AtomicUsize::new(0);

// SAFETY: Everything goes to one of two allocators, and the address says which.
unsafe impl GlobalAlloc for OfCell {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        if IS_CELL.get() {
            match CELL.lock().unwrap().allocate_first_fit(layout) {
                Ok(place) => return place.as_ptr(),
                // The cell would end here.
                Err(()) => IS_FULL.store(true, Relaxed),
            }
        }
        // SAFETY: The caller keeps the rules of `alloc`.
        unsafe { System.alloc(layout) }
    }

    unsafe fn dealloc(&self, place: *mut u8, layout: Layout) {
        let start = MEMORY.load(Relaxed);
        if start != 0 && (start..start + HEAP_OF_THE_CHAT).contains(&(place as usize)) {
            let place = NonNull::new(place).unwrap();
            // SAFETY: The address came from this heap.
            return unsafe { CELL.lock().unwrap().deallocate(place, layout) };
        }
        // SAFETY: The caller keeps the rules of `dealloc`.
        unsafe { System.dealloc(place, layout) }
    }
}

#[global_allocator]
static HEAP: OfCell = OfCell;

/// Runs this with the memory of the chat. Returns the bytes in use at its end, or
/// `None` if the memory was not enough.
fn in_the_chat(run: impl FnOnce()) -> Option<usize> {
    let layout = Layout::from_size_align(HEAP_OF_THE_CHAT, 4096).unwrap();
    // SAFETY: The size is not zero, and nobody ever gives this memory back.
    let memory = unsafe { System.alloc(layout) };
    MEMORY.store(memory as usize, Relaxed);
    // SAFETY: The memory is new and stays.
    unsafe { CELL.lock().unwrap().init(memory, HEAP_OF_THE_CHAT) }
    IS_CELL.set(true);
    run();
    IS_CELL.set(false);
    let used = CELL.lock().unwrap().used();
    (!IS_FULL.load(Relaxed)).then_some(used)
}

/// Each text is as long as the view keeps it, and all fit into one message.
fn thing(number: usize) -> AutomationEvent {
    let text = "\u{23A}".repeat(120);
    let name = format!("{number:0>120}");
    assert!(name.len() + 3 * text.len() + 64 < MAX_MESSAGE);
    AutomationEvent::Thing(Thing {
        measured: None,
        id: ThingId {
            owner: [7; 16],
            name,
        },
        kind: ThingKind::Output,
        about: text.clone(),
        harm: Harm::Harmless,
        from: text.clone(),
        room: Some(text),
        desired: Some(true),
        reported: None,
        changed_elsewhere: None,
        is_reached: true,
        may_switch: true,
    })
}

/// As the program does it.
fn draw(app: &mut App, picture: &mut Picture) {
    let items = app.view();
    let area = damage(&[], &items).intersection(picture.whole());
    picture.paint(&items, area, &mut app.fonts);
}

/// Things that a taken-over Automation made up, and one change of them.
#[test]
fn a_taken_over_automation_cannot_hold_up_the_chat() {
    /// Far more than a person waits for, and enough for a slow computer.
    const LONG: Duration = Duration::from_secs(3);
    let (mut filling, mut drawing) = (Duration::ZERO, Duration::ZERO);
    let used = in_the_chat(|| {
        let (width, height) = (1920, 1080);
        let mut app = App::new();
        let mut picture = Picture::new(width as i32, height as i32);
        app.tick(Duration::from_secs(100));
        app.window(WindowEvent::Surface { width, height });
        app.automation_connected();
        app.act(Action::OpenAutomation);
        draw(&mut app, &mut picture);
        let clock = Instant::now();
        for number in 0..MAX_THINGS {
            app.automation(thing(number));
        }
        app.automation(AutomationEvent::Devices(DevicesState::Active));
        filling = clock.elapsed();
        let clock = Instant::now();
        draw(&mut app, &mut picture);
        super::tests::to_things(&mut app);
        draw(&mut app, &mut picture);
        drawing = clock.elapsed();
    });
    assert!(used.is_some(), "no memory left, so the chat ended");
    assert!(
        filling < LONG && drawing < LONG,
        "{filling:?} to hear of all things, {drawing:?} for the net and the list"
    );
}
