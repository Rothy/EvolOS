//! Signatures, and an encrypted connection between EvolOS and a device, see
//! `docs/adr/0030-pairing.md`. Both sides know each other by a key.
//!
//! This knows neither a network nor hardware: it turns bytes into other bytes.
//! The side that calls sends [`FIRST`] bytes, the other one answers with
//! [`SECOND`] bytes. After that, both send messages as they like.
//!
//! A stranger can record the first message and send it again. So a request may
//! only come through a [`Connection`], never earlier.
#![cfg_attr(not(test), no_std)]

extern crate alloc;

mod meeting;
mod session;
mod signed;

pub use meeting::{LONGEST, Meeting, Met, Step};
pub use session::{GREETING, Greeting, greeted};
pub use signed::{Mark, Publisher, is_publisher, is_signed};

use alloc::boxed::Box;

use snow::{
    Builder, HandshakeState, TransportState,
    params::{CipherChoice, DHChoice, HashChoice, NoiseParams},
    resolvers::{CryptoResolver, DefaultResolver},
    types::{Cipher, Dh, Hash},
};

const PATTERN: &str = "Noise_IK_25519_ChaChaPoly_BLAKE2s";
/// Both sides must mean the same thing, so nothing recorded here is of use
/// elsewhere.
const PURPOSE: &[u8] = b"EvolOS Embedded 1";

/// The length of the first message of a connection.
pub const FIRST: usize = 96;
/// The length of the answer to it.
pub const SECOND: usize = 48;
/// How much longer a message is on its way.
pub const EXTRA: usize = 16;

pub type Key = [u8; 32];

/// Fills the bytes with secure random numbers, or returns `false`.
pub type Random = fn(&mut [u8]) -> bool;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Error {
    /// There are no secure random numbers at the moment.
    Random,
    /// The caller is not in the list.
    Stranger,
    /// A message is wrong, changed, repeated, or for somebody else. The
    /// connection cannot be used any more.
    Broken,
}

impl From<snow::Error> for Error {
    fn from(error: snow::Error) -> Self {
        match error {
            snow::Error::Rng => Self::Random,
            _ => Self::Broken,
        }
    }
}

/// The key pair of one side.
pub struct Identity {
    private: Key,
    public: Key,
}

impl Identity {
    pub fn new(random: Random) -> Result<Self, Error> {
        let mut private = [0; 32];
        if random(&mut private) {
            Ok(Self::from_private(private))
        } else {
            Err(Error::Random)
        }
    }

    pub fn from_private(private: Key) -> Self {
        let mut public = [0; 32];
        public.copy_from_slice(curve(&private).pubkey());
        Self { private, public }
    }

    /// To keep it. Nobody else may ever see it.
    pub fn private(&self) -> &Key {
        &self.private
    }

    pub fn public(&self) -> &Key {
        &self.public
    }
}

/// Whether a public key can belong to somebody. With some values, everybody
/// could pretend to be their owner.
pub fn is_usable(public: &Key) -> bool {
    let mut shared = [0; 32];
    curve(&[1; 32]).dh(public, &mut shared).is_ok() && shared != [0; 32]
}

/// The side that calls, until the answer is there.
pub struct Call(HandshakeState);

impl Call {
    /// Returns the first message for the device with the key `to`.
    pub fn new(me: &Identity, to: &Key, random: Random) -> Result<(Self, [u8; FIRST]), Error> {
        let mut state = builder(me, random)?
            .remote_public_key(to)?
            .build_initiator()?;
        let mut message = [0; FIRST];
        match state.write_message(&[], &mut message)? {
            FIRST => Ok((Self(state), message)),
            _ => Err(Error::Broken),
        }
    }

    pub fn answered(mut self, message: &[u8; SECOND]) -> Result<Connection, Error> {
        self.0.read_message(message, &mut [])?;
        Ok(Connection(self.0.into_transport_mode()?))
    }
}

/// The side that is called. Returns the key of the caller and the answer.
/// `knows` decides who may connect.
pub fn accept(
    me: &Identity,
    message: &[u8; FIRST],
    random: Random,
    knows: impl FnOnce(&Key) -> bool,
) -> Result<(Connection, Key, [u8; SECOND]), Error> {
    let mut state = builder(me, random)?.build_responder()?;
    state.read_message(message, &mut [])?;
    let caller: Key = state
        .get_remote_static()
        .and_then(|key| key.try_into().ok())
        .ok_or(Error::Broken)?;
    if !knows(&caller) {
        return Err(Error::Stranger);
    }
    let mut answer = [0; SECOND];
    if state.write_message(&[], &mut answer)? != SECOND {
        return Err(Error::Broken);
    }
    Ok((Connection(state.into_transport_mode()?), caller, answer))
}

/// Messages have to arrive completely and in order. After an [`Error`], close
/// it.
pub struct Connection(TransportState);

