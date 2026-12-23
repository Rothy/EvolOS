//! Driver for the network card of virtual machines.
#![no_std]
#![no_main]

extern crate alloc;

use core::time::Duration;
use evolos_cell::{Handle, Registers, Shared, Word, api::Error, log, wait};
use evolos_protocol::{
    FrameEvent, FrameJoin, FrameRequest, FromManager, Link, MANAGER, ROUND, Service, ToManager,
    VERSION, VirtioPart, split_frame,
};
use evolos_virtnet::{
    Memory,
    card::{Card, Structures},
    queue::BYTES,
};

evolos_cell::main!(main, heap: 2 << 20);

const POLL: Duration = Duration::from_millis(4);
const PAGES: usize = BYTES.div_ceil(4096);
/// Frames to pass on before looking at requests again.
const FRAMES_PER_ROUND: usize = 64;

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

type Manager = Link<ToManager, FromManager>;

/// The connection to the network.
struct Network {
    link: Link<FrameEvent, FrameRequest>,
    join: FrameJoin,
    /// The last state of the cable it knows.
    cable: Option<bool>,
}

/// Collects what the manager gives. Without a device the result is `None`.
fn start(manager: &mut Manager, network: &mut Option<Network>) -> Option<Card<Structure, Shared>> {
    let (mut common, mut notify, mut device) = (None, None, None);
    let dma = loop {
        match next(manager, network) {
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
                let _ = wait(&[manager.handle()], None);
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
    match Card::start(structures, memory, pause) {
        Ok(card) => Some(card),
        Err(reason) => panic!("the card {reason}"),
    }
}

/// Connects to the network when the manager says so, and returns every other
/// message.
fn next(
    manager: &mut Manager,
    network: &mut Option<Network>,
) -> Option<(FromManager, Option<Handle>)> {
    loop {
        match manager.receive().expect("the manager is gone")? {
            (
                FromManager::Connect {
                    service: Service::Frames,
                    version: VERSION,
                },
                Some(channel),
            ) => {
                *network = Some(Network {
                    link: Link::new(channel),
                    join: FrameJoin::default(),
                    cable: None,
                });
            }
            other => return Some(other),
        }
    }
}

fn main() {
    let mut manager = Link::new(Handle::given(MANAGER));
    let mut network = None;
    let Some(mut card) = start(&mut manager, &mut network) else {
        return;
    };
    let [a, b, c, d, e, f] = card.address();
    log!("network card {a:02x}:{b:02x}:{c:02x}:{d:02x}:{e:02x}:{f:02x}");
    loop {
        while next(&mut manager, &mut network).is_some() {}
        assert!(!card.has_stopped(), "the card has stopped");
        if network
            .as_mut()
            .is_some_and(|network| network.serve(&mut card).is_err())
        {
            network = None;
        }
        let _ = match &network {
            Some(network) => wait(&[manager.handle(), network.link.handle()], Some(POLL)),
            None => wait(&[manager.handle()], None),
        };
    }
}

impl Network {
    fn serve(&mut self, card: &mut Card<Structure, Shared>) -> Result<(), Error> {
        let link = &mut self.link;
        let (address, cable) = (card.address(), card.has_cable());
        if self.cable != Some(cable) {
            match link.send(&FrameEvent::State { address, cable }) {
                Ok(()) => self.cable = Some(cable),
                Err(Error::Full) => {}
                Err(error) => return Err(error),
            }
        }
        link.flush()?;
        for _ in 0..ROUND {
            let Some((FrameRequest::Frame(part), _)) = link.receive()? else {
                break;
            };
            if let Some(frame) = self.join.add(part) {
                card.send(&frame).expect("the card breaks the rules");
            }
        }
        for _ in 0..FRAMES_PER_ROUND {
            let Some(frame) = card.receive().expect("the card breaks the rules") else {
                break;
            };
            for part in split_frame(&frame) {
                match link.send(&FrameEvent::Frame(part)) {
                    // The network is too slow. It asks again for what it misses.
                    Err(Error::Full) => break,
                    result => result?,
                }
            }
        }
        Ok(())
    }
}
