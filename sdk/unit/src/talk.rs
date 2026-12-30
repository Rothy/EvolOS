//! What two managers say to each other, and how it becomes bytes.

use alloc::{vec, vec::Vec};
use evolos_device::PublicKey;
use evolos_protocol::{ChangeProblem, MAX_TEXT};
use evolos_secure::{Connection, EXTRA};
use serde::{Deserialize, Serialize};

use crate::{follower::PartName, unit::Version};

/// A message has to fit into one of the network cell.
pub const MAX_FRAME: usize = MAX_TEXT - 2;
/// Bytes of the list in one message.
pub const PART: usize = 700;
/// After so many parts, the sender waits. The network cell keeps only a few of
/// them for a slow network.
pub const WINDOW: usize = 64;
/// Most bytes in a [`Talk::Message`]. With what is around them, they fit into
/// [`MAX_FRAME`].
pub const MOST_MESSAGE: usize = 770;

/// No unit has this version. A passive manager says it once on each line, in a
/// [`Talk::Have`] right before its first real one, and means that it knows such
/// parts as [`crate::Follower`]. An older active manager only takes it for a list
/// that is not the newest.
pub const KNOWS_PARTS: Version = Version {
    number: 0,
    counter: 0,
    stamp: 1,
};

/// New ones only at the end.
#[derive(Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Talk {
    /// The person at the EvolOS that wants to join has compared the digits.
    Agreed,
    /// What the passive manager has, again and again.
    Have {
        version: Option<Version>,
        cannot_save: bool,
    },
    /// The passive manager has the newest list.
    Newest,
    /// The whole list follows, with this many bytes.
    List(u32),
    Part(Vec<u8>),
    /// The passive manager is ready for more parts.
    More,
    /// The passive manager leaves the unit.
    Leave,
    /// So many devices accept the passive manager.
    Known(Option<u16>),
    /// A person at the passive manager wants it to become the active one.
    AskLead,
    /// That is not possible now.
    NotNow(ChangeProblem),
    /// The passive manager is the active one from now on, if it has exactly this
    /// list.
    Lead(Version),
    /// It is, and this is its number.
    Leads(u32),
    /// A [`crate::Follower`] follows in `Part`s, with this many bytes. Only from the
    /// active manager, and only to one that said [`KNOWS_PARTS`].
    Copy(PartName, u32),
    /// From one EvolOS to the other for a part. This library does not look into
    /// it.
    Message(PartName, Vec<u8>),
}

/// What a message turned out to be.
#[derive(Debug, PartialEq, Eq)]
pub enum Heard {
    Talk(Talk),
    /// It comes from the other side, but only a newer EvolOS understands it.
    Unknown,
    /// Changed, repeated or lost on its way. Nothing after it can be read.
    Broken,
}

/// Two bytes with the length come first.
pub fn frame(message: &[u8]) -> Vec<u8> {
    [&(message.len() as u16).to_be_bytes(), message].concat()
}

pub struct TooLong;

/// Takes the next message, if all of it is there.
pub fn take_frame(received: &mut Vec<u8>) -> Result<Option<Vec<u8>>, TooLong> {
    let Some((length, rest)) = received.split_first_chunk::<2>() else {
        return Ok(None);
    };
    let length = usize::from(u16::from_be_bytes(*length));
    if length > MAX_FRAME {
        return Err(TooLong);
    }
    let message = rest.get(..length).map(Vec::from);
    if message.is_some() {
        received.drain(..2 + length);
    }
    Ok(message)
}

/// The connection to a manager that has proved who it is, or whose digits are
/// still being compared.
pub struct Secured {
    connection: Connection,
    pub other: PublicKey,
}

impl Secured {
    pub fn new(connection: Connection, other: PublicKey) -> Secured {
        Secured { connection, other }
    }

    /// Returns the bytes for the network. After an error, the other side cannot
    /// read them and ends the connection.
    pub fn write(&mut self, talk: &Talk) -> Vec<u8> {
        self.encrypt(&postcard::to_allocvec(talk).expect("a message can always be written"))
    }

    /// Also what is no [`Talk`]: a direct call, and in a test what this EvolOS does not
    /// know.
    pub(crate) fn encrypt(&mut self, plain: &[u8]) -> Vec<u8> {
        let mut sent = vec![0; plain.len() + EXTRA];
        frame(self.connection.write(plain, &mut sent).unwrap_or(&[]))
    }

    pub fn read(&mut self, message: &[u8]) -> Heard {
        match self.decrypt(message) {
            Some(plain) => match postcard::take_from_bytes(&plain) {
                Ok((talk, [])) => Heard::Talk(talk),
                _ => Heard::Unknown,
            },
            None => Heard::Broken,
        }
    }

    /// `None` if it was changed, repeated or lost on its way.
    pub(crate) fn decrypt(&mut self, message: &[u8]) -> Option<Vec<u8>> {
        let mut plain = vec![0; message.len()];
        let length = self.connection.read(message, &mut plain).ok()?.len();
        plain.truncate(length);
        Some(plain)
    }
}

/// A list on its way to a passive manager.
pub struct Leaving {
    list: Vec<u8>,
    at: usize,
}

