//! The handshake that gives each connection its own keys, as IEEE 802.11-2020
//! has it in 12.7.

#[cfg(any(test, feature = "fake"))]
pub mod fake;

use alloc::vec::Vec;
use evolos_protocol::{RadioKey, RadioKeyKind};
use zeroize::Zeroizing;

use crate::crypto::{Key, is_same, kdf_sha256, mic_cmac, mic_sha1, prf_sha1, unwrap};
use crate::frames::{Address, VENDOR, elements};
use crate::safety::{Login, Way, proven_elements};

/// Fills with random numbers. False if there are none.
pub type Random = fn(&mut [u8]) -> bool;

const HEADER: usize = 4;
/// Without the header and the data.
const BODY: usize = 95;
const FRAME: usize = HEADER + BODY;
const VERSION: u8 = 1;
const KEY_FRAME: u8 = 3;
const RSN_KEY: u8 = 2;

const PAIRWISE: u16 = 0x0008;
const INSTALL: u16 = 0x0040;
const ACK: u16 = 0x0080;
const MIC: u16 = 0x0100;
const SECURE: u16 = 0x0200;
const ENCRYPTED: u16 = 0x1000;
const KIND: u16 = PAIRWISE | INSTALL | ACK | MIC | SECURE | ENCRYPTED;

/// The keys inside of the third message.
const GROUP_KEY: [u8; 4] = [0x00, 0x0f, 0xac, 1];
const INTEGRITY_KEY: [u8; 4] = [0x00, 0x0f, 0xac, 9];

/// The keys that protect the handshake, and the one for the data.
#[derive(Default)]
struct Keys {
    proof: Zeroizing<[u8; 16]>,
    wrap: Zeroizing<[u8; 16]>,
    data: Zeroizing<[u8; 16]>,
}

impl Keys {
    fn new(
        master: &Key,
        login: Login,
        own: (Address, &[u8; 32]),
        other: (Address, &[u8; 32]),
    ) -> Self {
        let mut context = Vec::with_capacity(76);
        context.extend(own.0.min(other.0));
        context.extend(own.0.max(other.0));
        context.extend(own.1.min(other.1));
        context.extend(own.1.max(other.1));
        let mut all = Zeroizing::new([0; 48]);
        let label = "Pairwise key expansion";
        match login {
            Login::Password => prf_sha1(&**master, label, &context, &mut *all),
            _ => kdf_sha256(&**master, label, &context, &mut *all),
        }
        let mut keys = Self::default();
        keys.proof.copy_from_slice(&all[..16]);
        keys.wrap.copy_from_slice(&all[16..32]);
        keys.data.copy_from_slice(&all[32..]);
        keys
    }
}

/// What to do after a message.
#[derive(Debug, PartialEq, Eq)]
pub struct Step {
    /// Goes out first, still with the keys from before.
    pub answer: Vec<u8>,
    pub keys: Vec<RadioKey>,
}

pub struct Handshake {
    master: Key,
    login: Login,
    way: Way,
    own: Address,
    access_point: Address,
    /// Both elements of the beacon. The third message proves them.
    offered: [Vec<u8>; 2],
    random: Random,
    nonce: Option<[u8; 32]>,
    is_done: bool,
    /// The counter of the last message that was proven.
    counter: Option<u64>,
    keys: Option<Keys>,
    /// What the card already has. The same key never goes there twice,
    /// because its counter would begin again.
    installed: Vec<RadioKey>,
    /// The second message is out, so the access point can check the password.
    pub has_answered: bool,
}

impl Handshake {
    pub fn new(
        master: Key,
        login: Login,
        way: Way,
        [own, access_point]: [Address; 2],
        offered: [Vec<u8>; 2],
        random: Random,
    ) -> Self {
        Self {
            master,
            login,
            way,
            own,
            access_point,
            offered,
            random,
            nonce: None,
            is_done: false,
            counter: None,
            keys: None,
            installed: Vec::new(),
            has_answered: false,
        }
    }

