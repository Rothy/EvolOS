//! One try to join a network through one access point, and the connection
//! after that.

use alloc::vec::Vec;
use core::time::Duration;
use evolos_protocol::{RadioRequest, Station, WifiProblem, split_frame};
use p256::ProjectivePoint;
use zeroize::Zeroizing;

use crate::Secret;
use crate::crypto::{Key, key_of_password};
use crate::frames::{
    self, ACTION, ASSOCIATION_REQUEST, ASSOCIATION_RESPONSE, AUTHENTICATION, Address,
    DEAUTHENTICATION, DISASSOCIATION, EVERYBODY, EXTENSION, Frame, NAME, TIMEOUT, element,
    elements, number,
};
use crate::handshake::{Handshake, Random};
use crate::nearby::{AccessPoint, rate_elements};
use crate::sae::{COMMIT, Commit, Proof, point_by_hash, point_by_trying};
use crate::safety::{Login, Way};

/// The algorithms of an authentication frame.
const NO_PROOF: u16 = 0;
const SAE: u16 = 3;
/// The numbers of the answers, from table 9-50 of the standard.
const FINE: u16 = 0;
const COME_BACK: u16 = 30;
const TOKEN_NEEDED: u16 = 76;
const BY_HASH: u16 = 126;
/// In [`EXTENSION`]: the token that the access point wants to see again.
const TOKEN: u8 = 93;
const COME_BACK_TIME: u8 = 3;

const STATION: u16 = 0x0001;
const ENCRYPTED: u16 = 0x0010;
const SHORT_PREAMBLE: u16 = 0x0020;
const SHORT_SLOT: u16 = 0x0400;
/// In beacons. The card sleeps never longer.
const LISTEN: u16 = 10;
const GOODBYE: u16 = 3;

/// The category of the question whether a connection still stands.
const STILL_THERE: u8 = 8;

const TUNING: Duration = Duration::from_secs(3);
const ANSWER: Duration = Duration::from_millis(500);
/// Small access points calculate long for WPA3.
const PROOF: Duration = Duration::from_millis(1500);
const HANDSHAKE: Duration = Duration::from_secs(6);
const LONGEST_PAUSE: Duration = Duration::from_secs(5);
const REPEATS: u8 = 3;

#[derive(Debug, PartialEq, Eq)]
pub enum Outcome {
    Joined,
    Failed(WifiProblem),
    /// The connection stood and is gone.
    Lost,
}

enum Stage {
    Tuning,
    Hello,
    Commit {
        commit: Commit,
        token: Vec<u8>,
    },
    Confirm {
        proof: Proof,
        number: u16,
    },
    Associating(Key),
    /// The access point has no time yet.
    Pausing(Key),
    Handshake(Handshake),
    Joined {
        handshake: Option<Handshake>,
        /// The number of a question that the access point has to answer.
        question: Option<u16>,
    },
}

pub struct Join {
    own: Address,
    pub access_point: AccessPoint,
    pub way: Way,
    secret: Option<Secret>,
    random: Random,
    stage: Stage,
    /// Nothing while the connection stands.
    pub until: Option<Duration>,
    repeats: u8,
}

type Out = Vec<RadioRequest>;

impl Join {
    pub fn new(
        own: Address,
        (access_point, way): (AccessPoint, Way),
        secret: Option<Secret>,
        random: Random,
        now: Duration,
        out: &mut Out,
    ) -> Self {
        out.push(RadioRequest::Tune(Station {
            safe_farewells: way.safe_farewells,
            ..access_point.station.clone()
        }));
        Self {
            own,
            access_point,
            way,
            secret,
            random,
            stage: Stage::Tuning,
            until: Some(now + TUNING),
            repeats: 0,
        }
    }

    pub fn tuned(&mut self, worked: bool, now: Duration, out: &mut Out) -> Option<Outcome> {
        if !matches!(self.stage, Stage::Tuning) {
            return None;
        }
        if !worked {
            return Some(Outcome::Failed(WifiProblem::NoAnswer));
        }
        let point = match (self.way.login, &self.secret) {
            (Some(Login::Sae), Some(secret)) => Some(self.point(secret)),
            _ => None,
        };
        let stage = match point {
            Some(point) => {
                let Some(commit) = self.commit(point) else {
                    return Some(Outcome::Failed(WifiProblem::NoAnswer));
                };
                let token = Vec::new();
                Stage::Commit { commit, token }
            }
            None => Stage::Hello,
        };
        self.go_to(stage, now, out);
        None
    }

    fn point(&self, secret: &Secret) -> ProjectivePoint {
        let pair = [self.own, self.access_point.station.address];
        match self.way.by_hash {
            true => point_by_hash(secret, &self.access_point.name, pair),
            false => point_by_trying(secret, pair),
        }
    }

