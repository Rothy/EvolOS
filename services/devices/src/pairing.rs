//! Pairs a device that is connected by USB: it gets its Wi-Fi, both sides
//! learn the key of the other one, and the device gets its name. After that,
//! the cable is not needed any more. See docs/adr/0030-pairing.md
//!
//! A device that is in the list already can also get nothing but its Wi-Fi. Where a
//! password comes from and how long it stays here: docs/adr/0076-wi-fi-for-devices.md

use alloc::{string::String, vec::Vec};
use core::{
    net::{IpAddr, SocketAddr},
    time::Duration,
};

use crate::device::leading::{Lead, knows_managers};
use evolos_device::{
    Access, Addresses, Change, Link, Managers, NetworkProblem, NetworkStatus, Owner, PORT,
    Password, PublicKey, Publisher, Refusal, Reply, Request, Rights,
};
use evolos_protocol::{
    DeviceWifiEvent, DeviceWifiRequest, PairWifi, PairingProblem, PairingStep, SerialEvent,
    SerialRequest, can_change_wifi,
};
use zeroize::{Zeroize, Zeroizing};

use crate::{arrivals::Agreed, wire::Wire};

/// What a device calls this EvolOS.
const OWNER: &str = "EvolOS";
/// For one answer. Saving something takes a device a moment.
const PATIENCE: Duration = Duration::from_millis(1500);
/// Some boards start again when somebody opens their port.
const TRIES: u32 = 6;
/// Until a request that got a "not yet" is sent again.
const PAUSE: Duration = Duration::from_secs(1);
/// To get an address in the Wi-Fi that the device has, or to make a key. The cell
/// `keys` can also need so long, because it does nothing else while it opens its file.
const SLOW: Duration = Duration::from_secs(45);
/// To try another Wi-Fi. If it does not work, a device needs up to 189 seconds until it
/// says so, see `embedded/espressif/src/radio.rs`.
const TRIAL: Duration = Duration::from_secs(200);

/// What a person asked for.
pub struct Wanted {
    pub id: u32,
    pub port: u32,
    /// `None`: EvolOS chooses one.
    pub name: Option<String>,
    pub wifi: PairWifi,
    /// What the person saw, see [`evolos_protocol::Met::number`].
    pub met: Option<u32>,
    /// The device is in the list, and only gets its Wi-Fi.
    pub is_rejoin: bool,
}

/// The other Wi-Fi that the device gets.
struct Joining {
    name: String,
    /// The cell `keys` has the password.
    is_known: bool,
    /// Only until it is sent.
    password: Option<Zeroizing<String>>,
    /// Nobody knows whether the device got it.
    is_unsure: bool,
}

/// What the device said about itself at the end.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Paired {
    pub key: PublicKey,
    pub addresses: Vec<SocketAddr>,
}

/// In their order.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
enum Stage {
    /// Until the driver has opened the port.
    Opening,
    Hello,
    /// Until it has said its key. Another device than the one that the person saw gets
    /// nothing.
    Meet,
    /// In which network it is. Only for an older firmware.
    Look,
    /// Until the cell `keys` has answered.
    Ask,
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
    pub id: u32,
    pub port: u32,
    pub agreed: Agreed,
    /// `None`: it stays in the one that it has.
    joining: Option<Joining>,
    /// For the question to the cell `keys`.
    number: u32,
    /// That cell knows the question.
    has_asked: bool,
    lead: Lead,
    /// With this key, EvolOS signs firmware.
    publisher: PublicKey,
    /// The device knows managers.
    knows_managers: bool,
    tells_truth: bool,
    /// Those that it has.
    managers: Managers,
    stage: Stage,
    wire: Wire,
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
    /// For the cell `keys`.
    pub keys: Option<DeviceWifiRequest>,
    pub step: Option<PairingStep>,
    /// The end. The port is closed then.
    pub result: Option<Result<Paired, PairingProblem>>,
}

