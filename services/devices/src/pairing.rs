//! Pairs a device that is connected by USB: it gets its Wi-Fi, both sides
//! learn the key of the other one, and the device gets its name. After that,
//! the cable is not needed any more. See docs/adr/0030-pairing.md

use alloc::{string::String, vec::Vec};
use core::{
    net::{IpAddr, SocketAddr},
    time::Duration,
};

use crate::device::leading::{Lead, knows_managers};
use evolos_device::{
    Access, Addresses, Change, Link, Managers, NetworkStatus, Owner, PORT, PublicKey, Publisher,
    Refusal, Reply, Request, Rights,
    frame::{self, MAX_FRAME, Receiver},
};
use evolos_protocol::{
    MAX_SERIAL, PairWifi, PairingProblem, PairingStep, SerialEvent, SerialRequest,
};

/// The speed of the port, in bits a second.
const SPEED: u32 = 115_200;
/// What a device calls this EvolOS.
const OWNER: &str = "EvolOS";
/// For one answer. Saving something takes a device a moment.
const PATIENCE: Duration = Duration::from_millis(1500);
/// Some boards start again when somebody opens their port.
const TRIES: u32 = 6;
/// Until a request that got a "not yet" is sent again.
const PAUSE: Duration = Duration::from_secs(1);
/// To join a Wi-Fi and get an address, or to make a key.
const SLOW: Duration = Duration::from_secs(45);

/// What a person asked for.
pub struct Wanted {
    pub id: u32,
    pub port: u32,
    pub name: String,
    /// Without it, the device keeps the Wi-Fi that it has.
    pub access: Option<Access>,
}

impl Wanted {
    /// Refuses everything that nobody can have asked for: EvolOS has shown no card for a
    /// device yet, and asks the cell `keys` for no password.
    pub fn new(
        id: u32,
        port: u32,
        name: Option<String>,
        wifi: PairWifi,
        met: Option<u32>,
    ) -> Result<Wanted, PairingProblem> {
        if met.is_some() {
            return Err(PairingProblem::Changed);
        }
        let access = match wifi {
            PairWifi::Keep => None,
            PairWifi::Known(_) => return Err(PairingProblem::NoPassword),
            PairWifi::Typed(access) => Some(access),
        };
        Ok(Wanted {
            id,
            port,
            name: name.ok_or(PairingProblem::Name)?,
            access,
        })
    }
}

/// What the device said about itself at the end.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Paired {
    pub key: PublicKey,
    pub addresses: Vec<SocketAddr>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Stage {
    /// Until the driver has opened the port.
    Opening,
    Hello,
    Join,
    /// Until it is in the network.
    Network,
    /// Until it has a key.
    Key,
    Own,
    /// Whose firmware it takes.
    Trust,
    /// Whom it obeys.
    Managers,
    Lead,
    Name,
    Over,
}

pub struct Pairing {
    pub wanted: Wanted,
    lead: Lead,
    /// With this key, EvolOS signs firmware.
    publisher: PublicKey,
    /// The device knows managers.
    knows_managers: bool,
    /// Those that it has.
    managers: Managers,
    stage: Stage,
    receiver: Receiver,
    number: u16,
    tries: u32,
    /// When the request is sent again, or for the first time.
    due: Duration,
    /// When the stage has to be over.
    end: Duration,
    paired: Paired,
}

#[derive(Debug, Default, PartialEq, Eq)]
pub struct Progress {
    pub driver: Vec<SerialRequest>,
    pub step: Option<PairingStep>,
    /// The end. The port is closed then.
    pub result: Option<Result<Paired, PairingProblem>>,
}

impl Pairing {
    /// Send what comes back to the driver.
    pub fn new(
        wanted: Wanted,
        lead: Lead,
        publisher: PublicKey,
        now: Duration,
    ) -> (Self, SerialRequest) {
        let open = SerialRequest::Open {
            port: wanted.port,
            speed: SPEED,
        };
        let pairing = Pairing {
            wanted,
            lead,
            publisher,
            knows_managers: false,
            managers: Managers::default(),
            stage: Stage::Opening,
            receiver: Receiver::new(),
            number: 0,
            tries: 0,
            due: now,
            end: now + PATIENCE * TRIES,
            paired: Paired {
                key: PublicKey([0; 32]),
                addresses: Vec::new(),
            },
        };
        (pairing, open)
    }

