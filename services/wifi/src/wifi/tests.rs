//! Joins a made-up access point, which answers like a real one.

mod whole;

use super::*;
use crate::crypto::key_of_password;
use crate::frames::{
    self, ASSOCIATION_REQUEST, ASSOCIATION_RESPONSE, AUTHENTICATION, BEACON, CHANNEL,
    DEAUTHENTICATION, NAME, RATES, element, number,
};
use crate::handshake::tests::{OTHER, OWN, Other, way};
use crate::sae::{COMMIT, Commit, Proof, point_by_hash};
use crate::safety::Login;
use evolos_protocol::{RadioKeyKind, split_frame};

const START: Duration = Duration::from_secs(100);
const PASSWORD: &str = "correct horse";

/// The access point, and the card between it and this PC.
struct Air {
    login: Option<Login>,
    channel: u8,
    password: &'static str,
    /// Wants to see this again before it calculates.
    token: Option<u8>,
    commit: Option<Commit>,
    proof: Option<Proof>,
    handshake: Option<Other>,
    /// It is there, but says nothing.
    is_silent: bool,
    keys: Vec<RadioKeyKind>,
    is_open: bool,
    scans: usize,
    left: usize,
    log: Vec<RadioEvent>,
}

impl Air {
    fn new(login: Option<Login>) -> Self {
        Self {
            login,
            channel: 6,
            password: PASSWORD,
            token: None,
            commit: None,
            proof: None,
            handshake: None,
            is_silent: false,
            keys: Vec::new(),
            is_open: false,
            scans: 0,
            left: 0,
            log: Vec::new(),
        }
    }

    fn beacon(&self) -> Vec<u8> {
        self.beacon_at(self.channel, OTHER)
    }

    fn beacon_at(&self, channel: u8, address: Address) -> Vec<u8> {
        let mut body = vec![0; 8];
        body.extend([100, 0, if self.login.is_some() { 0x11 } else { 1 }, 0]);
        body.extend(element(NAME, b"Home"));
        body.extend(element(RATES, &[0x82, 0x84, 0x8b, 0x96, 12, 24, 48, 108]));
        body.extend(element(CHANNEL, &[channel]));
        body.extend(self.login.map(|it| way(it).elements()).unwrap_or_default());
        let mut frame = frames::write(BEACON, address, address, false, &body);
        frame[4..10].copy_from_slice(&frames::EVERYBODY);
        frame
    }

    fn frame(&self, kind: u8, to: Address, body: &[u8]) -> Vec<u8> {
        let mut frame = frames::write(kind, OTHER, OTHER, false, body);
        frame[4..10].copy_from_slice(&to);
        frame
    }

    fn answer(&mut self, request: RadioRequest) -> Vec<RadioEvent> {
        match request {
            RadioRequest::Scan { .. } => {
                self.scans += 1;
                let mut events = heard(&self.beacon(), false);
                events.push(RadioEvent::ScanDone);
                events
            }
            RadioRequest::Tune(station) => {
                self.is_open = false;
                self.keys.clear();
                vec![RadioEvent::Tuned(station.address == OTHER)]
            }
            RadioRequest::Send(_) if self.is_silent => vec![],
            RadioRequest::Send(part) => {
                assert!(part.first && part.last);
                let answer = self.management(&Frame::read(&part.data).unwrap());
                let events = answer.map(|it| heard(&it, false)).unwrap_or_default();
                let mut all = events;
                if let Some(handshake) = &self.handshake
                    && part.data[0] == ASSOCIATION_REQUEST << 4
                {
                    all.extend(eapol(&handshake.first(1)));
                }
                all
            }
            RadioRequest::Eapol(part) => {
                let other = self.handshake.as_ref().unwrap();
                let is_second = self.keys.is_empty() && !self.is_open;
                match other.accepts(&part.data) && is_second && part.data.len() > 99 {
                    true => eapol(&other.third(2)),
                    false => vec![],
                }
            }
            RadioRequest::Key(key) => {
                self.keys.push(key.kind);
                vec![]
            }
            RadioRequest::Open => {
                self.is_open = true;
                vec![]
            }
            RadioRequest::Leave => {
                self.left += 1;
                vec![]
            }
            RadioRequest::Associated { number } => {
                assert_eq!(number, 5);
                vec![]
            }
        }
    }

