//! What two managers say to each other, and how it becomes bytes.

use alloc::{vec, vec::Vec};
use evolos_device::PublicKey;
use evolos_protocol::{ChangeProblem, MAX_TEXT};
use evolos_saved::DEVICES;
use evolos_secure::{Connection, EXTRA};
use serde::{Deserialize, Serialize};

use crate::unit::Version;

/// A message has to fit into one of the network cell.
pub const MAX_FRAME: usize = MAX_TEXT - 2;
/// Bytes of the list in one message.
pub const PART: usize = 700;
/// After so many parts, the sender waits. The network cell keeps only a few of
/// them for a slow network.
pub const WINDOW: usize = 64;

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
        let plain = postcard::to_allocvec(talk).expect("a message can always be written");
        let mut sent = vec![0; plain.len() + EXTRA];
        frame(self.connection.write(&plain, &mut sent).unwrap_or(&[]))
    }

    pub fn read(&mut self, message: &[u8]) -> Option<Talk> {
        let mut plain = vec![0; message.len()];
        let plain = self.connection.read(message, &mut plain).ok()?;
        match postcard::take_from_bytes(plain) {
            Ok((talk, [])) => Some(talk),
            _ => None,
        }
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
    pub fn new(size: u32) -> Option<Arriving> {
        let size = usize::try_from(size).ok()?;
        (1..=DEVICES.most).contains(&size).then_some(Arriving {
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