impl Leaving {
    pub fn new(list: &[u8]) -> (Leaving, Talk) {
        let size = Talk::List(list.len() as u32);
        let list = list.into();
        (Leaving { list, at: 0 }, size)
    }

    /// The next parts, until the other side has to say something.
    pub fn next(&mut self) -> Vec<Talk> {
        let rest = &self.list[self.at..];
        let parts = rest.chunks(PART).take(WINDOW);
        let parts: Vec<Talk> = parts.map(|part| Talk::Part(part.into())).collect();
        self.at = self.list.len().min(self.at + WINDOW * PART);
        parts
    }

    pub fn is_sent(&self) -> bool {
        self.at == self.list.len()
    }
}

/// A list on its way from the active manager.
pub struct Arriving {
    list: Vec<u8>,
    size: usize,
    parts: usize,
}

pub enum Arrived {
    Part,
    /// The other side waits.
    Window,
    Whole(Vec<u8>),
}

impl Arriving {
    /// `None` if a list cannot be that long.
    pub fn new(size: u32, most: usize) -> Option<Arriving> {
        let size = usize::try_from(size).ok()?;
        (1..=most).contains(&size).then_some(Arriving {
            list: Vec::new(),
            size,
            parts: 0,
        })
    }

    /// `None` if this is more than the list has.
    pub fn add(&mut self, part: &[u8]) -> Option<Arrived> {
        if part.is_empty() || self.list.len() + part.len() > self.size {
            return None;
        }
        self.list.extend(part);
        self.parts += 1;
        Some(if self.list.len() == self.size {
            Arrived::Whole(core::mem::take(&mut self.list))
        } else if self.parts.is_multiple_of(WINDOW) {
            Arrived::Window
        } else {
            Arrived::Part
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use evolos_secure::{Call, Identity, accept};

    fn random(bytes: &mut [u8]) -> bool {
        getrandom::fill(bytes).is_ok()
    }

    /// Both ends of one line.
    fn line() -> (Secured, Secured) {
        let [one, other] = [(); 2].map(|()| Identity::new(random).ok().unwrap());
        let (call, first) = Call::new(&one, other.public(), random).ok().unwrap();
        let accepted = accept(&other, &first, random, |_| true);
        let (there, _, second) = accepted.ok().unwrap();
        let here = call.answered(&second).ok().unwrap();
        (
            Secured::new(here, PublicKey(*other.public())),
            Secured::new(there, PublicKey(*one.public())),
        )
    }

    /// Two EvolOS with different versions talk to each other.
    #[test]
    fn the_bytes_stay_as_they_are() {
        let version = Version {
            number: 5,
            counter: 3,
            stamp: 9,
        };
        let have = |version| Talk::Have {
            version,
            cannot_save: true,
        };
        let all: [(Talk, &[u8]); 16] = [
            (Talk::Agreed, &[0]),
            (have(Some(version)), &[1, 1, 5, 3, 9, 1]),
            (have(None), &[1, 0, 1]),
            (have(Some(KNOWS_PARTS)), &[1, 1, 0, 0, 1, 1]),
            (Talk::Newest, &[2]),
            (Talk::List(300), &[3, 0xAC, 2]),
            (Talk::Part(vec![7, 8]), &[4, 2, 7, 8]),
            (Talk::More, &[5]),
            (Talk::Leave, &[6]),
            (Talk::Known(Some(4)), &[7, 1, 4]),
            (Talk::AskLead, &[8]),
            (Talk::NotNow(ChangeProblem::NotReady), &[9, 1]),
            (Talk::Lead(version), &[10, 5, 3, 9]),
            (Talk::Leads(6), &[11, 6]),
            (Talk::Copy(PartName::Automation, 300), &[12, 0, 0xAC, 2]),
            (
                Talk::Message(PartName::Automation, vec![7, 8]),
                &[13, 0, 2, 7, 8],
            ),
        ];
        for (talk, bytes) in all {
            assert_eq!(postcard::to_allocvec(&talk).unwrap(), bytes, "{talk:?}");
        }
    }

    #[test]
    fn the_longest_messages_fit_into_a_frame() {
        let (mut here, mut there) = line();
        for talk in [
            Talk::Message(PartName::Automation, vec![0xFF; MOST_MESSAGE]),
            Talk::Part(vec![0xFF; PART]),
        ] {
            let mut sent = here.write(&talk);
            assert!(sent.len() <= 2 + MAX_FRAME);
            let message = take_frame(&mut sent).ok().unwrap().unwrap();
            assert_eq!(there.read(&message), Heard::Talk(talk));
        }
    }

    #[test]
    fn a_newer_message_is_not_a_broken_one() {
        let (mut here, mut there) = line();
        let mut send = |plain: &[u8]| {
            let mut sent = vec![0; plain.len() + EXTRA];
            Vec::from(here.connection.write(plain, &mut sent).unwrap())
        };
        // Another kind of message, another part, and one with more behind it.
        for plain in [&[99, 1, 2][..], &[13, 99, 0], &[2, 0]] {
            assert_eq!(there.read(&send(plain)), Heard::Unknown);
        }
        assert_eq!(there.read(&send(&[2])), Heard::Talk(Talk::Newest));
        let mut changed = send(&[2]);
        changed[0] ^= 1;
        assert_eq!(there.read(&changed), Heard::Broken);
    }
}