    fn management(&mut self, frame: &Frame) -> Option<Vec<u8>> {
        assert_eq!((frame.from, frame.to), (OWN, OTHER));
        let body = frame.body;
        let kind = frame.kind;
        let answer = match kind {
            AUTHENTICATION if body[0] == 0 => vec![0, 0, 2, 0, 0, 0],
            AUTHENTICATION if body[2] == 1 => return self.commit(body),
            AUTHENTICATION => {
                let proof = self.proof.as_ref().unwrap();
                if !proof.is_right(&body[6..]) {
                    return None;
                }
                [&[3, 0, 2, 0, 0, 0][..], &proof.frame(1)].concat()
            }
            ASSOCIATION_REQUEST => {
                let login = self.login;
                self.handshake = login.map(|login| {
                    let master = match login {
                        Login::Sae => self.proof.as_ref().unwrap().key.clone(),
                        _ => key_of_password(self.password, b"Home"),
                    };
                    Other::with(login, master)
                });
                let body = [1, 0, 0, 0, 5, 0xc0];
                return Some(self.frame(ASSOCIATION_RESPONSE, OWN, &body));
            }
            _ => return None,
        };
        Some(self.frame(AUTHENTICATION, OWN, &answer))
    }

    fn commit(&mut self, body: &[u8]) -> Option<Vec<u8>> {
        assert_eq!(number(body, 4), Some(126), "with the hash");
        let content = &body[6..];
        if let Some(token) = self.token {
            let token = element(255, &[93, token, token]);
            if content[COMMIT..] != token[..] {
                let body = [&[3, 0, 1, 0, 76, 0, 19, 0][..], &token].concat();
                return Some(self.frame(AUTHENTICATION, OWN, &body));
            }
        }
        let point = point_by_hash(self.password, b"Home", [OWN, OTHER]);
        let commit = Commit::new(point, &[[8; 48], [9; 48]]).unwrap();
        self.proof = commit.receive(content.first_chunk().unwrap());
        let body = [&[3, 0, 1, 0, 126, 0][..], &commit.frame()].concat();
        self.commit = Some(commit);
        Some(self.frame(AUTHENTICATION, OWN, &body))
    }
}

fn heard(frame: &[u8], safe: bool) -> Vec<RadioEvent> {
    split_frame(frame)
        .map(|part| RadioEvent::Heard {
            channel: 6,
            signal: -50,
            safe,
            part,
        })
        .collect()
}

fn eapol(frame: &[u8]) -> Vec<RadioEvent> {
    split_frame(frame).map(RadioEvent::Eapol).collect()
}

struct Room {
    wifi: Wifi,
    air: Air,
    now: Duration,
    states: Vec<WifiState>,
    networks: Vec<WifiNetwork>,
    is_complete: bool,
    /// The passwords that go into the file with the keys.
    kept: Vec<String>,
    /// What the next start gets.
    for_restart: Vec<Option<WifiLogin>>,
}

impl Room {
    fn new(login: Option<Login>) -> Self {
        let random = |bytes: &mut [u8]| {
            bytes.fill(4);
            true
        };
        let mut room = Self {
            wifi: Wifi::new(random),
            air: Air::new(login),
            now: START,
            states: Vec::new(),
            networks: Vec::new(),
            is_complete: true,
            kept: Vec::new(),
            for_restart: Vec::new(),
        };
        room.tell(Input::Radio(RadioEvent::Card { address: OWN }));
        room
    }

    fn tell(&mut self, input: Input) {
        self.wifi.handle(input, self.now);
        self.settle();
    }

