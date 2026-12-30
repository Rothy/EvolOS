//! What both sides of a session say to each other, and how it becomes bytes. They can
//! be two versions of EvolOS.
//!
//! The one that looks speaks first. Two bytes with the length come before everything:
//! first before one [`GREETING`] from each side, then before each record, which is one
//! encrypted message in the form of postcard. A message that only a newer EvolOS knows
//! is skipped. Everything else that makes no sense ends the session.

use alloc::{vec, vec::Vec};
use core::{marker::PhantomData, mem::replace, time::Duration};
use evolos_protocol::{Hand, Missed, RemoteEnd, RemoteSecret, Scene};
use evolos_secure::{Connection, EXTRA, Error, GREETING, Greeting, Random, greeted};
use serde::{Deserialize, Serialize, de::DeserializeOwned};

/// Longest record, encrypted and without the two bytes for its length.
pub const MAX_RECORD: usize = 12_500;
/// Most bytes in [`ToLooker::Tile`].
pub const MAX_TILE: usize = 12_478;
/// Points of a tile on each side. At the right and at the lower edge of the screen, a
/// tile has only those that are there.
pub const TILE: usize = 64;
/// Most points of a screen. A larger one is not shown.
pub const MAX_WIDTH: u16 = 4096;
pub const MAX_HEIGHT: u16 = 2304;
/// After so many new bytes, the one that looks says [`ToShown::Came`].
pub const CAME: u32 = 16 << 10;
/// Whoever has said nothing for so long says `Alive`.
pub const ALIVE: Duration = Duration::from_secs(2);
/// After so long without a message, the session is over with [`RemoteEnd::Line`].
pub const SILENCE: Duration = Duration::from_secs(10);
/// Nobody reacts faster than this. So a click in the first moment of a picture is still
/// for the one before. The moment begins when the picture comes in front of the person, and
/// a newer picture does not end it. Otherwise no click would ever count while something
/// moves on that screen.
pub const SEEN: Duration = Duration::from_millis(100);
/// The same for a picture with a new scene that `asks`: a card came by itself, perhaps
/// right below the pointer. It begins with the first picture of that scene.
pub const SEEN_CARD: Duration = Duration::from_millis(500);
/// Without an answer for so long, only letters go on, and at most [`MOST_WAITING`] wait.
/// A space or a Tab right after a letter is one too. What the button does after a press that
/// did not leave stays here as well. The end of one that did leave always goes on. After a
/// click or a key that was lost, letters are lost too:
/// docs/adr/0073-operate-another-evolos.md
pub const SLOW: Duration = Duration::from_secs(1);
pub const MOST_WAITING: usize = 64;
/// As long as the button is down, its place comes again after this time, also without an
/// answer to the last one. The other side lets go if nothing comes for four times as long.
pub const HELD: Duration = Duration::from_millis(500);

/// From the computer that is shown. New ones only at the end.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum ToLooker {
    /// Comes first and once. At most [`MAX_WIDTH`] x [`MAX_HEIGHT`].
    Screen {
        width: u16,
        height: u16,
    },
    /// A part of the screen that has changed. They are counted from 0 at the upper
    /// left, line after line, and each comes at most once for a picture.
    Tile {
        place: u16,
        /// Red, green and blue of each point, line after line, packed with deflate
        /// and nothing around it. At most [`MAX_TILE`] bytes.
        data: Vec<u8>,
    },
    /// All tiles since the last one belong to this picture. Only now they may be
    /// shown. The numbers count up from 1.
    Picture {
        number: u32,
        scene: Scene,
    },
    /// Where the pointer is. It is not in the tiles.
    Pointer {
        x: u16,
        y: u16,
    },
    Alive,
    /// The end.
    Bye(RemoteEnd),
    /// Every [`ToShown::Hand`] up to this number is done. The window there says so, or
    /// whoever dropped it on the way.
    Took(u32),
    /// Comes right before the [`ToLooker::Took`] of one that did nothing. A message of its
    /// own, because an older EvolOS skips a reason that it does not know, and still has to
    /// hear the number.
    Missed(Missed),
    /// Somebody at the computer that is shown uses its mouse or keyboard now, or has
    /// stopped for a moment. Until then, nothing from here does anything there. It begins
    /// with `false`, which nobody says.
    HandThere(bool),
}

