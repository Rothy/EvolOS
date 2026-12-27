//! Carries the characters between the cable and the rest of the firmware.
//!
//! This goes before everything else, because an ESP32 keeps only 128
//! characters by itself. They arrive in 11 ms, and drawing on a screen takes
//! longer.

use embassy_executor::SendSpawner;
use embassy_futures::join::join;
use embassy_sync::{blocking_mutex::raw::CriticalSectionRawMutex, pipe::Pipe};
use embassy_time::{Duration, with_timeout};
use evolos_device::frame::MAX_FRAME;

use crate::chip::Cable;

/// A PC that does not listen must not stop the device.
const SEND: Duration = Duration::from_millis(200);
/// Room for a request that comes again while the first one is still waiting.
const ROOM: usize = 2 * MAX_FRAME;

static ARRIVED: Pipe<CriticalSectionRawMutex, ROOM> = Pipe::new();
static LEAVING: Pipe<CriticalSectionRawMutex, MAX_FRAME> = Pipe::new();

pub fn start(spawner: SendSpawner, cable: Cable) {
    spawner.spawn(carry(cable).expect("this task is started once"));
}

pub async fn read(data: &mut [u8]) -> usize {
    ARRIVED.read(data).await
}

pub async fn write(data: &[u8]) {
    LEAVING.write_all(data).await;
}

/// Both directions are one task, because they share the switches for their
/// interrupts.
#[embassy_executor::task]
async fn carry(cable: Cable) {
    let (mut from, mut to) = cable.into_async().split();
    let arriving = async {
        let mut data = [0; 64];
        loop {
            let count = from.read_async(&mut data).await.unwrap_or(0);
            ARRIVED.write_all(&data[..count]).await;
        }
    };
    let leaving = async {
        let mut data = [0; 64];
        loop {
            let count = LEAVING.read(&mut data).await;
            let sending = async {
                let mut rest = &data[..count];
                while let Ok(sent @ 1..) = to.write_async(rest).await {
                    rest = &rest[sent..];
                }
                let _ = to.flush_async().await;
            };
            if with_timeout(SEND, sending).await.is_err() {
                LEAVING.clear();
            }
        }
    };
    join(arriving, leaving).await;
}