    pub fn receive(&mut self, frame: &[u8]) -> Option<Step> {
        let message = Message::read(frame)?;
        if message.info & 7 != self.kind_of_proof()
            || self.counter.is_some_and(|it| message.counter <= it)
        {
            return None;
        }
        const FIRST: u16 = PAIRWISE | ACK;
        const THIRD: u16 = PAIRWISE | INSTALL | ACK | MIC | SECURE | ENCRYPTED;
        const GROUP: u16 = ACK | MIC | SECURE | ENCRYPTED;
        match message.info & KIND {
            FIRST => self.first(&message),
            // Some access points say that it is secure when they renew the keys.
            it if it == FIRST | SECURE => self.first(&message),
            THIRD => self.third(&message),
            GROUP => self.group(&message),
            _ => None,
        }
    }

    fn kind_of_proof(&self) -> u16 {
        match self.login {
            Login::Password => 2,
            Login::PasswordSha256 => 3,
            Login::Sae => 0,
        }
    }

    /// Nothing of the first message is proven, so nothing of it is kept.
    fn first(&mut self, message: &Message) -> Option<Step> {
        if self.nonce.is_none() || self.is_done {
            let mut nonce = [0; 32];
            (self.random)(&mut nonce).then_some(())?;
            self.nonce = Some(nonce);
            self.is_done = false;
        }
        let nonce = self.nonce?;
        let keys = self.derive(&nonce, &message.nonce);
        self.has_answered = true;
        let info = PAIRWISE | MIC | self.kind_of_proof();
        let elements = self.way.elements();
        let answer = self.write(&keys, info, message.counter, &nonce, &elements);
        Some(Step {
            answer,
            keys: Vec::new(),
        })
    }

    fn third(&mut self, message: &Message) -> Option<Step> {
        let nonce = self.nonce?;
        let keys = self.derive(&nonce, &message.nonce);
        let data = self.open(&keys, message)?;
        if proven_elements(&data) != self.offered {
            return None;
        }
        let mut new = self.group_keys(&data, message)?;
        new.insert(
            0,
            RadioKey {
                kind: RadioKeyKind::Pairwise,
                id: 0,
                key: *keys.data,
                counter: [0; 6],
            },
        );
        self.counter = Some(message.counter);
        // The nonce stays, because the message comes again if the answer is lost.
        self.is_done = true;
        let info = PAIRWISE | MIC | SECURE | self.kind_of_proof();
        let answer = self.write(&keys, info, message.counter, &[0; 32], &[]);
        self.keys = Some(keys);
        Some(Step {
            answer,
            keys: self.only_new(new),
        })
    }

    fn group(&mut self, message: &Message) -> Option<Step> {
        let keys = self.keys.take()?;
        let opened = self.open(&keys, message);
        let step = opened.and_then(|data| {
            let new = self.group_keys(&data, message)?;
            self.counter = Some(message.counter);
            let info = MIC | SECURE | self.kind_of_proof();
            let answer = self.write(&keys, info, message.counter, &[0; 32], &[]);
            Some(Step {
                answer,
                keys: self.only_new(new),
            })
        });
        self.keys = Some(keys);
        step
    }

    fn derive(&self, own: &[u8; 32], other: &[u8; 32]) -> Keys {
        let (own, other) = ((self.own, own), (self.access_point, other));
        Keys::new(&self.master, self.login, own, other)
    }

    fn proof(&self, keys: &Keys, parts: &[&[u8]]) -> [u8; 16] {
        match self.login {
            Login::Password => mic_sha1(&keys.proof, parts),
            _ => mic_cmac(&keys.proof, parts),
        }
    }

    /// The data, if the message comes from somebody who knows the password.
    fn open(&self, keys: &Keys, message: &Message) -> Option<Zeroizing<Vec<u8>>> {
        let [before, after] = message.around;
        let proof = self.proof(keys, &[before, &[0; 16], after]);
        is_same(&proof, message.proof).then_some(())?;
        unwrap(&keys.wrap, message.data)
    }