    pub fn deadline(&self) -> Duration {
        match self.stage {
            Stage::Opening => self.end,
            _ => self.due.min(self.end),
        }
    }

    /// Only events of its own port belong here.
    pub fn event(&mut self, event: SerialEvent, now: Duration) -> Progress {
        let mut progress = Progress::default();
        match event {
            SerialEvent::Opened { .. } if self.stage == Stage::Opening => {
                self.begin(Stage::Hello, now);
            }
            SerialEvent::Gone { .. } | SerialEvent::Refused { .. } => {
                self.fail(PairingProblem::Unplugged, &mut progress);
            }
            SerialEvent::Data { bytes, .. } => {
                for byte in bytes {
                    if let Some(frame) = self.receiver.push::<Reply>(byte)
                        && frame.number == self.number
                        && self.stage != Stage::Over
                    {
                        match frame.content {
                            Some(reply) => self.answered(reply, now, &mut progress),
                            None => self.fail(PairingProblem::OtherVersion, &mut progress),
                        }
                    }
                }
            }
            _ => {}
        }
        self.go_on(now, &mut progress);
        progress
    }

    pub fn time(&mut self, now: Duration) -> Progress {
        let mut progress = Progress::default();
        self.go_on(now, &mut progress);
        progress
    }

    /// Nobody wants it any more.
    pub fn stop(&mut self) -> SerialRequest {
        self.stage = Stage::Over;
        SerialRequest::Close {
            port: self.wanted.port,
        }
    }

    fn begin(&mut self, stage: Stage, now: Duration) {
        self.stage = stage;
        self.tries = 0;
        (self.due, self.end) = (now, now + SLOW);
    }

    fn go_on(&mut self, now: Duration, progress: &mut Progress) {
        if self.stage == Stage::Over {
            return;
        }
        if now >= self.end {
            let problem = match self.stage {
                Stage::Network => PairingProblem::NoNetwork,
                _ => PairingProblem::Silent,
            };
            return self.fail(problem, progress);
        }
        if now < self.due {
            return;
        }
        let Some(request) = self.request() else {
            return;
        };
        if self.tries >= TRIES {
            return self.fail(PairingProblem::Silent, progress);
        }
        if self.tries == 0 {
            progress.step = match self.stage {
                Stage::Hello => Some(PairingStep::Asking),
                Stage::Join => Some(PairingStep::Joining),
                Stage::Key => Some(PairingStep::Exchanging),
                _ => progress.step,
            };
        }
        self.tries += 1;
        self.due = now + PATIENCE;
        // An answer that was late does not fit the next question.
        self.number = self.number.wrapping_add(1);
        let mut buffer = [0; MAX_FRAME];
        let Some(bytes) = frame::write(self.number, &request, &mut buffer) else {
            return self.fail(PairingProblem::Nonsense, progress);
        };
        let port = self.wanted.port;
        let parts = bytes.chunks(MAX_SERIAL).map(Vec::from);
        progress
            .driver
            .extend(parts.map(|bytes| SerialRequest::Write { port, bytes }));
    }

    fn request(&self) -> Option<Request> {
        Some(match self.stage {
            Stage::Opening | Stage::Over => return None,
            Stage::Hello => Request::About,
            Stage::Join => Request::Join(self.wanted.access.clone()?),
            Stage::Network => Request::Network,
            Stage::Key => Request::Owners,
            Stage::Own => Request::AddOwner(Owner {
                key: self.lead.me,
                name: OWNER.try_into().ok()?,
                rights: Rights::ALL,
            }),
            Stage::Trust => Request::Trust(Publisher {
                key: self.publisher,
                name: OWNER.try_into().ok()?,
            }),
            Stage::Managers => Request::Managers,
            Stage::Lead => Request::SetManagers(self.lead.first_list(&self.managers)?),
            Stage::Name => Request::Rename(self.wanted.name.as_str().try_into().ok()?),
        })
    }

