//! Driver for the network card of virtual machines.
#![no_std]
#![no_main]

use core::time::Duration;
use evolos_cell::{Memory, Registers, Shared, Word, wait};
use evolos_protocol::{FromManager, NetworkDriver, VirtioPart};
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

/// Collects what the manager gives. Without a device the result is `None`.
fn start(driver: &mut NetworkDriver) -> Option<Result<Card<Structure, Shared>, &'static str>> {
    let (mut common, mut notify, mut device) = (None, None, None);
    let dma = loop {
        match driver.next_grant() {
            Some((FromManager::Virtio { part, offset }, Some(memory))) => {
                let structure = Some(Structure {
                    registers: Registers::map(&memory).expect("registers"),
                    start: offset as usize,
                });
                // Of several cards, the first one is used.
                match part {
                    VirtioPart::Common => common = common.or(structure),
                    VirtioPart::Notify { multiplier } => {
                        notify = notify.or(structure.map(|structure| (structure, multiplier)));
                    }
                    VirtioPart::Device => device = device.or(structure),
                }
            }
            Some((FromManager::Dma, Some(dma))) => break dma,
            Some(_) => {}
            None => {
                let _ = wait(&[driver.handle()], None);
            }
        }
    };
    let (notify, multiplier) = notify?;
    let structures = Structures {
        common: common?,
        notify,
        multiplier,
        device: device?,
    };
    let memory = [(); 2].map(|()| Shared::new(&dma, PAGES).expect("memory for frames"));
    let pause = || evolos_cell::sleep(Duration::from_millis(1));
    Some(Card::start(structures, memory, pause))
}

fn main() {
    let mut driver = NetworkDriver::default();
    match start(&mut driver) {
        Some(Ok(card)) => driver.run(card),
        Some(Err(reason)) => driver.fail(reason),
        None => {}
    }
}