    fn commit(&self, point: ProjectivePoint) -> Option<Commit> {
        let mut random = Zeroizing::new([[0; 48]; 2]);
        let is_random = random.iter_mut().all(|it| (self.random)(it));
        is_random.then(|| Commit::new(point, &random)).flatten()
    }

    fn go_to(&mut self, stage: Stage, now: Duration, out: &mut Out) {
        self.stage = stage;
        self.repeats = 0;
        self.speak(now, out);
    }

    /// Says what belongs to this stage, also once more.
    fn speak(&mut self, now: Duration, out: &mut Out) {
        let time = match &mut self.stage {
            Stage::Tuning | Stage::Joined { .. } => return,
            Stage::Hello => {
                let body = authentication(NO_PROOF, 1, FINE, &[]);
                self.send(AUTHENTICATION, false, &body, out);
                ANSWER
            }
            Stage::Commit { commit, token } => {
                let mut content = commit.frame();
                let status = if self.way.by_hash { BY_HASH } else { FINE };
                match self.way.by_hash {
                    false => drop(content.splice(2..2, token.iter().copied())),
                    true if token.is_empty() => {}
                    true => content.extend(element(EXTENSION, &[&[TOKEN], &token[..]].concat())),
                }
                let body = authentication(SAE, 1, status, &content);
                self.send(AUTHENTICATION, false, &body, out);
                PROOF
            }
            Stage::Confirm { proof, number } => {
                *number += 1;
                let body = authentication(SAE, 2, FINE, &proof.frame(*number));
                self.send(AUTHENTICATION, false, &body, out);
                PROOF
            }
            Stage::Associating(_) => {
                let body = self.association();
                self.send(ASSOCIATION_REQUEST, false, &body, out);
                ANSWER
            }
            Stage::Pausing(_) => return,
            Stage::Handshake(_) => HANDSHAKE,
        };
        self.until = Some(now + time);
    }

    fn send(&self, kind: u8, safe: bool, body: &[u8], out: &mut Out) {
        let address = self.access_point.station.address;
        let frame = frames::write(kind, self.own, address, safe, body);
        out.extend(split_frame(&frame).map(RadioRequest::Send));
    }

    fn association(&self) -> Vec<u8> {
        let station = &self.access_point.station;
        let mut abilities = STATION;
        for (is_set, flag) in [
            (self.way.login.is_some(), ENCRYPTED),
            (station.short_preamble, SHORT_PREAMBLE),
            (station.short_slot, SHORT_SLOT),
        ] {
            abilities |= if is_set { flag } else { 0 };
        }
        let mut body = [abilities.to_le_bytes(), LISTEN.to_le_bytes()].concat();
        body.extend(element(NAME, &self.access_point.name));
        body.extend(rate_elements(station));
        body.extend(self.way.elements());
        body
    }

    pub fn time(&mut self, now: Duration, out: &mut Out) -> Option<Outcome> {
        if self.until.is_none_or(|until| now < until) {
            return None;
        }
        let problem = match &self.stage {
            Stage::Tuning | Stage::Hello | Stage::Commit { .. } => WifiProblem::NoAnswer,
            Stage::Associating(_) => WifiProblem::NoAnswer,
            // Whoever knows another password does not answer.
            Stage::Confirm { .. } => WifiProblem::WrongPassword,
            Stage::Handshake(it) if it.has_answered => WifiProblem::WrongPassword,
            Stage::Handshake(_) => WifiProblem::NoAnswer,
            Stage::Pausing(key) => {
                let key = key.clone();
                self.go_to(Stage::Associating(key), now, out);
                return None;
            }
            Stage::Joined { .. } => return Some(Outcome::Lost),
        };
        self.repeats += 1;
        if self.repeats >= REPEATS || matches!(self.stage, Stage::Tuning | Stage::Handshake(_)) {
            return Some(Outcome::Failed(problem));
        }
        self.speak(now, out);
        None
    }

    pub fn frame(
        &mut self,
        frame: &Frame,
        safe: bool,
        now: Duration,
        out: &mut Out,
    ) -> Option<Outcome> {
        let address = self.access_point.station.address;
        if frame.from != address || frame.access_point != address {
            return None;
        }
        if frame.to != self.own {
            let is_farewell = matches!(frame.kind, DEAUTHENTICATION | DISASSOCIATION);
            return (frame.to == EVERYBODY && is_farewell)
                .then(|| self.farewell(frame.body, safe, true, now, out))
                .flatten();
        }
        match frame.kind {
            AUTHENTICATION => self.authentication(frame.body, now, out),
            ASSOCIATION_RESPONSE => self.associated(frame.body, now, out),
            DEAUTHENTICATION | DISASSOCIATION => self.farewell(frame.body, safe, false, now, out),
            ACTION => {
                self.action(frame.body, safe, out);
                None
            }
            _ => None,
        }
    }