impl Connection {
    /// Returns the bytes to send, [`EXTRA`] more than `plain`.
    pub fn write<'a>(&mut self, plain: &[u8], buffer: &'a mut [u8]) -> Result<&'a [u8], Error> {
        let length = self.0.write_message(plain, buffer)?;
        Ok(&buffer[..length])
    }

    /// `buffer` needs room for as many bytes as `message` has.
    pub fn read<'a>(&mut self, message: &[u8], buffer: &'a mut [u8]) -> Result<&'a [u8], Error> {
        let length = self.0.read_message(message, buffer)?;
        Ok(&buffer[..length])
    }
}

fn builder(me: &Identity, random: Random) -> Result<Builder<'_>, Error> {
    builder_for(PATTERN, PURPOSE, me, random)
}

fn builder_for<'a>(
    pattern: &str,
    purpose: &'a [u8],
    me: &'a Identity,
    random: Random,
) -> Result<Builder<'a>, Error> {
    let params: NoiseParams = pattern.parse()?;
    let builder = Builder::with_resolver(params, Box::new(Resolver(random)));
    Ok(builder.prologue(purpose)?.local_private_key(&me.private)?)
}

fn curve(private: &Key) -> Box<dyn Dh> {
    let mut curve = DefaultResolver
        .resolve_dh(&DHChoice::Curve25519)
        .expect("the feature is on");
    curve.set(private);
    curve
}

/// The methods of `snow` with our own random numbers.
struct Resolver(Random);

impl CryptoResolver for Resolver {
    fn resolve_rng(&self) -> Option<Box<dyn snow::types::Random>> {
        Some(Box::new(Source(self.0)))
    }

    fn resolve_dh(&self, choice: &DHChoice) -> Option<Box<dyn Dh>> {
        DefaultResolver.resolve_dh(choice)
    }

    fn resolve_hash(&self, choice: &HashChoice) -> Option<Box<dyn Hash>> {
        DefaultResolver.resolve_hash(choice)
    }

    fn resolve_cipher(&self, choice: &CipherChoice) -> Option<Box<dyn Cipher>> {
        DefaultResolver.resolve_cipher(choice)
    }
}

struct Source(Random);

impl snow::types::Random for Source {
    fn try_fill_bytes(&mut self, bytes: &mut [u8]) -> Result<(), snow::Error> {
        if (self.0)(bytes) {
            Ok(())
        } else {
            Err(snow::Error::Rng)
        }
    }
}

#[cfg(test)]
mod tests {
    use std::{
        hash::{BuildHasher, RandomState},
        iter::repeat_with,
    };

    use super::*;

    /// Different every time, which is all that a test needs.
    pub(crate) fn random(bytes: &mut [u8]) -> bool {
        let numbers = repeat_with(|| RandomState::new().hash_one(0) as u8);
        bytes
            .iter_mut()
            .zip(numbers)
            .for_each(|(byte, number)| *byte = number);
        true
    }

    pub(crate) fn no_random(_: &mut [u8]) -> bool {
        false
    }

    struct Pair {
        pc: Identity,
        device: Identity,
    }

    impl Pair {
        fn new() -> Self {
            let new = || Identity::new(random).unwrap();
            Self {
                pc: new(),
                device: new(),
            }
        }

        fn call(&self) -> (Call, [u8; FIRST]) {
            Call::new(&self.pc, self.device.public(), random).unwrap()
        }

        fn accept(&self, first: &[u8; FIRST]) -> Result<(Connection, Key, [u8; SECOND]), Error> {
            accept(&self.device, first, random, |key| key == self.pc.public())
        }

        fn connect(&self) -> (Connection, Connection) {
            let (call, first) = self.call();
            let (device, caller, second) = self.accept(&first).unwrap();
            assert_eq!(&caller, self.pc.public());
            (call.answered(&second).unwrap(), device)
        }
    }

    pub(crate) fn send(from: &mut Connection, to: &mut Connection, text: &[u8]) {
        let (mut sent, mut read) = ([0; 1024], [0; 1024]);
        let message = from.write(text, &mut sent).unwrap();
        assert_eq!(message.len(), text.len() + EXTRA);
        assert!(text.is_empty() || !message.windows(text.len()).any(|part| part == text));
        assert_eq!(to.read(message, &mut read).unwrap(), text);
    }

    #[test]
    fn both_sides_understand_each_other() {
        let (mut pc, mut device) = Pair::new().connect();
        for text in [&b"switch the light"[..], b"", &[7; 600]] {
            send(&mut pc, &mut device, text);
            send(&mut device, &mut pc, text);
        }
    }

    #[test]
    fn a_kept_key_stays_the_same() {
        let identity = Identity::new(random).unwrap();
        let again = Identity::from_private(*identity.private());
        assert_eq!(again.public(), identity.public());
        assert_ne!(Identity::new(random).unwrap().public(), identity.public());
    }

