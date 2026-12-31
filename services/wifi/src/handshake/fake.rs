//! The other side of the handshake, for tests.

use super::*;
use crate::crypto::wrap;
use crate::frames::element;

pub const OWN: Address = [2; 6];
pub const OTHER: Address = [3; 6];

pub fn way(login: Login) -> Way {
    Way {
        login: Some(login),
        safe_farewells: login != Login::Password,
        by_hash: login == Login::Sae,
    }
}

pub fn handshake_with(login: Login, master: Key) -> Handshake {
    let random = |bytes: &mut [u8]| {
        bytes.fill(4);
        true
    };
    let way = way(login);
    let offered = proven_elements(&way.elements());
    Handshake::new(master, login, way, [OWN, OTHER], offered, random)
}

/// What an access point sends. It uses the same code, turned around.
pub struct Other(Handshake, pub(super) Keys);

impl Other {
    pub fn with(login: Login, master: Key) -> Self {
        let other = handshake_with(login, master);
        let keys = other.derive(&[4; 32], &[5; 32]);
        Self(other, keys)
    }

    pub fn first(&self, counter: u64) -> Vec<u8> {
        let info = PAIRWISE | ACK | self.0.kind_of_proof();
        let mut frame = self.0.write(&self.1, info, counter, &[5; 32], &[]);
        frame[81..97].fill(0);
        frame
    }

    pub fn with_keys(&self, info: u16, counter: u64, elements: &[u8], group: u8) -> Vec<u8> {
        let mut data = elements.to_vec();
        let key = [&GROUP_KEY[..], &[1, 0], &[group; 16]].concat();
        data.extend(element(VENDOR, &key));
        let key = [&INTEGRITY_KEY[..], &[4, 0], &[9; 6], &[group + 1; 16]].concat();
        data.extend(element(VENDOR, &key));
        data.push(VENDOR);
        data.resize(data.len().next_multiple_of(8), 0);
        let data = wrap(&self.1.wrap, &data);
        let info = info | ACK | MIC | SECURE | ENCRYPTED | self.0.kind_of_proof();
        self.0.write(&self.1, info, counter, &[5; 32], &data)
    }

    pub fn third(&self, counter: u64) -> Vec<u8> {
        let elements = self.0.way.elements();
        self.with_keys(PAIRWISE | INSTALL, counter, &elements, 6)
    }

    /// The answer to the first message brings the number of the PC, which is another one
    /// each time. The keys come out of both numbers.
    pub fn hear(&mut self, second: &[u8]) {
        let message = Message::read(second).unwrap();
        self.1 = self.0.derive(&message.nonce, &[5; 32]);
    }

    pub fn accepts(&self, answer: &[u8]) -> bool {
        let message = Message::read(answer).unwrap();
        let [before, after] = message.around;
        self.0.proof(&self.1, &[before, &[0; 16], after]) == message.proof
    }
}