    fn answered(&mut self, reply: Reply, now: Duration, progress: &mut Progress) {
        match (self.stage, reply) {
            // It has no room for another one. Then it takes no firmware from here.
            (Stage::Trust, Reply::Refused(_) | Reply::Publishers(_)) => {
                let next = if self.knows_managers {
                    Stage::Managers
                } else {
                    Stage::Name
                };
                self.begin(next, now);
            }
            // It can be used without this, and its page says what is missing.
            (Stage::Managers | Stage::Lead, Reply::Refused(_)) => self.begin(Stage::Name, now),
            (_, Reply::Refused(Refusal::OtherVersion | Refusal::NotUnderstood)) => {
                self.fail(PairingProblem::OtherVersion, progress);
            }
            (_, Reply::Refused(refusal)) => {
                self.fail(PairingProblem::Refused(refusal), progress);
            }
            (Stage::Hello, Reply::About(about)) => {
                self.knows_managers = knows_managers(&about.firmware);
                let joins = self.wanted.access.is_some();
                self.begin(if joins { Stage::Join } else { Stage::Network }, now);
            }
            (Stage::Join, Reply::Network(_)) => self.begin(Stage::Network, now),
            (Stage::Network, Reply::Network(status)) => self.joined(&status, now, progress),
            (Stage::Key, Reply::Owners { key: Some(key), .. }) => {
                self.paired.key = key;
                self.begin(Stage::Own, now);
            }
            // It makes its key only once it has secure random numbers.
            (Stage::Key, Reply::Owners { key: None, .. }) => self.wait(now),
            (Stage::Own, Reply::Owners { owners, .. }) => {
                if owners.iter().any(|owner| owner.key == self.lead.me) {
                    self.begin(Stage::Trust, now);
                } else {
                    self.fail(PairingProblem::Nonsense, progress);
                }
            }
            (Stage::Managers, Reply::Managers(managers)) => {
                let is_right = self.lead.first_list(&managers).is_none();
                self.managers = managers;
                self.begin(if is_right { Stage::Name } else { Stage::Lead }, now);
            }
            (Stage::Lead, Reply::Managers(_)) => self.begin(Stage::Name, now),
            (Stage::Name, Reply::Renamed) => {
                progress.driver.push(self.stop());
                progress.result = Some(Ok(self.paired.clone()));
            }
            _ => self.fail(PairingProblem::Nonsense, progress),
        }
    }

    fn joined(&mut self, status: &NetworkStatus, now: Duration, progress: &mut Progress) {
        let is_new = self.wanted.access.is_some();
        match (&status.change, &status.link) {
            (Change::Failed(_, problem), _) if is_new => {
                self.fail(PairingProblem::Network(*problem), progress);
            }
            // Still in the old one.
            (Change::Trying(_), _) => self.wait(now),
            (_, Link::Connected { addresses, .. }) if !addresses.is_empty() => {
                self.paired.addresses = places(addresses);
                self.begin(Stage::Key, now);
            }
            (_, Link::Off) => self.fail(PairingProblem::NoNetwork, progress),
            _ => self.wait(now),
        }
    }

    /// The device answers, but it is not ready yet.
    fn wait(&mut self, now: Duration) {
        self.tries = 1;
        self.due = now + PAUSE;
    }

    fn fail(&mut self, problem: PairingProblem, progress: &mut Progress) {
        if self.stage != Stage::Over {
            progress.driver.push(self.stop());
            progress.result = Some(Err(problem));
        }
    }
}

/// Where to reach a device that says these addresses. The one of IPv6 inside
/// the own network comes first, because no router has to assign it.
pub fn places(addresses: &Addresses) -> Vec<SocketAddr> {
    let mut all: Vec<IpAddr> = addresses.iter().copied().collect();
    let is_own = |address: &IpAddr| match address {
        IpAddr::V4(_) => false,
        IpAddr::V6(six) => six.is_unicast_link_local(),
    };
    all.sort_by_key(|address| (!is_own(address), address.is_ipv6()));
    let places = all.into_iter();
    places.map(|address| (address, PORT).into()).collect()
}