    /// The first example in RFC 7748, section 6.1.
    #[test]
    fn the_public_key_is_the_common_one() {
        let bytes = |hex: &str| -> Key {
            let byte = |at| u8::from_str_radix(&hex[2 * at..][..2], 16).unwrap();
            std::array::from_fn(byte)
        };
        let private = "77076d0a7318a57d3c16c17251b26645\
                       df4c2f87ebc0992ab177fba51db92c2a";
        let public = "8520f0098930a754748b7ddcb43ef75a\
                      0dbf3a0d26381af4eba4a98eaa9b4e6a";
        assert_eq!(
            Identity::from_private(bytes(private)).public(),
            &bytes(public)
        );
    }

    #[test]
    fn a_stranger_gets_no_answer() {
        let pair = Pair::new();
        let stranger = Identity::new(random).unwrap();
        let (_, first) = Call::new(&stranger, pair.device.public(), random).unwrap();
        assert_eq!(pair.accept(&first).err(), Some(Error::Stranger));
    }

    #[test]
    fn whoever_only_knows_the_public_key_of_an_owner_stays_outside() {
        let pair = Pair::new();
        let pretender = Identity {
            private: *Identity::new(random).unwrap().private(),
            public: *pair.pc.public(),
        };
        let (_, first) = Call::new(&pretender, pair.device.public(), random).unwrap();
        assert!(pair.accept(&first).is_err());
    }

    #[test]
    fn another_device_cannot_pretend_to_be_the_wanted_one() {
        let pair = Pair::new();
        let (call, first) = pair.call();
        let other = Identity::new(random).unwrap();
        assert_eq!(
            accept(&other, &first, random, |_| true).err(),
            Some(Error::Broken)
        );
        // It answers something from a connection of its own.
        let (_, own) = Call::new(&pair.pc, other.public(), random).unwrap();
        let (_, _, second) = accept(&other, &own, random, |_| true).unwrap();
        assert_eq!(call.answered(&second).err(), Some(Error::Broken));
    }

    #[test]
    fn a_recorded_first_message_opens_nothing() {
        let pair = Pair::new();
        let (call, first) = pair.call();
        let (_, _, second) = pair.accept(&first).unwrap();
        let mut pc = call.answered(&second).unwrap();
        let mut buffer = [0; 64];
        let request = pc.write(b"on", &mut buffer).unwrap();
        // The device answers again, but the recorded request does not fit.
        let (mut device, ..) = pair.accept(&first).unwrap();
        assert_eq!(device.read(request, &mut [0; 64]), Err(Error::Broken));
    }

    #[test]
    fn a_repeated_or_missing_message_is_noticed() {
        let (mut pc, mut device) = Pair::new().connect();
        let (mut first, mut second, mut read) = ([0; 64], [0; 64], [0; 64]);
        let first = pc.write(b"on", &mut first).unwrap();
        let second = pc.write(b"off", &mut second).unwrap();
        assert_eq!(device.read(second, &mut read), Err(Error::Broken));
        assert_eq!(device.read(first, &mut read), Ok(&b"on"[..]));
        assert_eq!(device.read(first, &mut read), Err(Error::Broken));
    }

    #[test]
    fn every_changed_byte_is_noticed() {
        let pair = Pair::new();
        let (_, first) = pair.call();
        for index in 0..FIRST {
            let mut changed = first;
            changed[index] ^= 1;
            assert!(pair.accept(&changed).is_err(), "{index}");
        }
        for index in 0..SECOND {
            let (call, first) = pair.call();
            let (_, _, mut second) = pair.accept(&first).unwrap();
            second[index] ^= 1;
            assert!(call.answered(&second).is_err(), "{index}");
        }
        let (mut pc, mut device) = pair.connect();
        let mut buffer = [0; 64];
        let message = pc.write(b"on", &mut buffer).unwrap();
        for index in 0..message.len() {
            let mut changed = message.to_vec();
            changed[index] ^= 1;
            assert!(device.read(&changed, &mut [0; 64]).is_err(), "{index}");
        }
    }

    #[test]
    fn wrong_lengths_do_no_harm() {
        let (mut pc, mut device) = Pair::new().connect();
        for length in 0..EXTRA + 2 {
            assert!(device.read(&vec![0; length], &mut [0; 64]).is_err());
        }
        let mut buffer = [0; 64];
        let message = pc.write(b"too long", &mut buffer).unwrap();
        assert!(device.read(message, &mut [0; 3]).is_err());
        assert!(pc.write(&[0; 64], &mut [0; 64]).is_err());
    }

    #[test]
    fn without_random_numbers_there_is_no_connection() {
        assert_eq!(Identity::new(no_random).err(), Some(Error::Random));
        let pair = Pair::new();
        let call = Call::new(&pair.pc, pair.device.public(), no_random);
        assert_eq!(call.err(), Some(Error::Random));
        let (_, first) = pair.call();
        assert_eq!(
            accept(&pair.device, &first, no_random, |_| true).err(),
            Some(Error::Random)
        );
    }

    #[test]
    fn keys_that_belong_to_everybody_are_recognized() {
        let mut one = [0; 32];
        one[0] = 1;
        assert!(!is_usable(&[0; 32]));
        assert!(!is_usable(&one));
        assert!(is_usable(Identity::new(random).unwrap().public()));
    }
}
