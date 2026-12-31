//! Decides which network this PC joins, and tells the person about it.

use alloc::{
    collections::{BTreeMap, BTreeSet},
    rc::Rc,
    string::String,
    vec::Vec,
};
use core::time::Duration;
use evolos_protocol::{
    ForDevices, FrameJoin, MAX_NETWORK_NAME, MAX_NETWORKS, MAX_WIFI_PASSWORD, NETWORKS_PER_MESSAGE,
    RadioEvent, RadioRequest, Safety, WifiEvent, WifiKey, WifiKeysEvent, WifiKeysRequest,
    WifiLogin, WifiNetwork, WifiProblem, WifiRequest, WifiState,
};
use zeroize::Zeroizing;

use crate::Secret;
use crate::frames::{Address, Frame};
use crate::handshake::Random;
use crate::join::{Join, Outcome, can_be_password};
use crate::nearby::{Nearby, Wish, readable};

/// A card needs a few seconds for all channels.
const LOOKING: Duration = Duration::from_secs(15);
/// How often it looks for a known network.
const PAUSE: Duration = Duration::from_secs(30);
/// A connection that ends sooner was none.
const SHORT: Duration = Duration::from_secs(10);
/// Smaller changes of the signal are not worth a message.
const STEP: u8 = 5;
/// A handshake fails now and then, although the password is right.
const WRONG: u8 = 2;

#[derive(Debug)]
pub enum Input {
    PersonConnected,
    Person(WifiRequest),
    RadioLost,
    Radio(RadioEvent),
    KeysConnected,
    Keys(WifiKeysEvent),
    /// A restart that was ordered from far away follows.
    BeforeRestart,
}

#[derive(Debug, PartialEq, Eq)]
pub enum Output {
    Person(WifiEvent),
    Radio(RadioRequest),
    Keys(WifiKeysRequest),
}

/// A network that the person chose since the start, or has in the file.
#[derive(Clone)]
struct Known {
    /// Nothing for an open network.
    secret: Option<Secret>,
    in_file: bool,
    is_wrong: bool,
}

struct Attempt {
    name: String,
    known: Known,
    by_person: bool,
    /// The access points that did not work.
    without: Vec<Address>,
    wrong: u8,
    has_looked: bool,
    problem: Option<WifiProblem>,
}

struct Joined {
    name: String,
    signal: i8,
    safety: Safety,
    /// Kept as long as this PC is in it, although access points are forgotten.
    for_devices: ForDevices,
    since: Duration,
}

pub struct Wifi {
    random: Random,
    card: Option<Address>,
    fault: Option<String>,
    nearby: Nearby,
    known: BTreeMap<String, Known>,
    /// Joined with WPA3 since the start. Nothing less will do for them.
    only_wpa3: BTreeSet<String>,
    /// The card listens on all channels, at most until then.
    looking: Option<Duration>,
    /// The person waits for the list.
    is_asked: bool,
    /// The person left, so nothing is joined without them.
    is_paused: bool,
    next_look: Duration,
    attempt: Option<Attempt>,
    join: Option<Join>,
    joined: Option<Joined>,
    /// The network in use, also while it is lost, with what opened it. The file with
    /// the keys can be closed again by then.
    in_use: Option<(String, Option<Secret>)>,
    failed: Option<(String, WifiProblem)>,
    frames: FrameJoin,
    eapols: FrameJoin,
    told: Option<(WifiState, bool)>,
    told_networks: Vec<WifiNetwork>,
    is_list_old: bool,
    out: Vec<Output>,
}

impl Wifi {
    pub fn new(random: Random) -> Self {
        Self {
            random,
            card: None,
            fault: None,
            nearby: Nearby::default(),
            known: BTreeMap::new(),
            only_wpa3: BTreeSet::new(),
            looking: None,
            is_asked: false,
            is_paused: false,
            next_look: Duration::ZERO,
            attempt: None,
            join: None,
            joined: None,
            in_use: None,
            failed: None,
            frames: FrameJoin::default(),
            eapols: FrameJoin::default(),
            told: None,
            told_networks: Vec::new(),
            is_list_old: false,
            out: Vec::new(),
        }
    }

