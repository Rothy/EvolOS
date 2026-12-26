//! A longer stay at a chip, to save its memory and to put something else there.
//!
//! The chip adds up what it has in its memory. So each piece is known to be
//! right, in both directions, before the next one begins.

use alloc::{boxed::Box, collections::VecDeque, rc::Rc, vec, vec::Vec};
use core::{
    cell::RefCell,
    future::poll_fn,
    pin::Pin,
    task::{Context, Poll, Waker},
    time::Duration,
};

use md5::{Digest, Md5};

use crate::{
    Adapter, Details, SPEED,
    chip::Chip,
    line::{Line, Todo},
    look::details,
    rom::{BLOCK, Rom},
};

/// All orders are about one piece. The memory is erased in pieces of this size.
pub const PIECE: usize = 64 << 10;

/// With an adapter between, most of the time goes into waiting for it.
const FAST: u32 = 921_600;
const TRIES: usize = 3;

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Order {
    /// Reads the piece that starts here.
    Read(u32),
    /// Replaces the piece that starts here. A shorter one is filled up with what
    /// an empty memory has.
    Write(u32, Vec<u8>),
    /// Starts the chip normally.
    Leave,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Event {
    /// The chip waits for orders. If it is not [`Details::is_open`], it takes
    /// only [`Order::Leave`].
    Arrived(Details),
    /// The chip says that its memory has exactly this.
    Read(Vec<u8>),
    /// The chip says that its memory has exactly what was ordered.
    Written,
    /// The order did not work, also not after several tries. The piece can have
    /// any content if it was to be written.
    Failed,
    /// The end.
    Left,
    /// The end, because nothing answered.
    Silent,
}

#[derive(Debug, PartialEq, Eq)]
pub struct Step {
    /// Do this now, in this order.
    pub todo: Vec<Todo>,
    /// While nobody gives a new order, nothing is on its way, so this may take
    /// its time.
    pub event: Option<Event>,
}

/// It restarts whatever is there. It gives no order by itself and knows no
/// reason: whoever uses it asks a person and saves the old content first.
pub struct Visit {
    line: Rc<Line>,
    desk: Rc<Desk>,
    work: Pin<Box<dyn Future<Output = ()>>>,
    is_over: bool,
}

#[derive(Default)]
struct Desk {
    orders: RefCell<VecDeque<Order>>,
    events: RefCell<VecDeque<Event>>,
}

impl Visit {
    pub fn new(adapter: Option<Adapter>) -> Self {
        let line = Rc::new(Line::default());
        let desk = Rc::new(Desk::default());
        let inside = adapter == Some(Adapter::Espressif);
        Self {
            work: Box::pin(visit(line.clone(), desk.clone(), inside)),
            line,
            desk,
            is_over: false,
        }
    }

    /// Each order gets one event, one after the other.
    pub fn order(&mut self, order: Order) {
        self.desk.orders.borrow_mut().push_back(order);
    }

    /// Call it when something arrived, after an order, and at least every few
    /// milliseconds. The time may start anywhere, but never goes back.
    pub fn next(&mut self, now: Duration, arrived: &[u8]) -> Step {
        self.line.now.set(now);
        self.line.arrived(arrived);
        let mut context = Context::from_waker(Waker::noop());
        if !self.is_over {
            self.is_over = self.work.as_mut().poll(&mut context).is_ready();
        }
        Step {
            todo: self.line.todo.take(),
            event: self.desk.events.borrow_mut().pop_front(),
        }
    }
}

impl Desk {
    fn tell(&self, event: Event) {
        self.events.borrow_mut().push_back(event);
    }

    async fn next_order(&self) -> Order {
        poll_fn(|_| match self.orders.borrow_mut().pop_front() {
            Some(order) => Poll::Ready(order),
            None => Poll::Pending,
        })
        .await
    }
}

async fn visit(line: Rc<Line>, desk: Rc<Desk>, inside: bool) {
    let rom = Rom { line: &line };
    let Some(details) = arrive(&rom, inside).await else {
        rom.leave().await;
        desk.tell(Event::Silent);
        return;
    };
    let chip = details.chip.filter(|_| details.is_open());
    let end = details.memory.unwrap_or(0);
    desk.tell(Event::Arrived(details));
    loop {
        let event = match (desk.next_order().await, chip) {
            (Order::Leave, _) => break,
            (Order::Read(start), Some(_)) if is_inside(start, end) => {
                read(&rom, start).await.map(Event::Read)
            }
            (Order::Write(start, mut data), Some(chip))
                if is_inside(start, end) && data.len() <= PIECE =>
            {
                data.resize(PIECE, 0xFF);
                let is_done = write(&rom, start, &data, chip).await;
                is_done.map(|()| Event::Written)
            }
            _ => None,
        };
        desk.tell(event.unwrap_or(Event::Failed));
    }
    rom.leave().await;
    line.speed(SPEED);
    desk.tell(Event::Left);
}

fn is_inside(start: u32, end: u32) -> bool {
    start.is_multiple_of(PIECE as u32) && start < end && end - start >= PIECE as u32
}

/// Makes the chip ready for orders. `None` if it does not answer.
async fn arrive(rom: &Rom<'_>, inside: bool) -> Option<Details> {
    let mut is_fast = !inside;
    for _ in 0..TRIES {
        if !rom.arrive(inside).await {
            return None;
        }
        let details = details(rom).await;
        let (Some(chip), Some(memory)) = (details.chip, details.memory) else {
            return Some(details);
        };
        if !details.is_open() {
            return Some(details);
        }
        if inside {
            stop_watchdogs(rom, chip).await;
        }
        let is_ready = rom.describe_memory(memory).await.is_some();
        if is_ready && (!is_fast || hurry(rom, chip).await) {
            return Some(details);
        }
        // Not every cable is good enough for the higher speed.
        rom.line.speed(SPEED);
        is_fast = false;
    }
    None
}

/// After a start over the USB inside the chip, two of them go on running and
/// would start it again in the middle of the work.
async fn stop_watchdogs(rom: &Rom<'_>, chip: &Chip) {
    const ESP32_C3: u32 = 5;
    const CONTROL: u32 = 0x6000_8090;
    const CONTROL_LOCK: u32 = 0x6000_80A8;
    const CONTROL_KEY: u32 = 0x50D8_3AA1;
    const SUPER: u32 = 0x6000_80AC;
    const SUPER_LOCK: u32 = 0x6000_80B0;
    const SUPER_KEY: u32 = 0x8F1D_312A;
    const FEEDS_ITSELF: u32 = 1 << 31;
    if chip.number != ESP32_C3 {
        return;
    }
    let before = rom.register(SUPER).await.unwrap_or(0);
    for (register, value) in [
        (CONTROL_LOCK, CONTROL_KEY),
        (CONTROL, 0),
        (CONTROL_LOCK, 0),
        (SUPER_LOCK, SUPER_KEY),
        (SUPER, before | FEEDS_ITSELF),
        (SUPER_LOCK, 0),
    ] {
        rom.set_register(register, value).await;
    }
}

async fn hurry(rom: &Rom<'_>, chip: &Chip) -> bool {
    let wish = match chip.number {
        0 => wish_of_esp32(rom).await,
        _ => Some(FAST),
    };
    match wish {
        Some(wish) => rom.change_speed(wish, FAST).await,
        None => false,
    }
}

/// The first ESP32 measures its own clock, and not well. It counts with the
/// wrong result, so it has to be told a speed that is wrong in the same way.
async fn wish_of_esp32(rom: &Rom<'_>) -> Option<u32> {
    const MEASURED: u32 = 0x3FF5_F06C;
    const INNER_CLOCK: u32 = 0x3FF5_A010;
    let measured = u64::from(rom.register(MEASURED).await? >> 7 & 0x01FF_FFFF);
    let inner = u64::from(rom.register(INNER_CLOCK).await? & 0xFF);
    let clock = measured * 15_625 * inner / 40;
    let right = if clock > 33_000_000 {
        40_000_000
    } else {
        26_000_000
    };
    let wish = u64::from(FAST) * clock / right;
    // Anything else is no measurement.
    let sensible = u64::from(FAST / 2)..u64::from(FAST * 2);
    sensible.contains(&wish).then_some(wish as u32)
}

async fn read(rom: &Rom<'_>, start: u32) -> Option<Vec<u8>> {
    for _ in 0..TRIES {
        let Some(sum) = rom.sum(start, PIECE as u32).await else {
            pause(rom).await;
            continue;
        };
        // Most of a memory is empty.
        let empty = vec![0xFF; PIECE];
        if is_sum_of(&sum, &empty) {
            return Some(empty);
        }
        let mut data = Vec::with_capacity(PIECE);
        while data.len() < PIECE {
            match block(rom, start + data.len() as u32).await {
                Some(block) => data.extend(block),
                None => break,
            }
        }
        if data.len() == PIECE && is_sum_of(&sum, &data) {
            return Some(data);
        }
    }
    None
}

async fn block(rom: &Rom<'_>, start: u32) -> Option<[u8; BLOCK]> {
    for _ in 0..TRIES {
        if let Some(block) = rom.memory(start).await {
            return Some(block);
        }
        pause(rom).await;
    }
    None
}

async fn write(rom: &Rom<'_>, start: u32, data: &[u8], chip: &Chip) -> Option<()> {
    let is_first = chip.number == 0;
    for tries in 0..=TRIES {
        // What is right already is left alone, which saves time and memory.
        match rom.sum(start, PIECE as u32).await {
            Some(sum) if is_sum_of(&sum, data) => return Some(()),
            _ if tries == TRIES => break,
            Some(_) => {}
            None => pause(rom).await,
        }
        if rom.write(start, data, is_first).await.is_none() {
            pause(rom).await;
        }
    }
    None
}

/// A late answer must not be taken for the next one.
async fn pause(rom: &Rom<'_>) {
    rom.line.sleep(Duration::from_millis(100)).await;
    rom.line.forget();
}

fn is_sum_of(sum: &[u8; 16], data: &[u8]) -> bool {
    Md5::digest(data)[..] == sum[..]
}
