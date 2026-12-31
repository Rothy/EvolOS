//! What a manager and any other computer of the unit say to each other in a
//! direct call. It carries one question and its answer, never the list of the
//! devices, and it never becomes a line of the unit:
//! docs/adr/0073-operate-another-evolos.md

use alloc::{string::String, vec::Vec};
use core::net::SocketAddr;
use evolos_device::PublicKey;
use evolos_protocol::{PcOrder, RemoteChoice, RemoteEnd, RemoteRefusal, RemoteSecret, What};
use serde::{Deserialize, Serialize};

use crate::unit::Version;

/// What this EvolOS can do for managers: 1 is its state and orders, and with
/// `LEVEL_OF_SCREEN` it also shows its screen. Of two computers, the lower one counts.
pub const LEVEL: u8 = evolos_protocol::LEVEL_OF_HANDS;

/// The question of a manager. Between versions, so new ones only at the end.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Call {
    /// How are you? The answer is always an [`Answer::Here`].
    Look,
    /// The answer is [`Answer::Done`] or [`Answer::Refused`], perhaps with
    /// [`Answer::Asks`] before it.
    Order(PcOrder),
    /// A session. The answer is [`Answer::Yes`] or [`Answer::Refused`], perhaps with
    /// [`Answer::Asks`] before it. After a yes, both sides hand this connection on to
    /// the small cell of the session, and the one that called speaks first.
    Open {
        what: What,
        /// The keyboard layout of the caller, at most `MAX_LAYOUT` bytes, see
        /// `sdk/protocol`. Content of a stranger.
        layout: String,
        /// For this session only.
        secret: RemoteSecret,
        /// Take over from whoever is there, and close what that computer itself looks
        /// at. A manager always takes over from itself.
        instead: bool,
    },
    /// How did the last session of the caller end there? Asked once, after a
    /// connection that ended without a goodbye. The answer is [`Answer::Ended`].
    Why,
}

/// New ones only at the end, as in [`Call`].
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Answer {
    Here {
        /// Its [`LEVEL`].
        level: u8,
        /// Content of a stranger, see `version_text` in `sdk/protocol`.
        version: String,
        choice: RemoteChoice,
        /// A `PcState`, see its `write` and `read`. In bytes of its own, so that
        /// everything else can still be read if this one is newer. Empty if that
        /// computer does not know it yet.
        state: Vec<u8>,
    },
    /// A card is open there. One more answer follows.
    Asks,
    /// The connection is passed on now, see [`Call::Open`].
    Yes,
    /// It does it now.
    Done,
    Refused(RemoteRefusal),
    /// `None`: it goes on, or nobody there knows of one.
    Ended(Option<RemoteEnd>),
}

impl Answer {
    /// Whether nothing follows.
    pub fn is_last(&self) -> bool {
        *self != Answer::Asks
    }
}

/// Nobody has told yet where this computer is, so nothing was sent.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct NoPlace;

/// An EvolOS, and where others reach it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Place {
    pub key: PublicKey,
    /// Empty for the one that started the unit.
    pub name: String,
    /// At most [`MOST_PLACES`].
    pub at: Vec<SocketAddr>,
}

/// Addresses in one [`Place`].
pub const MOST_PLACES: usize = 2;

/// The managers of a unit, and where they are. Among managers, only the addresses
/// count: who belongs to the unit comes from the list alone.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Belongs {
    pub id: [u8; 16],
    pub name: String,
    pub version: Version,
    pub active: PublicKey,
    /// Also the active one. It does not know its own address, so that place is
    /// empty: who has a line to it knows where it is.
    pub managers: Vec<Place>,
}

