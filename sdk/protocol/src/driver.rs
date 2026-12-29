use alloc::vec::Vec;
use core::time::Duration;
use evolos_cell::{Handle, api::Error, log, now, wait};

use crate::{
    FrameEvent, FrameJoin, FrameRequest, FromManager, InputEvent, Link, MANAGER, ROUND, Service,
    ToManager, VERSION, WindowEvent, split_frame,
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
    /// The card met an error it cannot leave without a reset. Asked in every
    /// round.
    fn has_stopped(&mut self, time: Duration) -> bool;
    fn receive(&mut self) -> Result<Option<Vec<u8>>, Broken>;
    /// Returns false if the frame is lost because the card is too slow.
    fn send(&mut self, frame: &[u8]) -> Result<bool, Broken>;
}

const POLL: Duration = Duration::from_millis(4);
/// How long a driver that gives up waits for somebody to tell.
const LAST_WORDS: Duration = Duration::from_secs(5);
/// Frames to pass on before looking at requests again.
const FRAMES_PER_ROUND: usize = 64;

/// The part every driver of a network card has in common.
pub struct NetworkDriver {
    manager: Link<ToManager, FromManager>,
    network: Option<Network>,
}

/// The connection to the network.
struct Network {
    link: Link<FrameEvent, FrameRequest>,
    join: FrameJoin,
    /// The last state of the cable it knows.
    cable: Option<bool>,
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
                    self.network = Some(Network {
                        link: Link::new(channel),
                        join: FrameJoin::default(),
                        cable: None,
                    });
                }
                other => return Some(other),
            }
        }
    }

    /// Tells the network why the card does not work, and ends the cell. The
    /// reason continues the sentence "the card ...".
    pub fn fail(mut self, reason: &str) -> ! {
        let end = now() + LAST_WORDS;
        while now() < end {
            while self.next_grant().is_some() {}
            if let Some(Network { link, .. }) = &mut self.network
                && link.send(&FrameEvent::Fault(reason.into())) != Err(Error::Full)
            {
                while link.flush().is_ok() && link.is_behind() && now() < end {
                    evolos_cell::sleep(POLL);
                }
                break;
            }
            let _ = wait(&[self.manager.handle()], Some(POLL));
        }
        panic!("the card {reason}");
    }

    /// Passes frames on in both directions. A card that stops ends the cell,
    /// and the manager starts it again.
    pub fn run(mut self, mut card: impl Ethernet) -> ! {
        let [a, b, c, d, e, f] = card.address();
        log!("network card {a:02x}:{b:02x}:{c:02x}:{d:02x}:{e:02x}:{f:02x}");
        loop {
            while let Some((message, handle)) = self.next_grant() {
                card.granted(message, handle);
            }
            if card.has_stopped(now()) {
                self.fail("has stopped");
            }
            match self
                .network
                .as_mut()
                .map(|network| network.serve(&mut card))
            {
                None | Some(Ok(())) => {}
                Some(Err(Problem::Card)) => self.fail("breaks the rules"),
                Some(Err(Problem::Network)) => self.network = None,
            }
            let manager = self.manager.handle();
            let _ = match &self.network {
                Some(network) => wait(&[manager, network.link.handle()], Some(POLL)),
                None => wait(&[manager], Some(POLL)),
            };
        }
    }
}

enum Problem {
    Card,
    Network,
}

impl From<Broken> for Problem {
    fn from(_: Broken) -> Self {
        Problem::Card
    }
}

impl From<Error> for Problem {
    fn from(_: Error) -> Self {
        Problem::Network
    }
}

impl Network {
    fn serve(&mut self, card: &mut impl Ethernet) -> Result<(), Problem> {
        let link = &mut self.link;
        let (address, cable) = (card.address(), card.has_cable());
        if self.cable != Some(cable) {
            match link.send(&FrameEvent::State { address, cable }) {
                Ok(()) => self.cable = Some(cable),
                Err(Error::Full) => {}
                Err(error) => return Err(error.into()),
            }
        }
        link.flush()?;
        for _ in 0..ROUND {
            let Some((FrameRequest::Frame(part), _)) = link.receive()? else {
                break;
            };
            if let Some(frame) = self.join.add(part) {
                card.send(&frame)?;
            }
        }
        for _ in 0..FRAMES_PER_ROUND {
            let Some(frame) = card.receive()? else {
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
