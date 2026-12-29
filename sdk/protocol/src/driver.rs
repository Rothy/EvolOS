use alloc::{string::String, vec::Vec};
use core::time::Duration;
use evolos_cell::{Handle, api::Error, log, now, wait};

use crate::{
    CardState, DeviceIds, FrameEvent, FrameJoin, FrameRequest, FromManager, InputEvent, Link,
    MANAGER, MAX_LINES, ROUND, Service, ToManager, VERSION, WindowEvent, split_frame,
};

/// The part every driver of an input device has in common: its connections to
/// the manager and to the display.
pub struct InputDriver {
    manager: Link<ToManager, FromManager>,
    display: Option<Link<InputEvent, WindowEvent>>,
    devices: InputEvent,
    /// The display was too slow and missed events.
    lost: bool,
}

const NOTHING: InputEvent = InputEvent::Devices {
    keyboard: false,
    mouse: false,
};

impl Default for InputDriver {
    fn default() -> Self {
        InputDriver {
            manager: Link::new(Handle::given(MANAGER)),
            display: None,
            devices: NOTHING,
            lost: false,
        }
    }
}

impl InputDriver {
    /// To wait for the next message of the manager.
    pub fn handle(&self) -> &Handle {
        self.manager.handle()
    }

    /// Connects to the display when the manager says so, and returns every
    /// other message.
    pub fn next_grant(&mut self) -> Option<(FromManager, Option<Handle>)> {
        loop {
            match self.manager.receive().expect("the manager is gone")? {
                (
                    FromManager::Connect {
                        service: Service::Input,
                        version: VERSION,
                    },
                    Some(channel),
                ) => {
                    self.display = Some(Link::new(channel));
                    self.lost = false;
                    self.send(self.devices);
                }
                other => return Some(other),
            }
        }
    }

    /// Tells the manager what is plugged in. It lives without that.
    pub fn report(&mut self, message: &ToManager) {
        let _ = self.manager.send(message);
    }

    pub fn set_devices(&mut self, keyboard: bool, mouse: bool) {
        let devices = InputEvent::Devices { keyboard, mouse };
        if devices != self.devices {
            self.devices = devices;
            self.send(devices);
        }
    }

    /// Events are lost while there is no display or while it is far behind.
    pub fn send(&mut self, event: InputEvent) {
        let Some(display) = self.display.as_mut().filter(|_| !self.lost) else {
            return;
        };
        match display.send(&event) {
            Ok(()) => {}
            Err(Error::Full) => self.lost = true,
            Err(_) => self.display = None,
        }
    }

    pub fn flush(&mut self) {
        let _ = self.manager.flush();
        let Some(display) = &mut self.display else {
            return;
        };
        if display.flush().is_err() {
            self.display = None;
        } else if self.lost && !display.is_behind() {
            // A key may have gone up unnoticed, so all of them go up.
            self.lost = false;
            self.send(NOTHING);
            self.send(self.devices);
        }
    }
}

/// The device broke the rules, so nothing it says can be trusted.
#[derive(Debug, PartialEq, Eq)]
pub struct Broken;

/// What a driver does with its network card. The rest is the same for all.
pub trait Ethernet {
    fn address(&self) -> [u8; 6];
    /// Gets what only some drivers need, such as a connection of their own.
    fn granted(&mut self, _message: FromManager, _handle: Option<Handle>) {}
    /// Asked in every round.
    fn has_cable(&mut self) -> bool;
    /// In megabits per second. Asked in every round after
    /// [`Ethernet::has_cable`].
    fn speed(&mut self) -> Option<u32>;
    /// The card met an error it cannot leave without a reset. Asked in every
    /// round.
    fn has_stopped(&mut self, time: Duration) -> bool;
    fn receive(&mut self) -> Result<Option<Vec<u8>>, Broken>;
    /// Returns false if the frame is lost because the card is too slow.
    fn send(&mut self, frame: &[u8]) -> Result<bool, Broken>;
}

impl<C: Ethernet> Ethernet for &mut C {
    fn address(&self) -> [u8; 6] {
        (**self).address()
    }

    fn granted(&mut self, message: FromManager, handle: Option<Handle>) {
        (**self).granted(message, handle);
    }

