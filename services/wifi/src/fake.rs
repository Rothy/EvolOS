//! An access point that exists only in memory, and the card between it and this PC. With
//! the feature `fake`, tests of other parts can use it.

use alloc::{vec, vec::Vec};
use evolos_protocol::{RadioEvent, RadioKeyKind, RadioRequest, split_frame};

use crate::crypto::key_of_password;
use crate::frames::{
    self, ASSOCIATION_REQUEST, ASSOCIATION_RESPONSE, AUTHENTICATION, Address, BEACON, CHANNEL,
    Frame, NAME, RATES, element, number,
};
use crate::handshake::fake::{Other, way};
use crate::sae::{COMMIT, Commit, Proof, point_by_hash};

pub use crate::handshake::fake::{OTHER, OWN};
pub use crate::safety::Login;

/// It answers like a real one.
pub struct Air {
    name: &'static str,
    pub login: Option<Login>,
    pub channel: u8,
    pub password: &'static str,
    /// Wants to see this again before it calculates.
    pub token: Option<u8>,
    commit: Option<Commit>,
    proof: Option<Proof>,
    handshake: Option<Other>,
    /// It is there, but says nothing.
    pub is_silent: bool,
    pub keys: Vec<RadioKeyKind>,
    pub is_open: bool,
    pub scans: usize,
    pub left: usize,
    pub log: Vec<RadioEvent>,
}

impl Air {
    pub fn new(name: &'static str, password: &'static str, login: Option<Login>) -> Self {
        Self {
            name,
            login,
            channel: 6,
            password,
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

    pub fn beacon_at(&self, channel: u8, address: Address) -> Vec<u8> {
        let mut body = vec![0; 8];
        body.extend([100, 0, if self.login.is_some() { 0x11 } else { 1 }, 0]);
        body.extend(element(NAME, self.name.as_bytes()));
        body.extend(element(RATES, &[0x82, 0x84, 0x8b, 0x96, 12, 24, 48, 108]));
        body.extend(element(CHANNEL, &[channel]));
        body.extend(self.login.map(|it| way(it).elements()).unwrap_or_default());
        let mut frame = frames::write(BEACON, address, address, false, &body);
        frame[4..10].copy_from_slice(&frames::EVERYBODY);
        frame
    }

    pub fn frame(&self, kind: u8, to: Address, body: &[u8]) -> Vec<u8> {
        let mut frame = frames::write(kind, OTHER, OTHER, false, body);
        frame[4..10].copy_from_slice(&to);
        frame
    }

    pub fn answer(&mut self, request: RadioRequest) -> Vec<RadioEvent> {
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
                let other = self.handshake.as_mut().unwrap();
                let is_second =
                    self.keys.is_empty() && !self.is_open && part.data.len() > 99;
                if is_second {
                    other.hear(&part.data);
                }
                match other.accepts(&part.data) && is_second {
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
                        _ => key_of_password(self.password, self.name.as_bytes()),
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
        let point = point_by_hash(self.password, self.name.as_bytes(), [OWN, OTHER]);
        let commit = Commit::new(point, &[[8; 48], [9; 48]]).unwrap();
        self.proof = commit.receive(content.first_chunk().unwrap());
        let body = [&[3, 0, 1, 0, 126, 0][..], &commit.frame()].concat();
        self.commit = Some(commit);
        Some(self.frame(AUTHENTICATION, OWN, &body))
    }
}

pub fn heard(frame: &[u8], safe: bool) -> Vec<RadioEvent> {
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