    fn settle(&mut self) {
        for _ in 0..100 {
            let outputs = self.wifi.go_on(self.now);
            if outputs.is_empty() {
                return;
            }
            for output in outputs {
                match output {
                    Output::Radio(request) => {
                        for event in self.air.answer(request) {
                            self.air.log.push(event.clone());
                            self.wifi.handle(Input::Radio(event), self.now);
                        }
                    }
                    Output::Keys(WifiKeysRequest::Keep { name, password }) => {
                        assert_eq!(name, "Home");
                        self.kept.push(password);
                    }
                    Output::Keys(WifiKeysRequest::ForRestart(login)) => {
                        self.for_restart.push(login);
                    }
                    Output::Person(WifiEvent::State { state, .. }) => self.states.push(state),
                    Output::Person(WifiEvent::Networks { networks, last }) => {
                        if self.is_complete {
                            self.networks.clear();
                        }
                        self.is_complete = last;
                        self.networks.extend(networks);
                    }
                }
            }
        }
        panic!("it never comes to rest");
    }

    fn pass(&mut self, seconds: u64) {
        let end = self.now + Duration::from_secs(seconds);
        for _ in 0..10_000 {
            match self.wifi.until().filter(|it| *it <= end) {
                Some(until) => self.now = self.now.max(until),
                None => {
                    self.now = end;
                    return;
                }
            }
            self.settle();
        }
        panic!("time stands still");
    }

    fn join(&mut self, key: WifiKey) {
        let name = "Home".into();
        self.tell(Input::Person(WifiRequest::Join { name, key }));
    }

    fn join_with(&mut self, password: &str) {
        self.join(WifiKey::Password(password.into()));
    }

    fn state(&self) -> &WifiState {
        self.states.last().unwrap()
    }

    fn is_joined(&self, safety: Safety) -> bool {
        let is_open = self.air.is_open;
        is_open && matches!(self.state(), WifiState::Joined { safety: it, .. } if *it == safety)
    }

    fn problem(&self) -> Option<WifiProblem> {
        match self.state() {
            WifiState::Failed { problem, .. } => Some(*problem),
            _ => None,
        }
    }

    fn farewell(&mut self, safe: bool) {
        let frame = self.air.frame(DEAUTHENTICATION, OWN, &[7, 0]);
        for event in heard(&frame, safe) {
            self.tell(Input::Radio(event));
        }
    }

    fn file(&mut self, password: &str) {
        self.tell(Input::Keys(WifiKeysEvent::Clear));
        self.tell(Input::Keys(WifiKeysEvent::Network {
            name: "Home".into(),
            password: password.into(),
        }));
    }
}

#[test]
fn it_joins_with_every_way() {
    use RadioKeyKind::{Group, Integrity, Pairwise};
    for (login, safety, keys) in [
        (Login::Password, Safety::Wpa2, &[Pairwise, Group][..]),
        (
            Login::PasswordSha256,
            Safety::Wpa2,
            &[Pairwise, Group, Integrity],
        ),
        (Login::Sae, Safety::Wpa3, &[Pairwise, Group, Integrity]),
    ] {
        let mut room = Room::new(Some(login));
        room.join_with(PASSWORD);
        assert!(room.is_joined(safety), "{login:?}: {:?}", room.states);
        assert_eq!(room.air.keys, keys);
        assert_eq!(room.air.scans, 1);
        let home = WifiNetwork {
            name: "Home".into(),
            signal: -50,
            safety,
            known: true,
        };
        assert_eq!(room.networks, [home]);
        room.pass(1000);
        assert!(room.is_joined(safety));
    }
}

#[test]
fn it_says_whether_devices_can_join_too() {
    let for_devices = |room: &Room| match room.state() {
        WifiState::Joined { for_devices, .. } => *for_devices,
        other => panic!("not joined: {other:?}"),
    };
    for (login, expected) in [
        (Login::Password, ForDevices::Fits),
        (Login::Sae, ForDevices::OnlyWpa3),
    ] {
        let mut room = Room::new(Some(login));
        room.join_with(PASSWORD);
        assert_eq!(for_devices(&room), expected);
        // By then, all access points are forgotten.
        room.pass(1000);
        room.air.login = Some(Login::Password);
        room.tell(Input::Person(WifiRequest::Look));
        assert_eq!(for_devices(&room), expected, "it stays");
    }

    let mut room = Room::new(Some(Login::Password));
    room.air.channel = 36;
    room.join_with(PASSWORD);
    assert_eq!(for_devices(&room), ForDevices::Unheard);
    let states = room.states.len();
    room.tell(Input::Person(WifiRequest::Look));
    assert_eq!(for_devices(&room), ForDevices::Unheard);
    // The same router at 2.4 GHz, heard late.
    let low = room.air.beacon_at(1, [9; 6]);
    for event in heard(&low, false) {
        room.tell(Input::Radio(event));
    }
    room.tell(Input::Person(WifiRequest::Look));
    assert_eq!(for_devices(&room), ForDevices::Fits);
    assert!(room.states.len() > states, "the chat hears it");
    room.pass(1000);
    room.tell(Input::Person(WifiRequest::Look));
    assert_eq!(for_devices(&room), ForDevices::Fits);
}