    pub fn handle(&mut self, input: Input, now: Duration) {
        match input {
            Input::PersonConnected => {
                self.told = None;
                self.told_networks.clear();
                self.is_list_old = true;
            }
            Input::Person(WifiRequest::Look) => self.is_asked = self.card.is_some(),
            Input::Person(WifiRequest::Leave) => {
                self.is_paused = true;
                self.in_use = None;
                self.failed = None;
                self.stop();
            }
            Input::Person(WifiRequest::Join { name, key }) => {
                // The person waits for an answer, even if it is the same as before.
                self.told = None;
                self.choose(name, key, now);
            }
            // A driver that told of a fault ends after that.
            Input::RadioLost => self.lose_card(),
            Input::Radio(event) => self.radio(event, now),
            Input::KeysConnected => self.keep_all(),
            Input::Keys(event) => self.keys(event, now),
            Input::BeforeRestart => {
                let request = WifiKeysRequest::ForRestart(self.for_restart());
                self.out.push(Output::Keys(request));
            }
        }
    }

    /// What the next start needs. An open network needs a new yes after each start, so
    /// nothing brings a PC back into one.
    fn for_restart(&self) -> Option<WifiLogin> {
        let (name, secret) = self.in_use.as_ref()?;
        Some(WifiLogin {
            name: name.clone(),
            password: secret.as_ref()?.as_str().into(),
        })
    }

    fn choose(&mut self, name: String, key: WifiKey, now: Duration) {
        let is_name = name.len() <= MAX_NETWORK_NAME && readable(name.as_bytes()).is_some();
        if self.card.is_none() || !is_name {
            return;
        }
        self.stop();
        self.is_paused = false;
        self.in_use = None;
        self.failed = None;
        let secret = match key {
            WifiKey::Nothing => Some(None),
            WifiKey::Password(password) => new_secret(password).map(Some),
            WifiKey::Known => self.known.get(&name).map(|it| it.secret.clone()),
        };
        match secret {
            Some(secret) => self.try_to_join(name, secret, true, now),
            None => self.failed = Some((name, WifiProblem::WrongPassword)),
        }
    }

    fn try_to_join(
        &mut self,
        name: String,
        secret: Option<Secret>,
        by_person: bool,
        now: Duration,
    ) {
        self.attempt = Some(Attempt {
            name,
            known: Known {
                secret,
                in_file: false,
                is_wrong: false,
            },
            by_person,
            without: Vec::new(),
            wrong: 0,
            has_looked: false,
            problem: None,
        });
        self.go_to_next(now);
    }

    /// Tries the next access point, or looks for one.
    fn go_to_next(&mut self, now: Duration) {
        let (Some(attempt), Some(own), None) = (&mut self.attempt, self.card, self.looking) else {
            return;
        };
        let secret = attempt.known.secret.clone();
        let wish = match &secret {
            None => Wish::Open,
            Some(_) if self.only_wpa3.contains(&attempt.name) => Wish::OnlyWpa3,
            Some(_) => Wish::Password,
        };
        match self.nearby.best(&attempt.name, wish, &attempt.without) {
            Some((_, way))
                if way.safety() == Safety::Wpa2
                    && !secret.as_ref().is_some_and(|it| can_be_password(it)) =>
            {
                self.give_up(WifiProblem::WrongPassword, now);
            }
            Some(best) => {
                let mut out = Vec::new();
                self.join = Some(Join::new(own, best, secret, self.random, now, &mut out));
                self.send(out);
            }
            None if !attempt.has_looked => {
                attempt.has_looked = true;
                attempt.without.clear();
                let name = attempt.name.as_bytes().into();
                self.look(name, now);
            }
            None => {
                let problem = match (attempt.problem, self.nearby.has(&attempt.name)) {
                    (Some(problem), _) => problem,
                    (None, true) => WifiProblem::Unsafe,
                    (None, false) => WifiProblem::NotFound,
                };
                self.give_up(problem, now);
            }
        }
    }