impl Pairing {
    /// Send what comes back to the driver. `number` is another one for each pairing.
    pub fn new(
        wanted: Wanted,
        agreed: Agreed,
        lead: Lead,
        publisher: PublicKey,
        number: u32,
        now: Duration,
    ) -> (Self, SerialRequest) {
        let wire = Wire::new(wanted.port);
        let open = wire.open();
        let joining = |name, password: Option<Zeroizing<String>>| Joining {
            name,
            is_known: password.is_none(),
            password,
            is_unsure: false,
        };
        let joining = match wanted.wifi {
            PairWifi::Keep => None,
            PairWifi::Known(name) => Some(joining(name, None)),
            PairWifi::Typed(access) => {
                let name = access.name.as_str().into();
                let password = Zeroizing::new(access.password.0.as_str().into());
                wipe(access);
                Some(joining(name, Some(password)))
            }
        };
        let pairing = Pairing {
            id: wanted.id,
            port: wanted.port,
            agreed,
            joining,
            number,
            has_asked: false,
            lead,
            publisher,
            knows_managers: false,
            tells_truth: false,
            managers: Managers::default(),
            stage: Stage::Opening,
            wire,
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
            Stage::Opening | Stage::Ask => self.end,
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
            // It could have said "yes" by itself. After the password is sent, that
            // changes nothing any more.
            SerialEvent::BesideInput { .. } if self.hands_out() => {
                self.fail(PairingProblem::BesideInput, &mut progress);
            }
            SerialEvent::Data { bytes, .. } => {
                for reply in self.wire.answers(bytes) {
                    match reply {
                        _ if self.stage == Stage::Over => {}
                        Some(reply) => self.answered(reply, now, &mut progress),
                        None => self.fail(PairingProblem::OtherVersion, &mut progress),
                    }
                }
            }
            _ => {}
        }
        self.go_on(now, false, &mut progress);
        progress
    }

    /// `is_quiet`: the driver said nothing for a moment. A password from the file of keys
    /// is only sent then, because a keyboard beside the device can be the next thing.
    pub fn time(&mut self, now: Duration, is_quiet: bool) -> Progress {
        let mut progress = Progress::default();
        self.go_on(now, is_quiet, &mut progress);
        progress
    }

    /// The newest one, before each step: a Wi-Fi can take minutes, and somebody else can
    /// lead by then. `None` if this EvolOS has no key any more.
    pub fn follow(&mut self, lead: Option<Lead>, now: Duration) -> Progress {
        let mut progress = Progress::default();
        match lead {
            None => self.fail(PairingProblem::NoKey, &mut progress),
            Some(lead) if lead != self.lead => {
                self.lead = lead;
                if (Stage::Own..=Stage::Name).contains(&self.stage) {
                    // It has heard of the old one. An answer that is still on its way
                    // belongs to an older question.
                    self.begin(Stage::Own, now);
                    self.go_on(now, false, &mut progress);
                }
            }
            Some(_) => {}
        }
        progress
    }

    /// Whether this is the number of its question to the cell `keys`.
    pub fn has_number(&self, number: u32) -> bool {
        self.number == number
    }

    /// An answer to another question than the open one means nothing.
    pub fn keys(&mut self, event: DeviceWifiEvent, now: Duration) -> Progress {
        let mut progress = Progress::default();
        let is_asking = self.stage == Stage::Ask && self.has_asked;
        let is_open = |number| is_asking && self.number == number;
        match event {
            DeviceWifiEvent::Given { number, login } if is_open(number) => {
                let fits = login.for_device().map(wipe).is_some();
                let password = Zeroizing::new(login.password);
                match &mut self.joining {
                    Some(joining) if fits && joining.name == login.name => {
                        joining.password = Some(password);
                        // It can be somewhere else by now.
                        self.begin(self.before_join(), now);
                    }
                    _ => self.fail(PairingProblem::NoPassword, &mut progress),
                }
            }
            DeviceWifiEvent::Given { login, .. } => drop(Zeroizing::new(login.password)),
            DeviceWifiEvent::NotGiven { number } if is_open(number) => {
                self.fail(PairingProblem::NoPassword, &mut progress);
            }
            DeviceWifiEvent::NotGiven { .. } => {}
        }
        progress
    }

    /// The cell `keys` is gone, and a new one knows nothing of the question.
    pub fn keys_lost(&mut self) -> Progress {
        let mut progress = Progress::default();
        self.has_asked = false;
        if self.stage == Stage::Ask {
            self.fail(PairingProblem::NoPassword, &mut progress);
        }
        progress
    }

    /// The device is to get a password from the file of keys, and did not get it yet.
    fn hands_out(&self) -> bool {
        self.joining.as_ref().is_some_and(|joining| {
            joining.is_known && (self.stage < Stage::Join || joining.password.is_some())
        })
    }