    fn authentication(&mut self, body: &[u8], now: Duration, out: &mut Out) -> Option<Outcome> {
        let algorithm = number(body, 0)?;
        let step = number(body, 2)?;
        let status = number(body, 4)?;
        let content = &body[6..];
        match &mut self.stage {
            Stage::Hello if (algorithm, step) == (NO_PROOF, 2) => {
                if status != FINE {
                    return Some(Outcome::Failed(WifiProblem::Refused(status)));
                }
                let key = self.master();
                self.go_to(Stage::Associating(key), now, out);
            }
            Stage::Commit { commit, token } if (algorithm, step) == (SAE, 1) => match status {
                TOKEN_NEEDED if token.is_empty() => {
                    *token = read_token(content, self.way.by_hash)?;
                    self.speak(now, out);
                }
                FINE | BY_HASH if (status == BY_HASH) == self.way.by_hash => {
                    let proof = commit.receive(content.first_chunk::<COMMIT>()?)?;
                    self.go_to(Stage::Confirm { proof, number: 0 }, now, out);
                }
                FINE | BY_HASH | TOKEN_NEEDED => {}
                _ => return Some(Outcome::Failed(WifiProblem::Refused(status))),
            },
            Stage::Confirm { proof, .. } if (algorithm, step) == (SAE, 2) => {
                if status != FINE || !proof.is_right(content) {
                    return Some(Outcome::Failed(WifiProblem::WrongPassword));
                }
                let key = proof.key.clone();
                self.go_to(Stage::Associating(key), now, out);
            }
            _ => {}
        }
        None
    }

    /// The key of the network, if it follows from the password alone.
    fn master(&self) -> Key {
        match (self.way.login, &self.secret) {
            (Some(Login::Password | Login::PasswordSha256), Some(secret)) => {
                raw_key(secret).unwrap_or_else(|| key_of_password(secret, &self.access_point.name))
            }
            _ => Key::default(),
        }
    }

    fn associated(&mut self, body: &[u8], now: Duration, out: &mut Out) -> Option<Outcome> {
        let Stage::Associating(key) = &self.stage else {
            return None;
        };
        let key = key.clone();
        match number(body, 2)? {
            FINE => {}
            COME_BACK => {
                self.until = Some(now + pause(body.get(6..)?));
                self.stage = Stage::Pausing(key);
                return None;
            }
            status => return Some(Outcome::Failed(WifiProblem::Refused(status))),
        }
        let number = number(body, 4)? & 0x3fff;
        out.push(RadioRequest::Associated { number });
        let Some(login) = self.way.login else {
            out.push(RadioRequest::Open);
            self.stay(None);
            return Some(Outcome::Joined);
        };
        let pair = [self.own, self.access_point.station.address];
        let offered = self.access_point.offered.clone();
        let handshake = Handshake::new(key, login, self.way, pair, offered, self.random);
        self.go_to(Stage::Handshake(handshake), now, out);
        None
    }

    fn stay(&mut self, handshake: Option<Handshake>) {
        self.until = None;
        self.stage = Stage::Joined {
            handshake,
            question: None,
        };
    }

    pub fn eapol(&mut self, frame: &[u8], out: &mut Out) -> Option<Outcome> {
        let (Stage::Handshake(handshake)
        | Stage::Joined {
            handshake: Some(handshake),
            ..
        }) = &mut self.stage
        else {
            return None;
        };
        let step = handshake.receive(frame)?;
        out.extend(split_frame(&step.answer).map(RadioRequest::Eapol));
        let is_new = !step.keys.is_empty();
        out.extend(step.keys.into_iter().map(RadioRequest::Key));
        match core::mem::replace(&mut self.stage, Stage::Tuning) {
            Stage::Handshake(handshake) if is_new => {
                out.push(RadioRequest::Open);
                self.stay(Some(handshake));
                Some(Outcome::Joined)
            }
            same => {
                self.stage = same;
                None
            }
        }
    }

    /// Anybody can send a farewell in the name of the access point. If the
    /// real ones are protected, the others lead only to a question.
    fn farewell(
        &mut self,
        body: &[u8],
        safe: bool,
        to_all: bool,
        now: Duration,
        out: &mut Out,
    ) -> Option<Outcome> {
        let reason = number(body, 0)?;
        match &mut self.stage {
            Stage::Tuning => None,
            Stage::Joined { .. } if safe || !self.way.safe_farewells => Some(Outcome::Lost),
            Stage::Joined { question, .. } => {
                if question.is_none() && !to_all {
                    let mut number = [0; 2];
                    (self.random)(&mut number);
                    *question = Some(u16::from_le_bytes(number));
                    self.until = Some(now + Duration::from_secs(1));
                    let question = [&[STILL_THERE, 0], &number[..]].concat();
                    self.send(ACTION, true, &question, out);
                }
                None
            }
            Stage::Handshake(it) if it.has_answered => {
                Some(Outcome::Failed(WifiProblem::WrongPassword))
            }
            _ => Some(Outcome::Failed(WifiProblem::Refused(reason))),
        }
    }