    fn give_up(&mut self, problem: WifiProblem, now: Duration) {
        let Some(attempt) = self.attempt.take() else {
            return;
        };
        self.next_look = now + PAUSE;
        let is_wrong = problem == WifiProblem::WrongPassword;
        if let Some(known) = self.known.get_mut(&attempt.name)
            && is_wrong
            && known.secret == attempt.known.secret
        {
            known.is_wrong = true;
        }
        // What nobody asked for fails in silence.
        if attempt.by_person || is_wrong {
            self.failed = Some((attempt.name, problem));
        }
    }

    fn look(&mut self, name: Vec<u8>, now: Duration) {
        self.looking = Some(now + LOOKING);
        self.send(Vec::from([RadioRequest::Scan { name }]));
    }

    fn looked(&mut self, now: Duration) {
        self.looking = None;
        self.is_asked = false;
        self.is_list_old = true;
        self.next_look = now + PAUSE;
        self.nearby.forget_old(now);
        self.look_for_devices();
        if self.attempt.is_some() {
            self.go_to_next(now);
        } else if self.is_waiting() {
            let known = self.networks().into_iter().find_map(|it| {
                let known = self.known.get(&it.name).filter(|it| !it.is_wrong)?;
                it.safety
                    .can_join()
                    .then(|| (it.name, known.secret.clone()))
            });
            if let Some((name, secret)) = known {
                self.try_to_join(name, secret, false, now);
            }
        }
    }

    /// Whether devices can join, too. What was once heard stays true: a device can hear
    /// what this PC does not hear every time.
    fn look_for_devices(&mut self) {
        if let (Some(joined), Some(join)) = (&mut self.joined, &self.join)
            && joined.for_devices == ForDevices::Unheard
        {
            joined.for_devices = self.nearby.for_devices(&join.access_point, joined.safety);
        }
    }

    /// Whether it would join a known network by itself.
    fn is_waiting(&self) -> bool {
        self.card.is_some()
            && self.attempt.is_none()
            && self.joined.is_none()
            && !self.is_paused
            && self.known.values().any(|it| !it.is_wrong)
    }

    fn radio(&mut self, event: RadioEvent, now: Duration) {
        match event {
            RadioEvent::Card { address } => {
                self.lose_card();
                self.fault = None;
                self.card = Some(address);
                self.next_look = now;
            }
            RadioEvent::Fault(text) => {
                self.lose_card();
                self.fault = Some(text);
            }
            _ if self.card.is_none() => {}
            RadioEvent::Heard {
                channel,
                signal,
                safe,
                part,
            } => {
                let Some(bytes) = self.frames.add(part) else {
                    return;
                };
                if let Some(frame) = Frame::read(&bytes) {
                    self.nearby.hear(&frame, channel, signal, now);
                    self.with_join(now, |join, out| join.frame(&frame, safe, now, out));
                }
            }
            RadioEvent::Eapol(part) => {
                if let Some(frame) = self.eapols.add(part) {
                    self.with_join(now, |join, out| join.eapol(&frame, out));
                }
            }
            RadioEvent::ScanDone if self.looking.is_some() => self.looked(now),
            RadioEvent::ScanDone => {}
            RadioEvent::Tuned(worked) => {
                self.with_join(now, |join, out| join.tuned(worked, now, out));
            }
            RadioEvent::Lost => {
                let outcome = match self.joined {
                    Some(_) => Outcome::Lost,
                    None => Outcome::Failed(WifiProblem::NoAnswer),
                };
                self.with_join(now, |_, _| Some(outcome));
            }
            RadioEvent::Signal(signal) => {
                if let Some(joined) = &mut self.joined
                    && joined.signal.abs_diff(signal) >= STEP
                {
                    joined.signal = signal;
                }
            }
        }
    }