#[test]
fn an_open_network_needs_a_clear_yes() {
    let mut room = Room::new(None);
    room.join_with(PASSWORD);
    assert_eq!(room.problem(), Some(WifiProblem::Unsafe));
    room.join(WifiKey::Known);
    assert_eq!(room.problem(), Some(WifiProblem::WrongPassword));
    room.join(WifiKey::Nothing);
    assert!(room.is_joined(Safety::Open));
    assert!(room.air.keys.is_empty());

    let mut room = Room::new(Some(Login::Sae));
    room.join(WifiKey::Nothing);
    assert_eq!(room.problem(), Some(WifiProblem::Unsafe));
}

#[test]
fn a_busy_access_point_gets_its_token_back() {
    let mut room = Room::new(Some(Login::Sae));
    room.air.token = Some(9);
    room.join_with(PASSWORD);
    assert!(room.is_joined(Safety::Wpa3));
}

#[test]
fn a_wrong_password_is_named() {
    for login in [Login::Password, Login::Sae] {
        let mut room = Room::new(Some(login));
        room.join_with("wrong horse");
        room.pass(40);
        assert_eq!(room.problem(), Some(WifiProblem::WrongPassword));
        assert!(!room.air.is_open);
        let scans = room.air.scans;
        room.pass(1000);
        assert_eq!(room.air.scans, scans, "it does not try by itself");
        room.join_with(PASSWORD);
        assert!(room.air.is_open);
    }
    let mut room = Room::new(Some(Login::Password));
    room.join_with("short");
    assert_eq!(room.problem(), Some(WifiProblem::WrongPassword));
    let told = room.states.len();
    room.join_with("small");
    assert!(room.states.len() > told, "the person waits for an answer");
    assert_eq!(room.problem(), Some(WifiProblem::WrongPassword));
}

#[test]
fn silence_ends() {
    let mut room = Room::new(Some(Login::Sae));
    room.air.is_silent = true;
    room.join_with(PASSWORD);
    assert_eq!(*room.state(), WifiState::Joining("Home".into()));
    room.pass(60);
    assert_eq!(room.problem(), Some(WifiProblem::NoAnswer));
    let name = "Other".into();
    let key = WifiKey::Nothing;
    room.tell(Input::Person(WifiRequest::Join { name, key }));
    assert_eq!(room.problem(), Some(WifiProblem::NotFound));
}

#[test]
fn a_lost_network_comes_back_by_itself() {
    let mut room = Room::new(Some(Login::Password));
    room.join_with(PASSWORD);
    room.pass(60);
    room.tell(Input::Radio(RadioEvent::Lost));
    assert!(room.is_joined(Safety::Wpa2));
    assert!(room.states.contains(&WifiState::Joining("Home".into())));

    room.farewell(false);
    assert_eq!(*room.state(), WifiState::Idle, "too soon after the last");
    room.pass(31);
    assert!(room.is_joined(Safety::Wpa2));

    room.tell(Input::Person(WifiRequest::Leave));
    room.pass(1000);
    assert_eq!(*room.state(), WifiState::Idle, "the person left");
    room.join(WifiKey::Known);
    assert!(room.is_joined(Safety::Wpa2));
}

