//! One look at a port, from the first question to the result.

use alloc::{boxed::Box, rc::Rc, vec::Vec};
use core::{
    pin::Pin,
    task::{Context, Poll, Waker},
    time::Duration,
};

use evolos_device::{
    About, Reply, Request,
    frame::{self, MAX_FRAME, Receiver},
};

use crate::{
    Adapter,
    chip::{CHIPS, Chip, MAGIC},
    firmware::Firmware,
    line::{Line, Todo},
    rom::{Rom, Security},
};

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Answer {
    /// EvolOS Embedded runs there already. `None` if it speaks another version.
    Evolos(Option<About>),
    Chip(Details),
    /// Nothing answered. Some boards need a finger on the button BOOT.
    Silent,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Details {
    /// `None` if it is one of Espressif that we do not know.
    pub chip: Option<&'static Chip>,
    /// From the factory. It tells devices apart, but proves nothing.
    pub id: Option<[u8; 6]>,
    /// In bytes.
    pub memory: Option<u32>,
    /// Takes only firmware with the right signature.
    pub is_locked: bool,
    /// Nobody can read or save the firmware.
    pub is_encrypted: bool,
    pub firmware: Firmware,
}

impl Details {
    /// Whether the firmware can be saved and replaced.
    pub fn is_open(&self) -> bool {
        let is_supported = self.chip.is_some_and(|chip| chip.is_supported);
        is_supported && self.memory.is_some() && !self.is_locked && !self.is_encrypted
    }
}

#[derive(Debug, PartialEq, Eq)]
pub struct Progress {
    /// Do this now, in this order.
    pub todo: Vec<Todo>,
    /// Set once, at the end.
    pub answer: Option<Answer>,
}

pub struct Look {
    line: Rc<Line>,
    work: Pin<Box<dyn Future<Output = Answer>>>,
}

/// The speed of the port, in bits a second.
pub const SPEED: u32 = 115_200;

impl Look {
    /// The look starts the device again, except if EvolOS Embedded runs on it.
    /// Ask a person first if the adapter does not say what is behind it.
    pub fn new(adapter: Option<Adapter>) -> Self {
        Self::start(adapter, true)
    }

    /// Looks at the chip itself, also if EvolOS Embedded runs on it.
    pub fn at_chip(adapter: Option<Adapter>) -> Self {
        Self::start(adapter, false)
    }

    fn start(adapter: Option<Adapter>, asks_first: bool) -> Self {
        let line = Rc::new(Line::default());
        let inside = adapter == Some(Adapter::Espressif);
        let work = Box::pin(look(line.clone(), inside, asks_first));
        Self { line, work }
    }

    /// Call it when something arrived, and at least every few milliseconds.
    /// The time may start anywhere, but never goes back.
    pub fn next(&mut self, now: Duration, arrived: &[u8]) -> Progress {
        self.line.now.set(now);
        self.line.arrived(arrived);
        let mut context = Context::from_waker(Waker::noop());
        let answer = match self.work.as_mut().poll(&mut context) {
            Poll::Ready(answer) => {
                self.work = Box::pin(core::future::pending());
                Some(answer)
            }
            Poll::Pending => None,
        };
        Progress {
            todo: self.line.todo.take(),
            answer,
        }
    }
}

async fn look(line: Rc<Line>, inside: bool, asks_first: bool) -> Answer {
    // Some adapters start the device when somebody opens the port.
    for _ in 0..if asks_first { 3 } else { 0 } {
        if let Some(about) = evolos(&line).await {
            return Answer::Evolos(about);
        }
    }
    let rom = Rom { line: &line };
    let answer = match rom.arrive(inside).await {
        true => Answer::Chip(details(&rom).await),
        false => Answer::Silent,
    };
    rom.leave().await;
    answer
}

/// Asks in the language of EvolOS Embedded. Other firmware ignores it.
async fn evolos(line: &Line) -> Option<Option<About>> {
    const PATIENCE: Duration = Duration::from_millis(400);
    const NUMBER: u16 = 1;
    let mut buffer = [0; MAX_FRAME];
    line.send(frame::write(NUMBER, &Request::About, &mut buffer)?.to_vec());
    let end = line.now.get() + PATIENCE;
    let mut receiver = Receiver::new();
    loop {
        let byte = line.byte(end).await?;
        if let Some(reply) = receiver.push::<Reply>(byte)
            && reply.number == NUMBER
        {
            return Some(match reply.content {
                Some(Reply::About(about)) => Some(about),
                _ => None,
            });
        }
    }
}

pub(crate) async fn details(rom: &Rom<'_>) -> Details {
    let security = rom.security().await;
    let number = security.as_ref().and_then(|it| it.chip);
    let refuses = security
        .as_ref()
        .is_some_and(|it| it.flags & Security::LOCKED != 0);
    let chip = match number {
        Some(number) => CHIPS.iter().find(|chip| chip.number == number),
        None => {
            let magic = rom.register(MAGIC).await;
            let same = |chip: &&Chip| chip.magic.is_some() && chip.magic == magic;
            CHIPS.iter().find(same)
        }
    };
    let mut details = Details {
        chip,
        id: None,
        memory: None,
        is_locked: refuses,
        is_encrypted: false,
        firmware: Firmware::Unreadable,
    };
    if let Some(security) = &security {
        details.is_locked |= security.flags & Security::ONLY_SIGNED != 0;
        details.is_encrypted = security.encryption.count_ones() % 2 == 1;
    }
    let Some(chip) = chip.filter(|_| !refuses) else {
        return details;
    };
    if chip.number == 0 {
        // The first ESP32 does not tell it by itself.
        const ENCRYPTION: u32 = 0x3FF5_A000;
        const SIGNED: u32 = 0x3FF5_A018;
        let encryption = rom.register(ENCRYPTION).await.unwrap_or(0) >> 20 & 0x7F;
        details.is_encrypted = encryption.count_ones() % 2 == 1;
        details.is_locked = rom.register(SIGNED).await.unwrap_or(0) >> 4 & 0b11 != 0;
    }
    if let Some(address) = chip.address {
        details.id = id(rom, address).await;
    }
    if let Some(spi) = &chip.spi
        && rom.attach_memory().await.is_some()
    {
        details.memory = rom.memory_size(spi).await;
        if !details.is_encrypted {
            details.firmware = rom.firmware().await;
        }
    }
    details
}

async fn id(rom: &Rom<'_>, address: u32) -> Option<[u8; 6]> {
    let low = rom.register(address).await?.to_be_bytes();
    let [_, _, high @ ..] = rom.register(address + 4).await?.to_be_bytes();
    let mut id = [0; 6];
    id[..2].copy_from_slice(&high);
    id[2..].copy_from_slice(&low);
    Some(id)
}