    fn with_join(
        &mut self,
        now: Duration,
        act: impl FnOnce(&mut Join, &mut Vec<RadioRequest>) -> Option<Outcome>,
    ) {
        let Some(join) = &mut self.join else {
            return;
        };
        let mut out = Vec::new();
        let outcome = act(join, &mut out);
        self.send(out);
        match outcome {
            None => {}
            Some(Outcome::Joined) => self.is_in(now),
            Some(Outcome::Failed(problem)) => self.failed_once(problem, now),
            Some(Outcome::Lost) => self.lost(now),
        }
    }

    fn is_in(&mut self, now: Duration) {
        let (Some(join), Some(attempt)) = (&self.join, self.attempt.take()) else {
            return;
        };
        let safety = join.way.safety();
        if safety == Safety::Wpa3 {
            self.only_wpa3.insert(attempt.name.clone());
        }
        let before = self.known.get(&attempt.name);
        let in_file = before.is_some_and(|it| it.in_file && it.secret == attempt.known.secret);
        let known = Known {
            in_file,
            ..attempt.known
        };
        if attempt.by_person {
            self.out.extend(keep(&attempt.name, &known));
        }
        self.in_use = Some((attempt.name.clone(), known.secret.clone()));
        self.known.insert(attempt.name.clone(), known);
        self.is_list_old = true;
        self.failed = None;
        self.joined = Some(Joined {
            name: attempt.name,
            signal: join.access_point.signal,
            safety,
            for_devices: self.nearby.for_devices(&join.access_point, safety),
            since: now,
        });
    }

    fn lost(&mut self, now: Duration) {
        self.let_go();
        let Some(joined) = self.joined.take() else {
            return;
        };
        self.next_look = now + PAUSE;
        if joined.since + SHORT <= now
            && let Some(known) = self.known.get(&joined.name)
        {
            let secret = known.secret.clone();
            self.try_to_join(joined.name, secret, false, now);
        }
    }

    fn failed_once(&mut self, problem: WifiProblem, now: Duration) {
        let address = self.join.as_ref().map(|it| it.access_point.station.address);
        self.let_go();
        let Some(attempt) = &mut self.attempt else {
            return;
        };
        attempt.problem = Some(problem);
        if problem == WifiProblem::WrongPassword {
            attempt.wrong += 1;
            if attempt.wrong == WRONG {
                return self.give_up(problem, now);
            }
        } else {
            attempt.without.extend(address);
        }
        self.go_to_next(now);
    }

    fn keys(&mut self, event: WifiKeysEvent, now: Duration) {
        self.is_list_old = true;
        let (name, password) = match event {
            WifiKeysEvent::Clear => return self.known.retain(|_, it| !it.in_file),
            WifiKeysEvent::Network { name, password } => (name, password),
        };
        let Some(secret) = new_secret(password) else {
            return;
        };
        // The file now has what the person typed.
        if let Some(known) = self.known.get_mut(&name)
            && known.secret.as_ref() == Some(&secret)
        {
            known.in_file = true;
            return;
        }
        let has_room = self.known.len() < MAX_NETWORKS && name.len() <= MAX_NETWORK_NAME;
        if has_room && !self.known.contains_key(&name) {
            let known = Known {
                secret: Some(secret),
                in_file: true,
                is_wrong: false,
            };
            self.known.insert(name, known);
            self.next_look = now;
        }
    }

    /// Whoever keeps the passwords is new and knows none that was typed.
    fn keep_all(&mut self) {
        let known = self.known.iter().filter(|(_, it)| !it.is_wrong);
        self.out
            .extend(known.filter_map(|(name, known)| keep(name, known)));
    }

