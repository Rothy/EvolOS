//! In which Wi-Fi a device is, and the one request that tells it to change. Who is told and
//! when is in [`crate::moving`].
//!
//! Later firmware gets other requests for this. They belong here: [`Device::join`] tells a
//! device to change, and [`Device::judge`] says what became of it.

use core::fmt;
use evolos_device::{Access, Change, NetworkProblem, Password};
use evolos_protocol::{DeviceWifi, MoveState, WifiLogin, WifiName};
use zeroize::Zeroizing;

use super::*;
use crate::pairing::wipe;

/// A network and its password, from the answer of `keys` until the device is told.
#[derive(Clone, PartialEq, Eq)]
pub struct Login {
    network: WifiName,
    password: Zeroizing<String>,
}

/// Says nothing about the network and its password, wherever this is printed.
impl fmt::Debug for Login {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        f.write_str("Login")
    }
}

impl Login {
    /// `None` if this is another network, or if no device takes it.
    pub fn new(login: WifiLogin, wanted: &WifiName) -> Option<Login> {
        let fits = login.for_device().map(wipe).is_some();
        let password = Zeroizing::new(login.password);
        let network = WifiName(login.name);
        (fits && network == *wanted).then_some(Login { network, password })
    }

    /// Works once, because the password goes along.
    fn take(&mut self) -> Option<Access> {
        let password = core::mem::take(&mut self.password);
        (!password.is_empty()).then_some(())?;
        Some(Access {
            name: self.network.0.as_str().try_into().ok()?,
            password: Password(password.as_str().try_into().ok()?),
        })
    }
}

/// What became of the request itself.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Told {
    /// The device never got it.
    NotSent(DeviceProblem),
    Refused(Refusal),
    /// It got it. Without an answer, that is only likely.
    Sent,
}

/// What a device says after it was told.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Judged {
    /// It is there, and EvolOS reaches it there.
    Joined,
    Trying,
    WentBack(NetworkProblem),
    /// It is somewhere else and does not say why.
    Elsewhere,
}

/// What this EvolOS knows about the Wi-Fi of a device. Nothing of it is saved.
#[derive(Default)]
pub struct Wifi {
    /// Where it was when it said so last.
    has: Option<WifiName>,
    pub state: MoveState,
    /// What the chat knows.
    shown: (Option<WifiName>, MoveState),
    /// A person agreed that it moves, in the move that goes on or in the last one.
    pub is_named: bool,
    /// It is its turn, so it needs a line and gets nothing else to do.
    pub is_on_turn: bool,
    /// Since the start. Such a device comes last.
    pub has_failed: bool,
    /// How often its turn ended before it was told.
    pub passes: u8,
    /// It was lost already when a person agreed once more. If it comes back while the move
    /// goes on, it has its turn.
    pub can_return: bool,
    told: Option<Told>,
    /// Where it was told to go last, and whether it said that it got this.
    goes_to: Option<(WifiName, bool)>,
    /// What it said about its last change before that.
    before: Option<Change>,
}

impl Device {
    pub fn show_wifi(&mut self) -> DeviceWifi {
        let now = self.wifi_now();
        self.wifi.shown = (now.has.clone(), now.state.clone());
        now
    }

    /// The same, but it stays news for the chat.
    pub fn wifi_now(&self) -> DeviceWifi {
        DeviceWifi {
            device: self.key,
            has: self.wifi.has.clone(),
            state: self.wifi.state.clone(),
        }
    }

    /// `None` if the chat knows it already.
    pub fn new_wifi(&mut self) -> Option<DeviceWifi> {
        let (has, state) = &self.wifi.shown;
        let is_new = *has != self.wifi.has || *state != self.wifi.state;
        is_new.then(|| self.show_wifi())
    }

    pub fn is_in(&self, network: &WifiName) -> bool {
        self.wifi.has.as_ref() == Some(network)
    }

    pub(super) fn heard_network(&mut self, status: NetworkStatus) {
        if let Link::Connected { name, .. } = &status.link {
            self.wifi.has = Some(WifiName(name.as_str().into()));
        }
        self.network = Some(status);
    }

    /// EvolOS may not see it any more.
    pub(super) fn forget_wifi(&mut self) {
        self.network = None;
        self.wifi.has = None;
    }

    /// It has a line and said on this one what it runs and where it is.
    pub fn is_ready_to_move(&self) -> bool {
        self.has_line && self.knows_firmware && !self.claims && self.is_idle()
    }

    /// Why it cannot be told. Only once it is ready.
    pub fn check_move(&self) -> Result<(), DeviceProblem> {
        if !self.rights.observe || self.network.is_none() {
            // Nobody could see where it is afterwards.
            return Err(DeviceProblem::Missing(Right::Observe));
        }
        can_change_wifi(&self.firmware)
            .then_some(())
            .ok_or(DeviceProblem::OldFirmware)
    }

    /// Its address stays the same in another Wi-Fi.
    pub fn is_reached_inside(&self) -> bool {
        matches!(self.reached, Some(IpAddr::V6(six)) if six.is_unicast_link_local())
    }

    pub fn last_contact(&self) -> Option<Duration> {
        self.last_contact
    }