    fn action(&mut self, body: &[u8], safe: bool, out: &mut Out) {
        let &[STILL_THERE, kind, a, b, ..] = body else {
            return;
        };
        let Stage::Joined { question, .. } = &mut self.stage else {
            return;
        };
        match kind {
            0 if safe => self.send(ACTION, true, &[STILL_THERE, 1, a, b], out),
            1 if safe && *question == Some(u16::from_le_bytes([a, b])) => {
                *question = None;
                self.until = None;
            }
            _ => {}
        }
    }

    /// Says goodbye, if there was more than listening.
    pub fn leave(&mut self, out: &mut Out) {
        if let Stage::Joined { .. } | Stage::Handshake(_) = self.stage {
            let safe = self.way.safe_farewells && matches!(self.stage, Stage::Joined { .. });
            self.send(DEAUTHENTICATION, safe, &GOODBYE.to_le_bytes(), out);
        }
        out.push(RadioRequest::Leave);
    }
}

fn authentication(algorithm: u16, step: u16, status: u16, content: &[u8]) -> Vec<u8> {
    let numbers = [algorithm, step, status].map(u16::to_le_bytes).concat();
    [&numbers[..], content].concat()
}

/// The token follows the group.
fn read_token(content: &[u8], by_hash: bool) -> Option<Vec<u8>> {
    let content = content.get(2..)?;
    let token = match by_hash {
        false => content,
        true => elements(content)
            .filter(|(id, _)| *id == EXTENSION)
            .find_map(|(_, content)| content.strip_prefix(&[TOKEN]))?,
    };
    (!token.is_empty() && token.len() < 255).then(|| token.into())
}

/// How long the access point wants to have peace.
fn pause(body: &[u8]) -> Duration {
    let units = elements(body).find_map(|(id, content)| match content {
        [COME_BACK_TIME, a, b, c, d] if id == TIMEOUT => Some(u32::from_le_bytes([*a, *b, *c, *d])),
        _ => None,
    });
    Duration::from_micros(u64::from(units.unwrap_or(1000)) * 1024).min(LONGEST_PAUSE)
}

/// 64 digits are the key itself.
fn raw_key(secret: &str) -> Option<Key> {
    let digits = secret.as_bytes();
    if digits.len() != 64 {
        return None;
    }
    let mut key = Key::default();
    for (byte, pair) in key.iter_mut().zip(digits.chunks(2)) {
        let digit = |at: usize| char::from(pair[at]).to_digit(16);
        *byte = (digit(0)? * 16 + digit(1)?) as u8;
    }
    Some(key)
}

/// Whether this can be the password of a network with WPA2.
pub fn can_be_password(secret: &str) -> bool {
    let is_text = secret.bytes().all(|it| (b' '..=b'~').contains(&it));
    raw_key(secret).is_some() || (is_text && (8..=63).contains(&secret.len()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn passwords_of_wpa2_follow_a_rule() {
        assert!(can_be_password("12345678"));
        assert!(!can_be_password("1234567"));
        assert!(!can_be_password("pässwort"));
        assert!(can_be_password(&"x".repeat(63)));
        assert!(!can_be_password(&"x".repeat(64)));
        assert!(can_be_password(&"0F".repeat(32)));
        assert_eq!(*raw_key(&"0f".repeat(32)).unwrap(), [15; 32]);
    }

    #[test]
    fn no_access_point_can_make_us_wait_forever() {
        let wait = |units: u32| {
            let content = [&[COME_BACK_TIME], &units.to_le_bytes()[..]].concat();
            pause(&element(TIMEOUT, &content))
        };
        assert_eq!(wait(1000), Duration::from_millis(1024));
        assert_eq!(wait(u32::MAX), LONGEST_PAUSE);
        assert_eq!(pause(&[]), Duration::from_millis(1024));
    }

    #[test]
    fn a_token_is_found_in_both_forms() {
        assert_eq!(read_token(&[19, 0, 5, 6], false), Some(vec![5, 6]));
        let inside = [&[19, 0], &element(EXTENSION, &[TOKEN, 5, 6])[..]].concat();
        assert_eq!(read_token(&inside, true), Some(vec![5, 6]));
        assert_eq!(read_token(&[19, 0], false), None);
        assert_eq!(read_token(&[19], true), None);
    }
}
