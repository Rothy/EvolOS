//! A connection between two cells that have no key of their own, only one secret that
//! somebody gave to both. For the screen of another computer, see
//! `docs/adr/0073-operate-another-evolos.md`.
//!
//! The side that calls sends [`GREETING`] bytes, and the other one answers with as
//! many. Each of them proves the secret. It is good for one connection only: whoever
//! uses it twice lets somebody repeat what they recorded.

use alloc::boxed::Box;
use snow::{Builder, HandshakeState, params::NoiseParams};

use crate::{Connection, Error, Key, Random, Resolver};

const PATTERN: &str = "Noise_NNpsk0_25519_ChaChaPoly_BLAKE2s";
const PURPOSE: &[u8] = b"EvolOS session 1";

/// The length of the first message, and of the answer to it.
pub const GREETING: usize = 48;

/// The side that calls, until the answer is there.
pub struct Greeting(Box<HandshakeState>);

impl Greeting {
    /// Returns the first message as well.
    pub fn new(secret: &Key, random: Random) -> Result<(Greeting, [u8; GREETING]), Error> {
        let mut state = builder(secret, random)?.build_initiator()?;
        let message = write(&mut state)?;
        Ok((Greeting(state.into()), message))
    }

    pub fn answered(mut self, message: &[u8; GREETING]) -> Result<Connection, Error> {
        self.0.read_message(message, &mut [])?;
        Ok(Connection(self.0.into_transport_mode()?))
    }
}

/// The side that is called. Returns the answer as well.
pub fn greeted(
    secret: &Key,
    message: &[u8; GREETING],
    random: Random,
) -> Result<(Connection, [u8; GREETING]), Error> {
    let mut state = builder(secret, random)?.build_responder()?;
    state.read_message(message, &mut [])?;
    let answer = write(&mut state)?;
    Ok((Connection(state.into_transport_mode()?), answer))
}

fn builder(secret: &Key, random: Random) -> Result<Builder<'_>, Error> {
    let params: NoiseParams = PATTERN.parse()?;
    let builder = Builder::with_resolver(params, Box::new(Resolver(random)));
    Ok(builder.prologue(PURPOSE)?.psk(0, secret)?)
}

fn write(state: &mut HandshakeState) -> Result<[u8; GREETING], Error> {
    let mut message = [0; GREETING];
    match state.write_message(&[], &mut message)? {
        GREETING => Ok(message),
        _ => Err(Error::Broken),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::tests::{no_random, random, send};

    const SECRET: Key = [7; 32];

    #[test]
    fn both_sides_understand_each_other() {
        let (call, first) = Greeting::new(&SECRET, random).ok().unwrap();
        let (mut there, second) = greeted(&SECRET, &first, random).ok().unwrap();
        let mut here = call.answered(&second).ok().unwrap();
        for text in [&b"a picture"[..], b"", &[7; 600]] {
            send(&mut here, &mut there, text);
            send(&mut there, &mut here, text);
        }
    }

    #[test]
    fn whoever_does_not_know_the_secret_is_not_heard() {
        let (call, first) = Greeting::new(&SECRET, random).ok().unwrap();
        assert!(greeted(&[8; 32], &first, random).is_err());
        let (_, wrong) = Greeting::new(&[8; 32], random).ok().unwrap();
        assert!(greeted(&SECRET, &wrong, random).is_err());
        assert!(call.answered(&wrong).is_err());
    }

    #[test]
    fn every_changed_byte_is_noticed() {
        for place in 0..GREETING {
            let (call, mut first) = Greeting::new(&SECRET, random).ok().unwrap();
            let (_, mut second) = greeted(&SECRET, &first, random).ok().unwrap();
            second[place] ^= 1;
            assert!(call.answered(&second).is_err(), "{place}");
            first[place] ^= 1;
            assert!(greeted(&SECRET, &first, random).is_err(), "{place}");
        }
    }

    #[test]
    fn without_random_numbers_there_is_no_connection() {
        let error = Greeting::new(&SECRET, no_random).err();
        assert_eq!(error, Some(Error::Random));
        let (_, first) = Greeting::new(&SECRET, random).ok().unwrap();
        let error = greeted(&SECRET, &first, no_random).err();
        assert_eq!(error, Some(Error::Random));
    }
}
