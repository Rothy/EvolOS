use super::*;
use crate::crypto::wrap;
use crate::frames::element;
use hex_literal::hex;

/// IEEE 802.11az-2022, J.13. Its keys go on where ours end.
#[test]
fn the_keys_match_the_standard() {
    let master = hex!("def43e5567e01ca6649265f19a290eeff8bd888f6c1d9cc9d10f04bd378f3cad");
    let nonces = [
        hex!("404b012ffb43ed0fb43ea1f287c91f2506d21b4a92d74b5ea50c943350ce8671"),
        hex!("be7a1ca284347b5bd67dbd2dfdb4d99f1afae0b88ba18e008718417e4b27ef5f"),
    ];
    let own = (hex!("00904c01c107"), &nonces[0]);
    let other = (hex!("c0ffd4a8dbc1"), &nonces[1]);
    let context = [&own.0[..], &other.0, &nonces[0], &nonces[1]].concat();
    let label = "Pairwise key expansion";
    let mut all = [0; 80];
    kdf_sha256(&master, label, &context, &mut all);
    assert_eq!(all[..16], hex!("cd7b9e7555362df0b63568484a8112f5"));
    assert_eq!(all[16..32], hex!("99cad3588da0f1e63fd190191039bb4b"));
    assert_eq!(all[32..48], hex!("9e2e9377e7532e737a1bc250fe194a03"));

    kdf_sha256(&master, label, &context, &mut all[..48]);
    for (own, other) in [(own, other), (other, own)] {
        let keys = Keys::new(&Key::new(master), Login::Sae, own, other);
        assert_eq!(keys.proof[..], all[..16]);
        assert_eq!(keys.wrap[..], all[16..32]);
        assert_eq!(keys.data[..], all[32..48]);
    }
}

pub const OWN: Address = [2; 6];
pub const OTHER: Address = [3; 6];

pub fn way(login: Login) -> Way {
    Way {
        login: Some(login),
        safe_farewells: login != Login::Password,
        by_hash: login == Login::Sae,
    }
}

fn handshake(login: Login, master: u8) -> Handshake {
    handshake_with(login, Key::new([master; 32]))
}

fn handshake_with(login: Login, master: Key) -> Handshake {
    let random = |bytes: &mut [u8]| {
        bytes.fill(4);
        true
    };
    let way = way(login);
    let offered = proven_elements(&way.elements());
    Handshake::new(master, login, way, [OWN, OTHER], offered, random)
}

/// What an access point sends. It uses the same code, turned around.
pub struct Other(Handshake, Keys);

impl Other {
    fn new(login: Login) -> Self {
        Self::with(login, Key::new([1; 32]))
    }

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

    fn with_keys(&self, info: u16, counter: u64, elements: &[u8], group: u8) -> Vec<u8> {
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

    pub fn accepts(&self, answer: &[u8]) -> bool {
        let message = Message::read(answer).unwrap();
        let [before, after] = message.around;
        self.0.proof(&self.1, &[before, &[0; 16], after]) == message.proof
    }
}

const ALL: [Login; 3] = [Login::Password, Login::PasswordSha256, Login::Sae];

#[test]
fn both_sides_agree_on_the_keys() {
    for login in ALL {
        let (mut own, other) = (handshake(login, 1), Other::new(login));
        let step = own.receive(&other.first(1)).unwrap();
        assert!(own.has_answered && step.keys.is_empty());
        assert!(other.accepts(&step.answer));
        assert!(step.answer.ends_with(&own.way.elements()));

        let step = own.receive(&other.third(2)).unwrap();
        assert!(other.accepts(&step.answer));
        let kinds: Vec<_> = step.keys.iter().map(|it| it.kind).collect();
        let all = [
            RadioKeyKind::Pairwise,
            RadioKeyKind::Group,
            RadioKeyKind::Integrity,
        ];
        let count = if login == Login::Password { 2 } else { 3 };
        assert_eq!(kinds, all[..count]);
        assert_eq!(step.keys[0].key, *other.1.data);
        assert_eq!((step.keys[1].id, step.keys[1].key), (1, [6; 16]));
    }
}

/// This was the attack KRACK.
#[test]
fn a_key_goes_to_the_card_only_once() {
    let (mut own, other) = (handshake(Login::Sae, 1), Other::new(Login::Sae));
    own.receive(&other.first(1)).unwrap();
    assert_eq!(own.receive(&other.third(2)).unwrap().keys.len(), 3);
    assert_eq!(own.receive(&other.third(2)), None, "the same counter");
    let again = own.receive(&other.third(3)).unwrap();
    assert!(again.keys.is_empty() && other.accepts(&again.answer));
    let group = other.with_keys(0, 4, &[], 6);
    assert!(own.receive(&group).unwrap().keys.is_empty());
    let new = own.receive(&other.with_keys(0, 5, &[], 8)).unwrap();
    assert!(other.accepts(&new.answer));
    assert_eq!(new.keys.len(), 2);
    assert_eq!(own.receive(&other.with_keys(0, 5, &[], 10)), None);
}

#[test]
fn a_wrong_password_ends_at_the_third_message() {
    let login = Login::Password;
    let (mut own, other) = (handshake(login, 2), Other::new(login));
    let step = own.receive(&other.first(1)).unwrap();
    assert!(!other.accepts(&step.answer));
    assert_eq!(own.receive(&other.third(2)), None);
}

/// Somebody could have removed WPA3 from the beacon.
#[test]
fn the_beacon_has_to_be_true() {
    let (mut own, other) = (handshake(Login::Sae, 1), Other::new(Login::Sae));
    own.receive(&other.first(1)).unwrap();
    let weaker = way(Login::PasswordSha256).elements();
    let message = other.with_keys(PAIRWISE | INSTALL, 2, &weaker, 6);
    assert_eq!(own.receive(&message), None);
    assert!(own.receive(&other.third(2)).is_some());
}

#[test]
fn no_change_goes_unnoticed() {
    let other = Other::new(Login::Sae);
    let third = other.third(2);
    for at in 0..third.len() {
        let mut own = handshake(Login::Sae, 1);
        own.receive(&other.first(1)).unwrap();
        assert_eq!(own.receive(&third[..at]), None);
        let mut changed = third.clone();
        changed[at] ^= 0x10;
        assert_eq!(own.receive(&changed), None, "{at}");
    }
}

#[test]
fn without_random_numbers_nothing_goes_out() {
    let other = Other::new(Login::Sae);
    let mut own = handshake(Login::Sae, 1);
    own.random = |_| false;
    assert_eq!(own.receive(&other.first(1)), None);
    assert_eq!(own.receive(&other.third(2)), None);
}