    /// Ends what is there and what is tried.
    fn stop(&mut self) {
        self.let_go();
        self.attempt = None;
        self.joined = None;
    }

    fn let_go(&mut self) {
        if let Some(mut join) = self.join.take() {
            let mut out = Vec::new();
            join.leave(&mut out);
            self.send(out);
        }
    }

    fn lose_card(&mut self) {
        self.join = None;
        self.attempt = None;
        self.joined = None;
        self.failed = None;
        self.looking = None;
        self.is_asked = false;
        self.card = None;
        self.nearby = Nearby::default();
        self.frames = FrameJoin::default();
        self.eapols = FrameJoin::default();
        self.is_list_old = true;
    }

    fn send(&mut self, requests: Vec<RadioRequest>) {
        self.out.extend(requests.into_iter().map(Output::Radio));
    }

    /// Does what is due and says what goes out.
    pub fn go_on(&mut self, now: Duration) -> Vec<Output> {
        if self.looking.is_some_and(|until| until <= now) {
            self.looked(now);
        }
        self.with_join(now, |join, out| join.time(now, out));
        let is_free = self.looking.is_none() && self.attempt.is_none();
        if is_free && (self.is_asked || (self.is_waiting() && self.next_look <= now)) {
            self.look(Vec::new(), now);
        }
        self.tell();
        core::mem::take(&mut self.out)
    }

    /// When [`Self::go_on`] has something to do again.
    pub fn until(&self) -> Option<Duration> {
        let join = self.join.as_ref().and_then(|it| it.until);
        let next = (self.looking.is_none() && self.is_waiting()).then_some(self.next_look);
        [self.looking, join, next].into_iter().flatten().min()
    }

    fn tell(&mut self) {
        let now = (self.state(), self.is_asked);
        if self.told.as_ref() != Some(&now) {
            let (state, looking) = now.clone();
            self.told = Some(now);
            self.out
                .push(Output::Person(WifiEvent::State { state, looking }));
        }
        if !core::mem::take(&mut self.is_list_old) {
            return;
        }
        let networks = self.networks();
        if networks == self.told_networks {
            return;
        }
        let mut rest = &networks[..];
        loop {
            let (part, after) = rest.split_at(rest.len().min(NETWORKS_PER_MESSAGE));
            self.out.push(Output::Person(WifiEvent::Networks {
                networks: part.into(),
                last: after.is_empty(),
            }));
            rest = after;
            if rest.is_empty() {
                break;
            }
        }
        self.told_networks = networks;
    }

    fn networks(&self) -> Vec<WifiNetwork> {
        self.nearby.networks(|name| self.known.contains_key(name))
    }

    fn state(&self) -> WifiState {
        if let Some(text) = &self.fault {
            return WifiState::Broken(text.clone());
        }
        if self.card.is_none() {
            return WifiState::NoCard;
        }
        if let Some(joined) = &self.joined {
            return WifiState::Joined {
                name: joined.name.clone(),
                signal: joined.signal,
                safety: joined.safety,
                for_devices: joined.for_devices,
            };
        }
        if let Some(attempt) = &self.attempt {
            return WifiState::Joining(attempt.name.clone());
        }
        match &self.failed {
            Some((name, problem)) => WifiState::Failed {
                name: name.clone(),
                problem: *problem,
            },
            None => WifiState::Idle,
        }
    }
}

fn keep(name: &str, known: &Known) -> Option<Output> {
    let secret = known.secret.as_ref().filter(|_| !known.in_file)?;
    Some(Output::Keys(WifiKeysRequest::Keep {
        name: name.into(),
        password: secret.as_str().into(),
    }))
}

fn new_secret(password: String) -> Option<Secret> {
    let password = Zeroizing::new(password);
    let is_fine = (1..=MAX_WIFI_PASSWORD).contains(&password.len());
    is_fine.then(|| Rc::new(password))
}

#[cfg(test)]
mod tests;