    #[cfg(test)]
    pub(crate) fn has_password(&self) -> bool {
        let joining = self.joining.as_ref();
        joining.is_some_and(|joining| joining.password.is_some())
    }

    /// Nobody wants it any more.
    pub fn stop(&mut self) -> SerialRequest {
        self.stage = Stage::Over;
        // A password goes with it.
        self.joining = None;
        self.wire.close()
    }

    fn begin(&mut self, stage: Stage, now: Duration) {
        self.stage = stage;
        self.tries = 0;
        let limit = match stage {
            Stage::Network if self.joining.is_some() => TRIAL,
            _ => SLOW,
        };
        (self.due, self.end) = (now, now + limit);
    }

    /// What comes before another Wi-Fi. An older firmware that is connected could keep
    /// one that does not work.
    fn before_join(&self) -> Stage {
        match &self.joining {
            None => Stage::Network,
            Some(_) if !self.tells_truth => Stage::Look,
            Some(_) => self.next_for_join(),
        }
    }

    fn next_for_join(&self) -> Stage {
        match &self.joining {
            Some(joining) if joining.password.is_none() => Stage::Ask,
            _ => Stage::Join,
        }
    }

    fn go_on(&mut self, now: Duration, is_quiet: bool, progress: &mut Progress) {
        if self.stage == Stage::Over {
            return;
        }
        if now >= self.end {
            let problem = match self.stage {
                Stage::Network => PairingProblem::NoNetwork,
                Stage::Ask => PairingProblem::NoPassword,
                _ => PairingProblem::Silent,
            };
            return self.fail(problem, progress);
        }
        if now < self.due {
            return;
        }
        if self.stage == Stage::Ask {
            if let Some(joining) = self.joining.as_ref().filter(|_| !self.has_asked) {
                let (number, name) = (self.number, joining.name.clone());
                progress.keys = Some(DeviceWifiRequest::Give { number, name });
                self.has_asked = true;
            }
            return;
        }
        if self.stage == Stage::Join {
            if self.tries > 0 {
                // The password is gone from here. The device says whether it has it.
                self.joining.iter_mut().for_each(|one| one.is_unsure = true);
                self.begin(Stage::Network, now);
            } else if !is_quiet && self.hands_out() {
                return;
            }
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
        match self.wire.ask(&request) {
            Some(requests) => progress.driver.extend(requests),
            None => self.fail(PairingProblem::Nonsense, progress),
        }
        if let Request::Join(access) = request {
            wipe(access);
        }
    }

    /// Takes the password along.
    fn request(&mut self) -> Option<Request> {
        Some(match self.stage {
            Stage::Opening | Stage::Ask | Stage::Over => return None,
            Stage::Hello => Request::About,
            Stage::Join => {
                let joining = self.joining.as_mut()?;
                let password = joining.password.take()?;
                Request::Join(Access {
                    name: joining.name.as_str().try_into().ok()?,
                    password: Password(password.as_str().try_into().ok()?),
                })
            }
            Stage::Look | Stage::Network => Request::Network,
            Stage::Meet | Stage::Key => Request::Owners,
            Stage::Own => Request::AddOwner(Owner {
                key: self.lead.leader,
                name: OWNER.try_into().ok()?,
                rights: Rights::ALL,
            }),
            Stage::Trust => Request::Trust(Publisher {
                key: self.publisher,
                name: OWNER.try_into().ok()?,
            }),
            Stage::Managers => Request::Managers,
            Stage::Lead => Request::SetManagers(self.lead.first_list(&self.managers)?),
            Stage::Name => Request::Rename(self.agreed.name.as_deref()?.try_into().ok()?),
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
                self.tells_truth = can_change_wifi(&about.firmware);
                let next = match self.agreed.key {
                    Some(_) => Stage::Meet,
                    None => self.before_join(),
                };
                self.begin(next, now);
            }
            (Stage::Meet, Reply::Owners { key: Some(key), .. }) => {
                if self.is_agreed(key) {
                    self.begin(self.before_join(), now);
                } else {
                    self.fail(PairingProblem::Changed, progress);
                }
            }
            (Stage::Look, Reply::Network(status)) => self.looked(&status, now, progress),
            (Stage::Join, Reply::Network(_)) => self.begin(Stage::Network, now),
            (Stage::Network, Reply::Network(status)) => self.joined(&status, now, progress),
            (Stage::Key, Reply::Owners { key: Some(key), .. }) => {
                if self.is_agreed(key) {
                    self.paired.key = key;
                    self.begin(Stage::Own, now);
                } else {
                    self.fail(PairingProblem::Changed, progress);
                }
            }
            // It makes its key only once it has secure random numbers.
            (Stage::Meet | Stage::Key, Reply::Owners { key: None, .. }) => self.wait(now),
            (Stage::Own, Reply::Owners { owners, .. }) => {
                if owners.iter().any(|owner| owner.key == self.lead.leader) {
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
                self.finish(progress);
            }
            _ => self.fail(PairingProblem::Nonsense, progress),
        }
    }

    /// Whether this is the device that the person saw, if they saw one.
    fn is_agreed(&self, key: PublicKey) -> bool {
        self.agreed.key.is_none_or(|agreed| agreed == key)
    }

    /// Where a device with an older firmware is, right before it gets another Wi-Fi.
    fn looked(&mut self, status: &NetworkStatus, now: Duration, progress: &mut Progress) {
        let wanted = self.joining.as_ref().map(|joining| joining.name.as_str());
        match &status.link {
            Link::Connected { name, .. } if Some(name.as_str()) == wanted => {
                // It is where it should be, and needs no password.
                self.joining = None;
                self.begin(Stage::Network, now);
            }
            Link::Connected { .. } => self.fail(PairingProblem::OldFirmware, progress),
            _ => self.begin(self.next_for_join(), now),
        }
    }

    fn joined(&mut self, status: &NetworkStatus, now: Duration, progress: &mut Progress) {
        let connected = match &status.link {
            Link::Connected {
                name, addresses, ..
            } if !addresses.is_empty() => Some((name, addresses)),
            _ => None,
        };
        let Some(joining) = &mut self.joining else {
            return match (&status.change, &status.link, connected) {
                // Still in the old one.
                (Change::Trying(_), ..) => self.wait(now),
                (_, _, Some((_, addresses))) => self.is_in(places(addresses), now, progress),
                (_, Link::Off, _) => self.fail(PairingProblem::NoNetwork, progress),
                _ => self.wait(now),
            };
        };
        if joining.is_unsure {
            // A failure can be an old one, but nothing fails so soon.
            let has_it = match &status.change {
                Change::Trying(name) | Change::Accepted(name) => *name == *joining.name,
                Change::None | Change::Failed(..) => false,
            };
            if !has_it {
                return self.fail(PairingProblem::Silent, progress);
            }
            joining.is_unsure = false;
        }
        match (&status.change, &status.link, connected) {
            (Change::Failed(_, problem), ..) => {
                if *problem == NetworkProblem::Password && self.has_asked {
                    let number = self.number;
                    progress.keys = Some(DeviceWifiRequest::Fails { number });
                }
                self.fail(PairingProblem::Network(*problem), progress);
            }
            (Change::Trying(_), ..) | (_, Link::Connecting(_), _) => self.wait(now),
            (_, _, Some((name, addresses))) if *name == *joining.name => {
                let number = self.number;
                let works = DeviceWifiRequest::Works { number };
                progress.keys = self.has_asked.then_some(works);
                self.is_in(places(addresses), now, progress);
            }
            // It started again and does not know the new one.
            _ => self.fail(PairingProblem::NoNetwork, progress),
        }
    }

    fn is_in(&mut self, places: Vec<SocketAddr>, now: Duration, progress: &mut Progress) {
        self.paired.addresses = places;
        match (&self.agreed.name, self.agreed.key) {
            // It is in the list, and nothing proves more than before.
            (None, Some(key)) => {
                self.paired.key = key;
                self.finish(progress);
            }
            _ => self.begin(Stage::Key, now),
        }
    }

    /// The device answers, but it is not ready yet.
    fn wait(&mut self, now: Duration) {
        self.tries = 1;
        self.due = now + PAUSE;
    }

    fn finish(&mut self, progress: &mut Progress) {
        progress.driver.push(self.stop());
        progress.result = Some(Ok(self.paired.clone()));
    }

    fn fail(&mut self, problem: PairingProblem, progress: &mut Progress) {
        if self.stage != Stage::Over {
            progress.driver.push(self.stop());
            progress.result = Some(Err(problem));
        }
    }
}

/// Overwrites the password.
pub(crate) fn wipe(access: Access) {
    access.password.0.into_bytes().as_mut_slice().zeroize();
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