    fn has_cable(&mut self) -> bool {
        (**self).has_cable()
    }

    fn speed(&mut self) -> Option<u32> {
        (**self).speed()
    }

    fn has_stopped(&mut self, time: Duration) -> bool {
        (**self).has_stopped(time)
    }

    fn receive(&mut self) -> Result<Option<Vec<u8>>, Broken> {
        (**self).receive()
    }

    fn send(&mut self, frame: &[u8]) -> Result<bool, Broken> {
        (**self).send(frame)
    }
}

const BREAKS: &str = "breaks the rules";
const POLL: Duration = Duration::from_millis(4);
/// How long a driver that gives up waits for somebody to tell.
const LAST_WORDS: Duration = Duration::from_secs(5);
/// Frames to pass on before looking at requests again.
const FRAMES_PER_ROUND: usize = 64;

/// What became of a card. The reason continues the sentence "The card ...".
pub struct Started<C> {
    pub vendor: u16,
    pub device: u16,
    pub card: Result<C, String>,
}

/// The part every driver of network cards has in common.
pub struct NetworkDriver {
    manager: Link<ToManager, FromManager>,
    network: Option<CardLink>,
}

/// The connection of a card to the network.
pub struct CardLink {
    link: Link<FrameEvent, FrameRequest>,
    joins: [FrameJoin; MAX_LINES],
    /// What it knows about each card.
    states: [Option<CardState>; MAX_LINES],
    /// How many faults it knows.
    faults: usize,
}

/// A card that works.
struct Working<C> {
    number: u8,
    vendor: u16,
    device: u16,
    card: C,
}

impl<C: Ethernet> Working<C> {
    fn state(&mut self) -> CardState {
        CardState {
            card: self.number,
            vendor: self.vendor,
            device: self.device,
            address: self.card.address(),
            cable: self.card.has_cable(),
            speed: self.card.speed(),
        }
    }

    fn fault(&self, reason: &str) -> FrameEvent {
        FrameEvent::Fault {
            card: self.number,
            vendor: self.vendor,
            device: self.device,
            reason: reason.into(),
        }
    }
}

impl Default for NetworkDriver {
    fn default() -> Self {
        NetworkDriver {
            manager: Link::new(Handle::given(MANAGER)),
            network: None,
        }
    }
}

impl NetworkDriver {
    /// To wait for the next message of the manager.
    pub fn handle(&self) -> &Handle {
        self.manager.handle()
    }

    /// Connects to the network when the manager says so, and returns every
    /// other message.
    pub fn next_grant(&mut self) -> Option<(FromManager, Option<Handle>)> {
        loop {
            match self.manager.receive().expect("the manager is gone")? {
                (
                    FromManager::Connect {
                        service: Service::Frames,
                        version: VERSION,
                    },
                    Some(channel),
                ) => {
                    self.network = Some(CardLink::new(channel));
                }
                other => return Some(other),
            }
        }
    }

    /// Tells the network which cards do not work, and ends the cell.
    fn fail(mut self, faults: &[FrameEvent]) -> ! {
        let end = now() + LAST_WORDS;
        while now() < end {
            while self.next_grant().is_some() {}
            if let Some(network) = &mut self.network
                && network.tell(faults) != Err(Error::Full)
            {
                let link = &mut network.link;
                while link.flush().is_ok() && link.is_behind() && now() < end {
                    evolos_cell::sleep(POLL);
                }
                break;
            }
            let _ = wait(&[self.manager.handle()], Some(POLL));
        }
        panic!("{faults:?}");
    }

