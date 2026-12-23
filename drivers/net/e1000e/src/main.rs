//! Driver for the network cards of Intel.
#![no_std]
#![no_main]

extern crate alloc;

use alloc::string::String;
use core::time::Duration;
use evolos_cell::{Registers, Shared, wait};
use evolos_e1000e::{Family, card::Card, ring::BYTES};
use evolos_protocol::{Ethernet, FromManager, NetworkDriver};

evolos_cell::main!(main, heap: 2 << 20);

const PAGES: usize = BYTES.div_ceil(4096);

/// Collects what the manager gives. Without a card the result is `None`.
fn start(driver: &mut NetworkDriver) -> Option<Result<impl Ethernet + use<>, String>> {
    let mut card = None;
    let dma = loop {
        match driver.next_grant() {
            Some((FromManager::PciDevice { device, .. }, Some(memory))) => {
                // Of several cards, the first one is used.
                card = card.or(Family::of(device).map(|family| (family, memory)));
            }
            Some((FromManager::Dma, Some(dma))) => break dma,
            Some(_) => {}
            None => {
                let _ = wait(&[driver.handle()], None);
            }
        }
    };
    let (family, memory) = card?;
    let registers: Registers<'static> = Registers::map(&memory).expect("registers");
    let memory = [(); 2].map(|()| Shared::new(&dma, PAGES).expect("memory for frames"));
    let pause = |time: Duration| evolos_cell::sleep(time);
    Some(Card::start(registers, family, memory, pause))
}

fn main() {
    let mut driver = NetworkDriver::default();
    match start(&mut driver) {
        Some(Ok(card)) => driver.run(card),
        Some(Err(reason)) => driver.fail(&reason),
        None => {}
    }
}