#[test]
fn a_false_farewell_changes_nothing() {
    let mut room = Room::new(Some(Login::Sae));
    room.join_with(PASSWORD);
    room.pass(60);
    let states = room.states.len();
    room.farewell(false);
    let answer = [8, 1, 4, 4];
    for safe in [false, true] {
        let answer = room.air.frame(frames::ACTION, OWN, &answer);
        for event in heard(&answer, safe) {
            room.tell(Input::Radio(event));
        }
        assert_eq!(room.wifi.until().is_none(), safe);
    }
    room.pass(10);
    assert_eq!(room.states.len(), states);

    room.farewell(false);
    room.pass(2);
    assert!(room.states.len() > states, "the question had no answer");
}

#[test]
fn nobody_can_take_wpa3_away() {
    let mut room = Room::new(Some(Login::Sae));
    room.join_with(PASSWORD);
    room.pass(60);
    room.air.login = Some(Login::Password);
    room.tell(Input::Radio(RadioEvent::Lost));
    room.pass(200);
    assert!(!room.is_joined(Safety::Wpa2));
    room.join(WifiKey::Known);
    assert_eq!(room.problem(), Some(WifiProblem::Unsafe));
}

#[test]
fn the_file_with_the_keys_is_enough() {
    let mut room = Room::new(Some(Login::Sae));
    room.file(PASSWORD);
    assert!(room.is_joined(Safety::Wpa3), "{:?}", room.states);
    room.tell(Input::Keys(WifiKeysEvent::Clear));
    assert!(room.is_joined(Safety::Wpa3), "locking does not disconnect");
    assert!(!room.networks[0].known);

    let mut room = Room::new(Some(Login::Sae));
    room.file("wrong horse");
    room.pass(1000);
    assert_eq!(room.problem(), Some(WifiProblem::WrongPassword));
    let scans = room.air.scans;
    room.file(PASSWORD);
    assert!(room.is_joined(Safety::Wpa3));
    assert!(scans < 5, "it does not go on with a wrong password");
}

#[test]
fn a_typed_password_goes_into_the_file() {
    let mut room = Room::new(Some(Login::Password));
    room.join_with("wrong horse");
    assert!(room.kept.is_empty(), "only one that works");
    room.join_with(PASSWORD);
    assert_eq!(room.kept, [PASSWORD]);
    room.tell(Input::Keys(WifiKeysEvent::Clear));
    assert!(room.networks[0].known, "the file does not have it yet");
    room.tell(Input::KeysConnected);
    assert_eq!(room.kept, [PASSWORD; 2], "another cell knows none");

    room.file(PASSWORD);
    room.tell(Input::KeysConnected);
    room.join_with(PASSWORD);
    room.join(WifiKey::Known);
    assert_eq!(room.kept, [PASSWORD; 2], "the file has it");
    room.tell(Input::Keys(WifiKeysEvent::Clear));
    assert!(!room.networks[0].known);
}

#[test]
fn a_restart_from_far_away_keeps_the_network_in_use() {
    let asked = |room: &mut Room| {
        room.tell(Input::BeforeRestart);
        let mut all = core::mem::take(&mut room.for_restart);
        assert_eq!(all.len(), 1, "it always answers, and once");
        all.pop().unwrap()
    };
    let home = Some(WifiLogin {
        name: "Home".into(),
        password: PASSWORD.into(),
    });
    let mut room = Room::new(Some(Login::Password));
    assert_eq!(asked(&mut room), None);
    room.join_with("wrong horse");
    assert_eq!(asked(&mut room), None, "it opened nothing");
    room.join_with(PASSWORD);
    assert_eq!(asked(&mut room), home, "also without a file");
    assert!(room.is_joined(Safety::Wpa2), "and nothing ends");

    let mut room = Room::new(Some(Login::Sae));
    room.file(PASSWORD);
    room.tell(Input::Keys(WifiKeysEvent::Clear));
    assert_eq!(asked(&mut room), home, "the file is closed again");
    // It is lost for a moment, just when somebody restarts the PC.
    room.farewell(true);
    assert_eq!(asked(&mut room), home);
    room.tell(Input::RadioLost);
    assert_eq!(asked(&mut room), home);

    room.tell(Input::Person(WifiRequest::Leave));
    assert_eq!(asked(&mut room), None, "the person left");
    let mut room = Room::new(None);
    room.join(WifiKey::Nothing);
    assert!(room.is_joined(Safety::Open));
    assert_eq!(asked(&mut room), None);
}