/// From the one that looks. New ones only at the end.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum ToShown {
    /// [`Talk::received`] here.
    Came(u32),
    /// The picture with this number is in front of the person. Nobody says it for a
    /// view that is not seen.
    Shown(u32),
    Alive,
    /// The end.
    Bye(RemoteEnd),
    /// What the person did. Only in a session with `What::Operate`, otherwise it does
    /// nothing. The answer is [`ToLooker::Took`].
    Hand {
        /// See [`Hand`].
        count: u32,
        /// The number of the newest picture that came in front of the person long enough ago
        /// to mean it, see [`SEEN`] and [`SEEN_CARD`]. 0: there is none. Said with each,
        /// because the picture that the other side has sent last can be newer. While
        /// something moves there, it can be dozens of pictures behind.
        picture: u32,
        hand: Hand,
    },
}

/// What arrived.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Heard<In> {
    /// The other side has proved that it knows the secret. Send these bytes, if there
    /// are any, before the first message.
    Open(Vec<u8>),
    Message(In),
    /// Only a newer EvolOS understands it.
    Unknown,
}

/// One side of a session: [`Talk::look`] at the one that looks, [`Talk::show`] at the
/// one that is shown.
pub struct Talk<Out, In> {
    state: State,
    arriving: Vec<u8>,
    received: u32,
    sent: u32,
    messages: PhantomData<fn(Out) -> In>,
}

enum State {
    /// The other side speaks first.
    Waiting(RemoteSecret, Random),
    Greeting(Greeting),
    Open(Connection),
    Over,
}

impl Talk<ToShown, ToLooker> {
    /// Returns the first bytes for the other side as well.
    pub fn look(secret: &RemoteSecret, random: Random) -> Result<(Self, Vec<u8>), Error> {
        let (greeting, first) = Greeting::new(&secret.0, random)?;
        let mut talk = Talk::new(State::Greeting(greeting));
        let bytes = talk.frame(&first);
        Ok((talk, bytes))
    }
}

impl Talk<ToLooker, ToShown> {
    pub fn show(secret: RemoteSecret, random: Random) -> Self {
        Talk::new(State::Waiting(secret, random))
    }
}

impl<Out: Serialize, In: DeserializeOwned> Talk<Out, In> {
    fn new(state: State) -> Self {
        Talk {
            state,
            arriving: Vec::new(),
            received: 0,
            sent: 0,
            messages: PhantomData,
        }
    }

    /// Returns the bytes for the other side, to be sent in this order and in pieces of
    /// any size. Only after [`Heard::Open`]. An error ends the session.
    pub fn write(&mut self, message: &Out) -> Result<Vec<u8>, Error> {
        let plain = postcard::to_allocvec(message).map_err(|_| Error::Broken)?;
        let State::Open(connection) = &mut self.state else {
            return Err(Error::Broken);
        };
        if plain.len() + EXTRA > MAX_RECORD {
            return Err(Error::Broken);
        }
        let mut record = vec![0; plain.len() + EXTRA];
        connection.write(&plain, &mut record)?;
        Ok(self.frame(&record))
    }

    fn frame(&mut self, record: &[u8]) -> Vec<u8> {
        let bytes = [&(record.len() as u16).to_be_bytes(), record].concat();
        self.sent = self.sent.wrapping_add(bytes.len() as u32);
        bytes
    }

    /// Bytes from the other side. Then ask [`Talk::hear`] until it has nothing more,
    /// so that never more than one record waits here.
    pub fn arrived(&mut self, bytes: &[u8]) {
        self.received = self.received.wrapping_add(bytes.len() as u32);
        self.arriving.extend(bytes);
    }

    /// The next message, or `None` if not all of it is there yet. After an error, the
    /// session is over, and nothing more is heard.
    pub fn hear(&mut self) -> Result<Option<Heard<In>>, Error> {
        let heard = self.next();
        if heard.is_err() {
            self.state = State::Over;
            self.arriving = Vec::new();
        }
        heard
    }

    fn next(&mut self) -> Result<Option<Heard<In>>, Error> {
        let most = match self.state {
            State::Over => return Err(Error::Broken),
            State::Open(_) => MAX_RECORD,
            State::Waiting(..) | State::Greeting(_) => GREETING,
        };
        let Some((length, rest)) = self.arriving.split_first_chunk::<2>() else {
            return Ok(None);
        };
        let length = usize::from(u16::from_be_bytes(*length));
        if length > most {
            return Err(Error::Broken);
        }
        let Some(record) = rest.get(..length).map(Vec::from) else {
            return Ok(None);
        };
        self.arriving.drain(..2 + length);
        if let State::Open(connection) = &mut self.state {
            let mut plain = vec![0; record.len()];
            let plain = connection.read(&record, &mut plain)?;
            return Ok(Some(match postcard::take_from_bytes(plain) {
                Ok((message, [])) => Heard::Message(message),
                _ => Heard::Unknown,
            }));
        }
        let greeting = record.as_slice().try_into().map_err(|_| Error::Broken)?;
        let (connection, answer) = match replace(&mut self.state, State::Over) {
            State::Waiting(secret, random) => {
                let (connection, answer) = greeted(&secret.0, greeting, random)?;
                (connection, self.frame(&answer))
            }
            State::Greeting(own) => (own.answered(greeting)?, Vec::new()),
            State::Open(_) | State::Over => return Err(Error::Broken),
        };
        self.state = State::Open(connection);
        Ok(Some(Heard::Open(answer)))
    }

