//! Driver for the network cards of Intel with 2.5 gigabits.
#![no_std]
#![no_main]

extern crate alloc;

use alloc::vec::Vec;
use core::time::Duration;
use evolos_cell::{Registers, Shared, wait};
use evolos_igc::{card::Card, ring::BYTES};
use evolos_protocol::{Ethernet, FromManager, MAX_LINES, NetworkDriver, Started};

evolos_cell::main!(main, heap: 2 << 20);

const PAGES: usize = BYTES.div_ceil(4096);

/// Starts every card the manager gives.
fn start(driver: &mut NetworkDriver) -> Vec<Started<impl Ethernet + use<>>> {
    let mut cards = Vec::new();
    let dma = loop {
        match driver.next_grant() {
            Some((FromManager::PciDevice { vendor, device }, Some(memory))) => {
                if cards.len() < MAX_LINES {
                    cards.push((vendor, device, memory));
                }
            }
            Some((FromManager::Dma, Some(dma))) => break dma,
            Some(_) => {}
            None => {
                let _ = wait(&[driver.handle()], None);
            }
        }
    };
    let start = |(vendor, device, memory)| {
        let registers: Registers<'static> = Registers::map(&memory).expect("registers");
        let memory = [(); 2].map(|()| Shared::new(&dma, PAGES).expect("memory for frames"));
        let pause = |time: Duration| evolos_cell::sleep(time);
        Started {
            vendor,
            device,
            card: Card::start(registers, memory, pause),
        }
    };
    cards.into_iter().map(start).collect()
}

fn main() {
    let mut driver = NetworkDriver::default();
    let cards = start(&mut driver);
    driver.run(cards);
}