    /// Passes frames on in both directions, for each card on its own. A card
    /// that stops ends the cell, and the manager starts it again. Returns only
    /// if there is no card.
    pub fn run(mut self, started: Vec<Started<impl Ethernet>>) {
        let mut cards = Vec::new();
        let mut faults = Vec::new();
        for (number, one) in (0..).zip(started.into_iter().take(MAX_LINES)) {
            let (vendor, device) = (one.vendor, one.device);
            match one.card {
                Ok(card) => {
                    let [a, b, c, d, e, f] = card.address();
                    log!("network card {a:02x}:{b:02x}:{c:02x}:{d:02x}:{e:02x}:{f:02x}");
                    cards.push(Working {
                        number,
                        vendor,
                        device,
                        card,
                    });
                }
                Err(reason) => {
                    log!("the card {vendor:04x}:{device:04x} {reason}");
                    faults.push(FrameEvent::Fault {
                        card: number,
                        vendor,
                        device,
                        reason,
                    });
                }
            }
        }
        if cards.is_empty() {
            if !faults.is_empty() {
                self.fail(&faults);
            }
            return;
        }
        loop {
            while let Some((message, handle)) = self.next_grant() {
                // Only drivers with one card get something of their own.
                if let Some(one) = cards.first_mut() {
                    one.card.granted(message, handle);
                }
            }
            let time = now();
            for one in &mut cards {
                if one.card.has_stopped(time) {
                    let fault = one.fault("has stopped");
                    self.fail(&[fault]);
                }
            }
            if let Some(network) = &mut self.network {
                match network.serve(&mut cards, &faults) {
                    Ok(()) => {}
                    Err(Problem::Card(fault)) => self.fail(&[fault]),
                    Err(Problem::Network) => self.network = None,
                }
            }
            let manager = self.manager.handle();
            let _ = match &self.network {
                Some(network) => wait(&[manager, network.link.handle()], Some(POLL)),
                None => wait(&[manager], Some(POLL)),
            };
        }
    }
}

/// Who broke the rules or is gone.
pub enum Problem {
    Card(FrameEvent),
    Network,
}

impl From<Error> for Problem {
    fn from(_: Error) -> Self {
        Problem::Network
    }
}

impl CardLink {
    pub fn new(channel: Handle) -> Self {
        CardLink {
            link: Link::new(channel),
            joins: Default::default(),
            states: Default::default(),
            faults: 0,
        }
    }

    /// Passes on what waits on both sides, for a driver with one card.
    pub fn serve_one(&mut self, ids: DeviceIds, card: &mut impl Ethernet) -> Result<(), Problem> {
        let one = Working {
            number: 0,
            vendor: ids.vendor,
            device: ids.product,
            card,
        };
        self.serve(&mut [one], &[])
    }

    fn tell(&mut self, faults: &[FrameEvent]) -> Result<(), Error> {
        while let Some(fault) = faults.get(self.faults) {
            self.link.send(fault)?;
            self.faults += 1;
        }
        Ok(())
    }

    fn serve(
        &mut self,
        cards: &mut [Working<impl Ethernet>],
        faults: &[FrameEvent],
    ) -> Result<(), Problem> {
        match self.tell(faults) {
            Ok(()) | Err(Error::Full) => {}
            Err(error) => return Err(error.into()),
        }
        for one in cards.iter_mut() {
            let state = one.state();
            let known = &mut self.states[usize::from(one.number)];
            if *known != Some(state) {
                match self.link.send(&FrameEvent::State(state)) {
                    Ok(()) => *known = Some(state),
                    Err(Error::Full) => {}
                    Err(error) => return Err(error.into()),
                }
            }
        }
        self.link.flush()?;
        for _ in 0..ROUND {
            let Some((FrameRequest::Frame { card, part }, _)) = self.link.receive()? else {
                break;
            };
            let Some(one) = cards.iter_mut().find(|one| one.number == card) else {
                continue;
            };
            if let Some(frame) = self.joins[usize::from(card)].add(part) {
                let sent = one.card.send(&frame);
                sent.map_err(|Broken| Problem::Card(one.fault(BREAKS)))?;
            }
        }
        for one in cards {
            self.pass_on(one)?;
        }
        Ok(())
    }

    /// Gives the network what this card received.
    fn pass_on(&mut self, one: &mut Working<impl Ethernet>) -> Result<(), Problem> {
        let card = one.number;
        for _ in 0..FRAMES_PER_ROUND {
            let frame = one.card.receive();
            let Some(frame) = frame.map_err(|Broken| Problem::Card(one.fault(BREAKS)))? else {
                break;
            };
            for part in split_frame(&frame) {
                match self.link.send(&FrameEvent::Frame { card, part }) {
                    // The network is too slow. It asks again for what it misses.
                    Err(Error::Full) => break,
                    result => result?,
                }
            }
        }
        Ok(())
    }
}