    /// All bytes that arrived so far, also those of the greeting and of the lengths.
    /// Goes on at 0 after 4 GiB. This is what [`ToShown::Came`] says.
    pub fn received(&self) -> u32 {
        self.received
    }

    /// All bytes for the other side so far, counted in the same way. What is on its way
    /// is `sent().wrapping_sub(came)`.
    pub fn sent(&self) -> u32 {
        self.sent
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const SECRET: RemoteSecret = RemoteSecret([5; 32]);

    type Looker = Talk<ToShown, ToLooker>;
    type Shown = Talk<ToLooker, ToShown>;

    fn random(bytes: &mut [u8]) -> bool {
        getrandom::fill(bytes).is_ok()
    }

    /// Both sides of a session that has begun.
    fn session() -> (Looker, Shown) {
        let (mut looker, first) = Talk::look(&SECRET, random).unwrap();
        let mut shown = Talk::show(SECRET, random);
        shown.arrived(&first);
        let Some(Heard::Open(answer)) = shown.hear().unwrap() else {
            panic!("the greeting is not enough");
        };
        looker.arrived(&answer);
        assert_eq!(looker.hear(), Ok(Some(Heard::Open(Vec::new()))));
        (looker, shown)
    }

    fn record(shown: &mut Shown, plain: &[u8]) -> Vec<u8> {
        let State::Open(connection) = &mut shown.state else {
            panic!("it is not open");
        };
        let mut record = vec![0; plain.len() + EXTRA];
        connection.write(plain, &mut record).unwrap();
        shown.frame(&record)
    }

    /// Two EvolOS with different versions talk to each other.
    #[test]
    fn the_bytes_stay_as_they_are() {
        let scene = Scene {
            number: 300,
            asks: true,
        };
        let tile = ToLooker::Tile {
            place: 300,
            data: vec![7, 8],
        };
        let to_looker: [(ToLooker, &[u8]); 9] = [
            (
                ToLooker::Screen {
                    width: 1920,
                    height: 1080,
                },
                &[0, 0x80, 0x0F, 0xB8, 8],
            ),
            (tile, &[1, 0xAC, 2, 2, 7, 8]),
            (ToLooker::Picture { number: 9, scene }, &[2, 9, 0xAC, 2, 1]),
            (ToLooker::Pointer { x: 5, y: 300 }, &[3, 5, 0xAC, 2]),
            (ToLooker::Alive, &[4]),
            (ToLooker::Bye(RemoteEnd::StoppedThere), &[5, 1]),
            (ToLooker::Took(300), &[6, 0xAC, 2]),
            (ToLooker::Missed(Missed::HandThere), &[7, 2]),
            (ToLooker::HandThere(true), &[8, 1]),
        ];
        for (message, expected) in to_looker {
            assert_eq!(postcard::to_allocvec(&message).unwrap(), expected);
            assert_eq!(postcard::from_bytes(expected), Ok(message));
        }
        let click = ToShown::Hand {
            count: 300,
            picture: 9,
            hand: Hand::Pointer {
                x: 300,
                y: 5,
                pressed: true,
            },
        };
        let to_shown: [(ToShown, &[u8]); 5] = [
            (ToShown::Came(300), &[0, 0xAC, 2]),
            (ToShown::Shown(9), &[1, 9]),
            (ToShown::Alive, &[2]),
            (ToShown::Bye(RemoteEnd::Closed), &[3, 0]),
            (click, &[4, 0xAC, 2, 9, 1, 0xAC, 2, 5, 1]),
        ];
        for (message, expected) in to_shown {
            assert_eq!(postcard::to_allocvec(&message).unwrap(), expected);
            assert_eq!(postcard::from_bytes(expected), Ok(message));
        }
    }

    #[test]
    fn everything_arrives_in_order_however_it_is_cut() {
        for size in [1, 7, 800, usize::MAX] {
            let (mut looker, mut shown) = session();
            let messages = [
                ToLooker::Screen {
                    width: 65,
                    height: 1,
                },
                ToLooker::Tile {
                    place: 1,
                    data: vec![0xFF; MAX_TILE],
                },
                ToLooker::Alive,
            ];
            let bytes = messages.each_ref().map(|it| shown.write(it).unwrap());
            let mut heard = Vec::new();
            for piece in bytes.concat().chunks(size) {
                looker.arrived(piece);
                while let Some(message) = looker.hear().unwrap() {
                    heard.push(message);
                }
            }
            assert_eq!(heard, messages.map(Heard::Message));
            assert_eq!(looker.received(), shown.sent());
            let came = ToShown::Came(looker.received());
            shown.arrived(&looker.write(&came).unwrap());
            assert_eq!(shown.hear(), Ok(Some(Heard::Message(came))));
            assert_eq!(shown.received(), looker.sent());
        }
    }

    /// A tile of random points does not become smaller, and still has room.
    #[test]
    fn the_longest_tile_fits_into_a_record() {
        let (mut looker, mut shown) = session();
        let tile = |length| ToLooker::Tile {
            place: u16::MAX,
            data: vec![0xFF; length],
        };
        let longest = shown.write(&tile(MAX_TILE)).unwrap();
        assert_eq!(longest.len(), 2 + MAX_RECORD);
        looker.arrived(&longest);
        assert_eq!(looker.hear(), Ok(Some(Heard::Message(tile(MAX_TILE)))));
        assert_eq!(shown.write(&tile(MAX_TILE + 1)), Err(Error::Broken));

        let mut points = vec![0; 3 * TILE * TILE];
        random(&mut points);
        let packed = miniz_oxide::deflate::compress_to_vec(&points, 1);
        assert!(packed.len() <= MAX_TILE, "{}", packed.len());
    }

    #[test]
    fn a_newer_message_is_skipped() {
        let (mut looker, mut shown) = session();
        // Another kind of message, one with more behind it, and an empty one.
        for plain in [&[99, 1, 2][..], &[4, 0], &[]] {
            looker.arrived(&record(&mut shown, plain));
            assert_eq!(looker.hear(), Ok(Some(Heard::Unknown)));
        }
        looker.arrived(&shown.write(&ToLooker::Alive).unwrap());
        let alive = Heard::Message(ToLooker::Alive);
        assert_eq!(looker.hear(), Ok(Some(alive)));
        assert_eq!(looker.hear(), Ok(None));
    }

    #[test]
    fn whatever_was_changed_ends_the_session() {
        let alive = |shown: &mut Shown| shown.write(&ToLooker::Alive).unwrap();
        let length = alive(&mut session().1).len();
        for place in 2..length {
            let (mut looker, mut shown) = session();
            let mut bytes = alive(&mut shown);
            bytes[place] ^= 1;
            looker.arrived(&bytes);
            assert_eq!(looker.hear(), Err(Error::Broken), "{place}");
            looker.arrived(&alive(&mut shown));
            assert_eq!(looker.hear(), Err(Error::Broken), "nothing more is heard");
            assert!(looker.write(&ToShown::Alive).is_err());
        }
        // One twice, one that is missing, and one that is too long.
        let (mut looker, mut shown) = session();
        let bytes = alive(&mut shown);
        looker.arrived(&[&bytes[..], &bytes].concat());
        assert!(looker.hear().is_ok_and(|it| it.is_some()));
        assert_eq!(looker.hear(), Err(Error::Broken));
        let (mut looker, mut shown) = session();
        alive(&mut shown);
        looker.arrived(&alive(&mut shown));
        assert_eq!(looker.hear(), Err(Error::Broken));
        let (mut looker, _) = session();
        looker.arrived(&(MAX_RECORD as u16 + 1).to_be_bytes());
        assert_eq!(looker.hear(), Err(Error::Broken));
    }

    #[test]
    fn nobody_begins_without_the_secret() {
        let (mut looker, first) = Talk::look(&RemoteSecret([6; 32]), random).unwrap();
        let mut shown = Talk::show(SECRET, random);
        assert!(shown.write(&ToLooker::Alive).is_err(), "it is too early");
        shown.arrived(&first);
        assert_eq!(shown.hear(), Err(Error::Broken));
        for wrong in [&first[..], &[0, 0], &[0, 49], &[0xFF; 60]] {
            looker.arrived(wrong);
            assert_eq!(looker.hear(), Err(Error::Broken));
            looker = Talk::look(&SECRET, random).unwrap().0;
        }
    }
}
