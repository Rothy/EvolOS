//! Driver for the network card of virtual machines.
#![no_std]
#![no_main]

extern crate alloc;

use alloc::vec::Vec;
use core::time::Duration;
use evolos_cell::{Memory, Registers, Shared, Word, wait};
use evolos_protocol::{FromManager, MAX_LINES, NetworkDriver, Started, VirtioPart};
use evolos_virtnet::{
    card::{Card, Structures},
    queue::BYTES,
};

evolos_cell::main!(main, heap: 2 << 20);

const PAGES: usize = BYTES.div_ceil(4096);

/// A structure somewhere in the registers of the device.
struct Structure {
    registers: Registers<'static>,
    start: usize,
}

impl Memory for Structure {
    fn read<T: Word>(&self, offset: usize) -> T {
        self.registers.read(self.start + offset)
    }

    fn write<T: Word>(&self, offset: usize, value: T) {
        self.registers.write(self.start + offset, value);
    }
}

/// What the manager gave of one card so far.
struct Given {
    vendor: u16,
    device: u16,
    common: Structure,
    notify: Option<(Structure, u32)>,
    about: Option<Structure>,
}

/// Starts every card the manager gives.
fn start(driver: &mut NetworkDriver) -> Vec<Started<Card<Structure, Shared>>> {
    let mut cards: Vec<Given> = Vec::new();
    let dma = loop {
        match driver.next_grant() {
            Some((
                FromManager::Virtio {
                    vendor,
                    device,
                    part,
                    offset,
                },
                Some(memory),
            )) => {
                let structure = Structure {
                    registers: Registers::map(&memory).expect("registers"),
                    start: offset as usize,
                };
                match (part, cards.last_mut()) {
                    (VirtioPart::Common, _) => cards.push(Given {
                        vendor,
                        device,
                        common: structure,
                        notify: None,
                        about: None,
                    }),
                    (VirtioPart::Notify { multiplier }, Some(card)) => {
                        card.notify = Some((structure, multiplier));
                    }
                    (VirtioPart::Device, Some(card)) => card.about = Some(structure),
                    (_, None) => {}
                }
            }
            Some((FromManager::Dma, Some(dma))) => break dma,
            Some(_) => {}
            None => {
                let _ = wait(&[driver.handle()], None);
            }
        }
    };
    let start = |card: Given| {
        let (notify, multiplier) = card.notify?;
        let structures = Structures {
            common: card.common,
            notify,
            multiplier,
            device: card.about?,
        };
        let memory = [(); 2].map(|()| Shared::new(&dma, PAGES).expect("memory for frames"));
        let pause = || evolos_cell::sleep(Duration::from_millis(1));
        Some(Started {
            vendor: card.vendor,
            device: card.device,
            card: Card::start(structures, memory, pause).map_err(Into::into),
        })
    };
    cards
        .into_iter()
        .take(MAX_LINES)
        .filter_map(start)
        .collect()
}

fn main() {
    let mut driver = NetworkDriver::default();
    let cards = start(&mut driver);
    driver.run(cards);
}