/// In a `Talk::Message` for `PartName::Computers`. New ones only at the end.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum AboutComputers {
    /// From the active manager to all others, after each change.
    Unit(Belongs),
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{follower::PartName, talk::MOST_MESSAGE};
    use alloc::vec;
    use evolos_protocol::{
        Choice, MAX_CELL_NAME, MAX_LAYOUT, MAX_MANAGERS, MAX_UNIT_NAME, MAX_VERSION, MOST_FAILED,
        PcState, UpdateState,
    };

    const STUDY: PublicKey = PublicKey([1; 32]);

    fn bytes(it: &impl Serialize) -> Vec<u8> {
        postcard::to_allocvec(it).unwrap()
    }

    fn version(number: u32) -> Version {
        Version {
            number,
            counter: 3,
            stamp: 9,
        }
    }

    /// The button for it at the other computer looks at this.
    #[test]
    fn this_version_shows_its_screen() {
        const { assert!(LEVEL >= evolos_protocol::LEVEL_OF_SCREEN) }
    }

    /// Two EvolOS with different versions talk to each other.
    #[test]
    fn the_bytes_stay_as_they_are() {
        let secret = [9; 32];
        let open = Call::Open {
            what: What::See,
            layout: "us".into(),
            secret: RemoteSecret(secret),
            instead: true,
        };
        let opens = [&[2, 0, 2, b'u', b's'], &secret[..], &[1]].concat();
        let operate = Call::Open {
            what: What::Operate,
            layout: "de".into(),
            secret: RemoteSecret(secret),
            instead: false,
        };
        let operates = [&[2, 1, 2, b'd', b'e'], &secret[..], &[0]].concat();
        let calls: [(Call, &[u8]); 6] = [
            (Call::Look, &[0]),
            (Call::Order(PcOrder::Install), &[1, 0]),
            (Call::Order(PcOrder::Restart), &[1, 1]),
            (open, &opens),
            (operate, &operates),
            (Call::Why, &[3]),
        ];
        for (call, expected) in calls {
            assert_eq!(bytes(&call), expected, "{call:?}");
            assert_eq!(postcard::from_bytes(expected), Ok(call));
        }
        let here = Answer::Here {
            level: LEVEL,
            version: "0.8".into(),
            choice: RemoteChoice::new(Choice::Always, Choice::Ask),
            state: vec![7, 8],
        };
        let answers: [(Answer, &[u8]); 8] = [
            (here, b"\x00\x03\x030.8\x02\x01\x02\x07\x08"),
            (Answer::Asks, &[1]),
            (Answer::Yes, &[2]),
            (Answer::Done, &[3]),
            (Answer::Refused(RemoteRefusal::Never), &[4, 0]),
            (Answer::Refused(RemoteRefusal::NoAnswer), &[4, 2]),
            (Answer::Ended(None), &[5, 0]),
            (Answer::Ended(Some(RemoteEnd::Choice)), &[5, 1, 3]),
        ];
        for (answer, expected) in answers {
            assert_eq!(bytes(&answer), expected, "{answer:?}");
            assert_eq!(answer.is_last(), answer != Answer::Asks);
            assert_eq!(postcard::from_bytes(expected), Ok(answer));
        }
    }

    #[test]
    fn the_bytes_about_the_unit_stay_as_they_are() {
        assert_eq!(bytes(&PartName::Computers), [1]);
        let place = |name: &str, at: &[&str]| Place {
            key: STUDY,
            name: name.into(),
            at: at.iter().map(|at| at.parse().unwrap()).collect(),
        };
        let about = AboutComputers::Unit(Belongs {
            id: [7; 16],
            name: "Home".into(),
            version: version(5),
            active: STUDY,
            managers: vec![
                place("", &[]),
                place("Attic", &["192.168.1.9:48631", "[fe80::2]:48631"]),
            ],
        });
        let mut expected = vec![0];
        expected.extend([7; 16]);
        expected.extend(b"\x04Home\x05\x03\x09");
        expected.extend([1; 32]);
        expected.push(2);
        expected.extend([1; 32]);
        expected.extend([0, 0]);
        expected.extend([1; 32]);
        expected.extend(b"\x05Attic\x02\x00\xC0\xA8\x01\x09\xF7\xFB\x02\x01\xFE\x80");
        expected.extend([0; 13]);
        expected.extend(b"\x02\xF7\xFB\x02");
        assert_eq!(bytes(&about), expected);
        assert_eq!(postcard::from_bytes(&expected), Ok(about));
    }

    #[test]
    fn the_longest_ones_fit_into_one_message() {
        let state = PcState {
            update: UpdateState::Loading {
                version: "9".repeat(MAX_VERSION),
                done: u64::MAX,
                bytes: u64::MAX,
                is_waiting: true,
            },
            failed: vec!["x".repeat(MAX_CELL_NAME); MOST_FAILED],
            seconds: u32::MAX,
            comes_back: true,
        };
        let here = Answer::Here {
            level: LEVEL,
            version: "9".repeat(MAX_VERSION),
            choice: RemoteChoice::new(Choice::Always, Choice::Always),
            state: state.write(),
        };
        assert_eq!(bytes(&here).len(), 277);
        let name = || "x".repeat(MAX_UNIT_NAME);
        for answer in [
            Answer::Refused(RemoteRefusal::Busy(name())),
            Answer::Refused(RemoteRefusal::Elsewhere(name())),
            Answer::Ended(Some(RemoteEnd::Replaced(name()))),
        ] {
            assert!(bytes(&answer).len() <= MOST_MESSAGE);
        }
        let open = Call::Open {
            what: What::Operate,
            layout: "x".repeat(MAX_LAYOUT),
            secret: RemoteSecret([0xFF; 32]),
            instead: true,
        };
        assert_eq!(bytes(&open).len(), 52);
        let place = Place {
            key: PublicKey([0xFF; 32]),
            name: "x".repeat(MAX_UNIT_NAME),
            at: vec!["[fe80::ffff:ffff:ffff:ffff]:48631".parse().unwrap(); MOST_PLACES],
        };
        let longest = Version {
            number: u32::MAX,
            counter: u32::MAX,
            stamp: u32::MAX,
        };
        let about = AboutComputers::Unit(Belongs {
            id: [0xFF; 16],
            name: "x".repeat(MAX_UNIT_NAME),
            version: longest,
            active: place.key,
            managers: vec![place; MAX_MANAGERS],
        });
        let length = bytes(&about).len();
        assert!(length <= MOST_MESSAGE, "{length}");
    }
}
