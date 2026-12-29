//! Listens to the serial port of another device. It never sends.
//!
//! This goes before the rest like the cable, because the chip keeps only 128
//! characters by itself.

use core::cell::RefCell;

use embassy_executor::SendSpawner;
use embassy_futures::select::select;
use embassy_sync::{
    blocking_mutex::{Mutex, raw::CriticalSectionRawMutex},
    signal::Signal,
};
use embassy_time::{Duration, Timer};
use esp_hal::{
    gpio::{AnyPin, Input, InputConfig, Pull},
    peripherals::{RMT, UART1},
    rmt::{PulseCode, Rmt, RmtConfig, RxConfig, RxProgress},
    time::Rate,
    uart::{Config, UartRx},
};
use evolos_device::{Ear, Heard};
use evolos_embedded::{FEWEST_PULSES, Log, TICK_NANOSECONDS, find_speed};

/// What a device says while it starts often fits, until somebody reads it.
const ROOM: usize = 8 << 10;
/// Longer than any character at the lowest speed. Then the line rests.
const REST_NANOSECONDS: u32 = 3_000_000;
/// Shorter pulses are noise. A bit at the highest speed takes 667.
const NOISE_NANOSECONDS: u32 = 200;
const LOOK: Duration = Duration::from_millis(1);
const PULSES: usize = 4 * FEWEST_PULSES;

static WISH: Signal<CriticalSectionRawMutex, Option<Ear>> = Signal::new();
static LOG: Mutex<CriticalSectionRawMutex, RefCell<Log<ROOM>>> =
    Mutex::new(RefCell::new(Log::new()));

/// Everything that was heard before is forgotten.
pub fn listen(ear: Option<Ear>) {
    // Both at once, or the task could write into the log before it is cleared.
    LOG.lock(|log| {
        log.borrow_mut().clear();
        WISH.signal(ear);
    });
}

pub fn heard(from: u32) -> Heard {
    LOG.lock(|log| log.borrow().heard(from))
}

/// # Safety
/// Nothing else may use the receiver for pulses or the second serial port, nor
/// a pin while it is wished for.
pub unsafe fn start(spawner: SendSpawner) {
    spawner.spawn(run().expect("this task is started once"));
}

#[embassy_executor::task]
async fn run() {
    let mut wish = None;
    loop {
        let Some(ear) = wish else {
            wish = WISH.wait().await;
            continue;
        };
        let listening = async {
            let speed = match ear.speed {
                Some(speed) => speed,
                None => speed(ear.pin).await,
            };
            LOG.lock(|log| log.borrow_mut().speed = Some(speed));
            write_down(ear.pin, speed).await;
        };
        // The next wish ends this one, and its drivers let go of the pin.
        let next = async { wish = WISH.wait().await };
        select(next, listening).await;
    }
}

/// The weak resistor in the chip keeps a wire that touches nothing at rest.
fn wire(pin: u8) -> Input<'static> {
    // SAFETY: `start` rules out other drivers.
    let pin = unsafe { AnyPin::steal(pin) };
    Input::new(pin, InputConfig::default().with_pull(Pull::Up))
}

/// Waits until somebody says something, and measures how fast.
async fn speed(pin: u8) -> u32 {
    let ticks = Rate::from_hz(1_000_000_000 / TICK_NANOSECONDS);
    let config = RxConfig::default()
        .with_tick_rate(ticks)
        .with_min_pulse_ns(NOISE_NANOSECONDS)
        .with_idle_ns(REST_NANOSECONDS);
    // SAFETY: `start` rules out other drivers.
    let peripheral = unsafe { RMT::steal() };
    let pulses = Rmt::new(peripheral, RmtConfig::default()).expect("the usual clock is possible");
    let mut channel = pulses
        // SAFETY: as above.
        .rx_channel(unsafe { crate::chip::pulse_channel() }, config)
        .expect("this chip can measure such pulses")
        .with_pin(wire(pin));
    loop {
        let mut all = heapless::Vec::<u16, PULSES>::new();
        let mut reception = channel.start_receive();
        loop {
            Timer::after(LOOK).await;
            let mut codes = [PulseCode::default(); PULSES / 2];
            let (count, is_over) = match reception.poll(&mut codes) {
                Ok(RxProgress::Receiving(count)) => (count, false),
                Ok(RxProgress::Done(count)) => (count, true),
                Err(_) => (0, true),
            };
            let lengths = codes[..count]
                .iter()
                .flat_map(|code| [code.length1(), code.length2()]);
            // A length of 0 marks the end.
            for length in lengths.filter(|&length| length > 0) {
                let _ = all.push(length);
            }
            if is_over || all.is_full() {
                break;
            }
        }
        drop(reception);
        if let Some(speed) = find_speed(&all) {
            return speed;
        }
    }
}

async fn write_down(pin: u8, speed: u32) {
    // SAFETY: `start` rules out other drivers.
    let port = unsafe { UART1::steal() };
    let port = UartRx::new(port, Config::default().with_baudrate(speed));
    let mut port = port
        .expect("every known speed is possible")
        .with_rx(wire(pin))
        .into_async();
    let mut data = [0; 64];
    loop {
        match port.read_async(&mut data).await {
            Ok(count) => LOG.lock(|log| log.borrow_mut().push(&data[..count])),
            Err(_) => {
                LOG.lock(|log| {
                    let faults = &mut log.borrow_mut().faults;
                    *faults = faults.saturating_add(1);
                });
                // A line that is held low is one long fault.
                Timer::after(LOOK).await;
            }
        }
    }
}