    /// Tells it to go there, before everything else that waits. A person agreed to this,
    /// so it does not need the right to develop. See [`Device::take_told`].
    pub fn join(&mut self, login: Login, now: Duration) -> Outcome {
        let mut outcome = Outcome::default();
        self.wifi.told = None;
        if !self.has_line {
            // The password would wait with it.
            self.wifi.told = Some(Told::NotSent(DeviceProblem::Unreachable));
            return outcome;
        }
        let job = Job {
            id: None,
            wish: Wish::Move(login),
            deadline: now + PATIENCE,
        };
        self.jobs.insert(usize::from(self.sent.is_some()), job);
        self.go_on(&mut outcome, now);
        outcome
    }

    /// The request for the first job, if that is to move. The password goes with it.
    pub(super) fn request_move(&mut self) -> Option<Request> {
        let Some(Wish::Move(login)) = self.jobs.front_mut().map(|job| &mut job.wish) else {
            return None;
        };
        let access = login.take()?;
        self.wifi.goes_to = Some((login.network.clone(), false));
        self.wifi.state = MoveState::Tries;
        Some(Request::Join(access))
    }

    /// The device answered to it. The answer is from the old Wi-Fi, so it says nothing
    /// about the new one.
    pub(super) fn answered_move(&mut self, reply: &Reply, outcome: &mut Outcome) {
        match reply {
            Reply::Refused(refusal) => {
                if matches!(refusal, Refusal::NotLeading { .. }) {
                    self.claims = self.lead.is_some();
                }
                self.wifi.told = Some(Told::Refused(refusal.clone()));
            }
            reply => {
                if let (Reply::Network(_), Some((_, is_sure))) = (reply, &mut self.wifi.goes_to) {
                    *is_sure = true;
                }
                self.leaves(outcome);
            }
        }
    }

    /// Nobody waits for an answer any more. That it does not come is nothing unusual.
    pub(super) fn gave_up_move(&mut self, problem: DeviceProblem, outcome: &mut Outcome) {
        if problem == DeviceProblem::Unconfirmed {
            self.leaves(outcome);
        } else {
            self.wifi.told = Some(Told::NotSent(problem));
        }
    }

    /// Only what it says on a new line counts from now on. The old line can live on, if the
    /// device gets the same address there.
    fn leaves(&mut self, outcome: &mut Outcome) {
        self.wifi.told = Some(Told::Sent);
        self.wifi.before = self.network.take().map(|status| status.change);
        outcome.hangs_up = self.has_line;
    }

    pub fn has_told(&self) -> bool {
        self.wifi.told.is_some()
    }

    pub fn take_told(&mut self) -> Option<Told> {
        self.wifi.told.take()
    }

    /// Nobody wants it to move any more. Returns whether it can still do it.
    pub fn stop_move(&mut self) -> bool {
        let is_sent = self.sent.is_some();
        let mut place = 0;
        let mut has_left = matches!(self.wifi.told, Some(Told::Sent));
        self.jobs.retain(|job| {
            place += 1;
            let is_move = matches!(job.wish, Wish::Move(_));
            has_left |= is_move && is_sent && place == 1;
            !is_move || is_sent && place == 1
        });
        has_left
    }

    /// What it says since it was told, on a new line. `None` until it says something.
    pub fn judge(&self) -> Option<Judged> {
        let (wanted, is_sure) = self.wifi.goes_to.as_ref()?;
        if self.has_line && self.knows_firmware && !self.rights.observe {
            // A person took the right away meanwhile.
            return Some(Judged::Elsewhere);
        }
        let status = self.network.as_ref()?;
        if matches!(&status.link, Link::Connected { name, .. } if *name == *wanted.0) {
            return Some(Judged::Joined);
        }
        let is_new = *is_sure || self.wifi.before.as_ref() != Some(&status.change);
        Some(match &status.change {
            Change::Trying(name) if *name == *wanted.0 => Judged::Trying,
            Change::Failed(name, problem) if *name == *wanted.0 && is_new => {
                Judged::WentBack(*problem)
            }
            _ => Judged::Elsewhere,
        })
    }

    /// Asks once more where it is, as soon as it says that.
    pub fn ask_network(&mut self, now: Duration) -> Outcome {
        let mut outcome = Outcome::default();
        self.network = None;
        if self.has_line {
            self.add(None, Wish::Network, now);
            self.go_on(&mut outcome, now);
        }
        outcome
    }

    /// Looks whether the last move is good after all. `wanted` is the network of its rule.
    pub fn settle_wifi(&mut self, wanted: Option<&WifiName>) {
        if wanted.is_some_and(|wanted| self.is_in(wanted)) {
            self.wifi.has_failed = false;
            self.wifi.state = MoveState::Still;
        } else if self.wifi.state == MoveState::Away {
            match self.judge() {
                Some(Judged::Joined) => {
                    self.wifi.has_failed = false;
                    self.wifi.state = MoveState::Still;
                }
                Some(Judged::WentBack(problem)) => self.wifi.state = MoveState::Failed(problem),
                Some(Judged::Elsewhere) => {
                    self.wifi.state = MoveState::NotMoved(DeviceProblem::Unconfirmed);
                }
                Some(Judged::Trying) | None => {}
            }
        } else if matches!(
            self.wifi.state,
            MoveState::Failed(_) | MoveState::NotMoved(_)
        ) && let Some((tried, _)) = &self.wifi.goes_to
            && wanted != Some(tried)
        {
            // That says nothing about the Wi-Fi of its rule now.
            self.wifi.state = MoveState::Still;
        }
    }
}