#[test]
fn a_typed_password_wins_over_the_file() {
    let mut room = Room::new(Some(Login::Password));
    room.join_with(PASSWORD);
    room.file("old horse");
    room.tell(Input::KeysConnected);
    assert_eq!(room.kept, [PASSWORD; 2]);
    room.farewell(false);
    room.pass(100);
    assert!(room.is_joined(Safety::Wpa2));
    assert_eq!(room.kept, [PASSWORD; 2], "nobody typed it again");
}

#[test]
fn an_open_network_has_nothing_to_keep() {
    let mut room = Room::new(None);
    room.join(WifiKey::Nothing);
    room.tell(Input::KeysConnected);
    assert!(room.is_joined(Safety::Open) && room.kept.is_empty());
}

#[test]
fn the_card_may_come_and_go() {
    let mut room = Room::new(Some(Login::Password));
    room.join_with(PASSWORD);
    room.tell(Input::RadioLost);
    assert_eq!(*room.state(), WifiState::NoCard);
    assert!(room.networks.is_empty() && room.wifi.until().is_none());
    room.tell(Input::Person(WifiRequest::Look));
    room.join(WifiKey::Known);
    assert_eq!(*room.state(), WifiState::NoCard);
    room.tell(Input::Radio(RadioEvent::Card { address: OWN }));
    assert!(room.is_joined(Safety::Wpa2), "it knows the network");
    room.tell(Input::Radio(RadioEvent::Fault("too hot".into())));
    let broken = WifiState::Broken("too hot".into());
    assert_eq!(*room.state(), broken);
    room.tell(Input::RadioLost);
    assert_eq!(*room.state(), broken, "the reason stays");
    room.tell(Input::Radio(RadioEvent::Card { address: OWN }));
    assert!(room.is_joined(Safety::Wpa2));
}

#[test]
fn nothing_is_sent_before_it_is_wanted() {
    let mut room = Room::new(Some(Login::Password));
    room.pass(1000);
    assert_eq!((room.air.scans, room.air.left), (0, 0));
    room.tell(Input::Person(WifiRequest::Look));
    assert_eq!(room.air.scans, 1);
    assert_eq!(*room.state(), WifiState::Idle);
    assert_eq!(room.networks.len(), 1);
}

/// Simple, and always the same.
fn dice(state: &mut u32) -> usize {
    *state = state.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
    (*state >> 8) as usize
}

fn change(part: &mut evolos_protocol::FramePart, state: &mut u32) {
    let data = &mut part.data;
    match dice(state) % 4 {
        0 => data.truncate(dice(state) % (data.len() + 1)),
        1 => data.extend((0..dice(state) % 40).map(|_| 0xff)),
        _ if data.is_empty() => {}
        _ => {
            for _ in 0..=dice(state) % 3 {
                let at = dice(state) % data.len();
                data[at] = dice(state) as u8;
            }
        }
    }
    part.first ^= dice(state).is_multiple_of(50);
    part.last ^= dice(state).is_multiple_of(50);
}

#[test]
fn it_survives_whatever_is_in_the_air() {
    let mut state = 1;
    for login in [None, Some(Login::Password), Some(Login::Sae)] {
        let mut room = Room::new(login);
        match login {
            None => room.join(WifiKey::Nothing),
            Some(_) => room.join_with(PASSWORD),
        }
        let real = core::mem::take(&mut room.air.log);
        for _ in 0..400 {
            let mut event = real[dice(&mut state) % real.len()].clone();
            if let RadioEvent::Heard { part, .. } | RadioEvent::Eapol(part) = &mut event {
                change(part, &mut state);
            }
            room.tell(Input::Radio(event));
            room.air.log.clear();
            room.now += Duration::from_millis(100);
        }
        room.farewell(true);
        room.pass(100);
        room.join(match login {
            None => WifiKey::Nothing,
            Some(_) => WifiKey::Password(PASSWORD.into()),
        });
        room.pass(60);
        assert!(room.air.is_open, "{login:?}: {:?}", room.state());
    }
}
