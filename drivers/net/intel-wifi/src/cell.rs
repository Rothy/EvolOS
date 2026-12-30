//! The cell of a driver. The cell `wifi` tells it which network to join, and
//! the network sees one more network card.

use crate::hardware::Host;
use crate::packed::unpack;
use crate::radio::{self, Radio};
use crate::wake::is_switched_off;
use alloc::{collections::BTreeMap, string::String, vec::Vec};
use core::time::Duration;
use evolos_cell::{Handle, Registers, Shared, log, now, wait};
use evolos_protocol::{
    Broken, Ethernet, FromManager, Link, NetworkDriver, ROUND, RadioEvent, RadioRequest, Service,
    Started, VERSION,
};

/// How long somebody may take to ask why the card does not work.
const LAST_WORDS: Duration = Duration::from_secs(5);
const SWITCH: Duration = Duration::from_millis(500);
const INTEL: u16 = 0x8086;
/// What remains of 54 megabits after the pauses and answers of Wi-Fi.
const SPEED: u32 = 25;

type Wifi = Link<RadioEvent, RadioRequest>;

/// The computer as the card sees it.
pub struct Computer {
    dma: Handle,
    files: BTreeMap<String, &'static [u8]>,
}

impl Host for Computer {
    type Memory = Shared;

    fn now(&self) -> Duration {
        now()
    }

    fn pause(&self, time: Duration) {
        evolos_cell::sleep(time);
    }

    fn memory(&self, bytes: usize) -> Option<Shared> {
        Shared::new(&self.dma, bytes.div_ceil(4096)).ok()
    }

    fn file(&self, name: &str) -> Option<Vec<u8>> {
        unpack(self.files.get(name)?)
    }
}

struct Card<C> {
    radio: Radio<C>,
    wifi: Option<Wifi>,
}

/// The connection to the cell `wifi`, if this message is one.
fn wifi(message: FromManager, handle: Option<Handle>) -> Option<Wifi> {
    match (message, handle) {
        (
            FromManager::Connect {
                service: Service::Radio,
                version: VERSION,
            },
            Some(channel),
        ) => Some(Link::new(channel)),
        _ => None,
    }
}

impl<C: radio::Card> Card<C> {
    fn work(&mut self) -> Result<(), String> {
        for _ in 0..ROUND {
            match self.wifi.as_mut().map(Link::receive) {
                Some(Ok(Some((request, _)))) => self.radio.request(request)?,
                Some(Err(_)) => {
                    // Nobody is left who can keep the connection.
                    self.wifi = None;
                    self.radio.request(RadioRequest::Leave)?;
                }
                _ => break,
            }
        }
        self.radio.work()
    }

    fn tell(&mut self) {
        while let Some(wifi) = self.wifi.as_mut().filter(|wifi| !wifi.is_behind())
            && let Some(event) = self.radio.next_event()
        {
            let _ = wifi.send(&event);
        }
        if let Some(wifi) = &mut self.wifi {
            let _ = wifi.flush();
        }
    }
}

impl<C: radio::Card> Ethernet for Card<C> {
    fn address(&self) -> [u8; 6] {
        self.radio.card.address()
    }

    fn granted(&mut self, message: FromManager, handle: Option<Handle>) {
        if let Some(mut wifi) = wifi(message, handle) {
            // What the one before asked for means nothing to this one. It asks
            // to leave before it joins.
            while self.radio.next_event().is_some() {}
            let address = self.radio.card.address();
            let _ = wifi.send(&RadioEvent::Card { address });
            self.wifi = Some(wifi);
        }
    }

    fn has_cable(&mut self) -> bool {
        self.radio.is_open()
    }

    fn speed(&mut self) -> Option<u32> {
        self.radio.is_open().then_some(SPEED)
    }

    fn has_stopped(&mut self, _: Duration) -> bool {
        let result = self.work();
        self.tell();
        let Err(reason) = result else {
            return false;
        };
        log!("the card {reason}");
        self.radio.card.stop();
        if let Some(wifi) = &mut self.wifi {
            let _ = wifi.send(&RadioEvent::Fault(reason));
            let _ = wifi.flush();
        }
        true
    }

    fn receive(&mut self) -> Result<Option<Vec<u8>>, Broken> {
        Ok(self.radio.receive())
    }

    fn send(&mut self, frame: &[u8]) -> Result<bool, Broken> {
        Ok(self.radio.send(frame))
    }
}

/// Collects what the manager gives. Without a card the result is `None`.
fn collect(
    driver: &mut NetworkDriver,
    is_known: fn(u16) -> bool,
) -> Option<(u16, Registers<'static>, Computer)> {
    let mut card = None;
    let mut files = BTreeMap::new();
    let dma = loop {
        match driver.next_grant() {
            Some((FromManager::PciDevice { device, .. }, Some(memory))) => {
                // Of several cards, the first one is used.
                card = card.or(is_known(device).then_some((device, memory)));
            }
            Some((FromManager::DeviceFile { name }, Some(memory))) => {
                // SAFETY: The manager gives no right to write to it, and has none.
                if let Ok(file) = unsafe { memory.map_constant() } {
                    files.insert(name, file);
                }
            }
            Some((FromManager::Dma, Some(dma))) => break dma,
            Some(_) => {}
            None => {
                let _ = wait(&[driver.handle()], None);
            }
        }
    };
    let (device, memory) = card?;
    let registers = Registers::map(&memory).expect("registers");
    Some((device, registers, Computer { dma, files }))
}

/// Tells why the card does not work. Behind a switch that is off, it waits
/// until somebody turns it on.
fn give_up<C: radio::Card>(
    mut driver: NetworkDriver,
    registers: Registers,
    device: u16,
    reason: String,
) {
    log!("the card {reason}");
    let mut end = now() + LAST_WORDS;
    let mut connection: Option<Wifi> = None;
    while now() < end || is_switched_off(&registers) {
        while let Some((message, handle)) = driver.next_grant() {
            if let Some(mut wifi) = wifi(message, handle) {
                let _ = wifi.send(&RadioEvent::Fault(reason.clone()));
                connection = Some(wifi);
                end = now() + SWITCH;
            }
        }
        if let Some(wifi) = &mut connection {
            let _ = wifi.flush();
        }
        let _ = wait(&[driver.handle()], Some(SWITCH));
    }
    driver.run(started::<C>(device, Err(reason)));
}

fn started<C>(device: u16, card: Result<Card<C>, String>) -> Vec<Started<Card<C>>> {
    Vec::from([Started {
        vendor: INTEL,
        device,
        card,
    }])
}

/// Runs a driver until its card fails. `start` starts a card with this id.
pub fn run<C: radio::Card>(
    is_known: fn(u16) -> bool,
    start: fn(Registers<'static>, Computer, u16) -> Result<C, String>,
) {
    let mut driver = NetworkDriver::default();
    let Some((device, registers, computer)) = collect(&mut driver, is_known) else {
        return;
    };
    match start(registers, computer, device) {
        Ok(card) => {
            let radio = Radio::new(card);
            driver.run(started(device, Ok(Card { radio, wifi: None })));
        }
        Err(reason) => give_up::<C>(driver, registers, device, reason),
    }
}