    fn group_keys(&self, data: &[u8], message: &Message) -> Option<Vec<RadioKey>> {
        let inside = |kind: [u8; 4]| {
            elements(data)
                .filter(|(id, _)| *id == VENDOR)
                .find_map(move |(_, content)| content.strip_prefix(&kind))
        };
        let group: &[u8; 18] = inside(GROUP_KEY)?.try_into().ok()?;
        let mut keys = Vec::from([RadioKey {
            kind: RadioKeyKind::Group,
            id: group[0] & 3,
            key: group[2..].try_into().expect("16 bytes"),
            counter: message.received,
        }]);
        if self.way.safe_farewells {
            let integrity: &[u8; 24] = inside(INTEGRITY_KEY)?.try_into().ok()?;
            let id = u16::from_le_bytes([integrity[0], integrity[1]]);
            keys.push(RadioKey {
                kind: RadioKeyKind::Integrity,
                id: u8::try_from(id).ok().filter(|id| matches!(id, 4 | 5))?,
                key: integrity[8..].try_into().expect("16 bytes"),
                counter: integrity[2..8].try_into().expect("6 bytes"),
            });
        }
        Some(keys)
    }

    fn only_new(&mut self, mut keys: Vec<RadioKey>) -> Vec<RadioKey> {
        keys.retain(|new| {
            let has = |it: &RadioKey| it.kind == new.kind && it.key == new.key;
            !self.installed.iter().any(has)
        });
        for new in &keys {
            self.installed
                .retain(|it| (it.kind, it.id) != (new.kind, new.id));
            self.installed.push(new.clone());
        }
        keys
    }

    fn write(
        &self,
        keys: &Keys,
        info: u16,
        counter: u64,
        nonce: &[u8; 32],
        data: &[u8],
    ) -> Vec<u8> {
        let mut frame = Vec::from([VERSION, KEY_FRAME]);
        frame.extend(((BODY + data.len()) as u16).to_be_bytes());
        frame.push(RSN_KEY);
        frame.extend(info.to_be_bytes());
        frame.extend([0; 2]);
        frame.extend(counter.to_be_bytes());
        frame.extend(nonce);
        frame.extend([0; 32]);
        let proof = frame.len();
        frame.extend([0; 16]);
        frame.extend((data.len() as u16).to_be_bytes());
        frame.extend(data);
        let value = self.proof(keys, &[&frame]);
        frame[proof..proof + 16].copy_from_slice(&value);
        frame
    }
}

struct Message<'a> {
    info: u16,
    counter: u64,
    nonce: [u8; 32],
    /// The last number that was used with the group key.
    received: [u8; 6],
    proof: &'a [u8],
    /// What the proof covers, without the proof.
    around: [&'a [u8]; 2],
    data: &'a [u8],
}

impl<'a> Message<'a> {
    fn read(frame: &'a [u8]) -> Option<Self> {
        let head = frame.first_chunk::<FRAME>()?;
        let length = usize::from(u16::from_be_bytes([head[2], head[3]]));
        let frame = frame.get(..HEADER + length)?;
        let data = frame.get(FRAME..)?;
        if head[1] != KEY_FRAME
            || head[4] != RSN_KEY
            || data.len() != usize::from(u16::from_be_bytes([head[97], head[98]]))
        {
            return None;
        }
        Some(Self {
            info: u16::from_be_bytes([head[5], head[6]]),
            counter: u64::from_be_bytes(head[9..17].try_into().expect("8 bytes")),
            nonce: head[17..49].try_into().expect("32 bytes"),
            received: head[65..71].try_into().expect("6 bytes"),
            proof: &frame[81..97],
            around: [&frame[..81], &frame[97..]],
            data,
        })
    }
}

#[cfg(test)]
mod tests;
