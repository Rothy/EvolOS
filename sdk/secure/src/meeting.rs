//! Two sides that do not know each other yet. Both show the same six digits,
//! and a person compares them: docs/adr/0051-units.md
//!
//! The digits depend on this one connection. Whoever sits in between has two
//! connections, so both sides show other digits. Trying until they happen to be
//! the same must not work either:
//!
//! 1. Both exchange their keys with the pattern XX of Noise.
//! 2. The caller sends a hash of a random number, then the other side sends its
//!    random number, and only then the caller sends its own. So nobody can choose
//!    a number that fits.
//! 3. **Whoever is called may meet only once for each time a person allows it.**
//!    Somebody in between knows the digits a moment earlier and could break off
//!    and try again, up to a million times.

use alloc::{vec, vec::Vec};
use snow::{
    HandshakeState,
    params::HashChoice,
    resolvers::{CryptoResolver, DefaultResolver},
};

use crate::{Connection, EXTRA, Error, Identity, Key, Random, builder_for, is_usable};

const PATTERN: &str = "Noise_XX_25519_ChaChaPoly_BLAKE2s";
const PURPOSE: &[u8] = b"EvolOS Unit 1";
/// The length of the third message of Noise. The hash comes behind it.
const THIRD: usize = 64;
/// No message of a meeting is longer.
pub const LONGEST: usize = THIRD + 32 + EXTRA;

type Number = [u8; 32];

/// The way to common digits, on either side.
pub struct Meeting {
    state: State,
    random: Random,
}

/// What this side waits for.
enum State {
    /// The caller: the second message.
    Second(HandshakeState),
    /// The caller: the random number of the other side.
    TheirNumber(Common, Number),
    /// Whoever is called.
    First(HandshakeState),
    Third(HandshakeState),
    /// The number that fits to this hash.
    Promised {
        common: Common,
        promise: Number,
        own: Number,
    },
    Over,
}

/// Both sides have the same digits if nobody is in between.
pub struct Met {
    pub connection: Connection,
    /// Whose key this is, nobody knows until a person has compared the digits.
    pub other: Key,
    /// Below a million. Show it with all six digits.
    pub digits: u32,
}

pub enum Step {
    Send(Vec<u8>),
    /// The caller still has something to send.
    Met(Met, Option<Vec<u8>>),
}

impl Meeting {
    /// Returns the first message as well.
    pub fn call(me: &Identity, random: Random) -> Result<(Meeting, Vec<u8>), Error> {
        let mut noise = builder_for(PATTERN, PURPOSE, me, random)?.build_initiator()?;
        let first = write(&mut noise)?;
        let state = State::Second(noise);
        Ok((Meeting { state, random }, first))
    }

    /// Only after a person allowed exactly one meeting.
    pub fn answer(me: &Identity, random: Random) -> Result<Meeting, Error> {
        let noise = builder_for(PATTERN, PURPOSE, me, random)?.build_responder()?;
        let state = State::First(noise);
        Ok(Meeting { state, random })
    }

    /// Takes the next message. After an error, the meeting is over.
    pub fn receive(&mut self, message: &[u8]) -> Result<Step, Error> {
        match core::mem::replace(&mut self.state, State::Over) {
            State::First(mut noise) => {
                read(&mut noise, message)?;
                let second = write(&mut noise)?;
                self.state = State::Third(noise);
                Ok(Step::Send(second))
            }
            State::Second(mut noise) => {
                read(&mut noise, message)?;
                let mut third = write(&mut noise)?;
                let mut common = Common::new(noise)?;
                let own = self.number()?;
                let promise = common.hash(b"promise", &[&own]);
                third.extend(common.write(&promise)?);
                self.state = State::TheirNumber(common, own);
                Ok(Step::Send(third))
            }
            State::Third(mut noise) => {
                let (third, promise) = message.split_at_checked(THIRD).ok_or(Error::Broken)?;
                read(&mut noise, third)?;
                let mut common = Common::new(noise)?;
                let promise = common.read(promise)?;
                let own = self.number()?;
                let answer = common.write(&own)?;
                self.state = State::Promised {
                    common,
                    promise,
                    own,
                };
                Ok(Step::Send(answer))
            }
            State::TheirNumber(mut common, own) => {
                let other = common.read(message)?;
                let last = common.write(&own)?;
                Ok(Step::Met(common.met(&own, &other), Some(last)))
            }
            State::Promised {
                mut common,
                promise,
                own,
            } => {
                let other = common.read(message)?;
                if common.hash(b"promise", &[&other]) != promise {
                    return Err(Error::Broken);
                }
                Ok(Step::Met(common.met(&other, &own), None))
            }
            State::Over => Err(Error::Broken),
        }
    }

    fn number(&self) -> Result<Number, Error> {
        let mut number = [0; 32];
        let is_filled = (self.random)(&mut number);
        is_filled.then_some(number).ok_or(Error::Random)
    }
}

/// What both sides have after the messages of Noise.
struct Common {
    connection: Connection,
    other: Key,
    /// Depends on every byte that was exchanged, so on both keys.
    transcript: Number,
}

impl Common {
    fn new(noise: HandshakeState) -> Result<Common, Error> {
        let other = noise
            .get_remote_static()
            .and_then(|key| key.try_into().ok());
        let other = other.filter(is_usable).ok_or(Error::Broken)?;
        let transcript = noise.get_handshake_hash().try_into();
        Ok(Common {
            other,
            transcript: transcript.map_err(|_| Error::Broken)?,
            connection: Connection(noise.into_transport_mode()?),
        })
    }

    fn write(&mut self, number: &Number) -> Result<Vec<u8>, Error> {
        let mut sent = vec![0; number.len() + EXTRA];
        self.connection.write(number, &mut sent)?;
        Ok(sent)
    }

    fn read(&mut self, message: &[u8]) -> Result<Number, Error> {
        let mut plain = vec![0; message.len()];
        let number = self.connection.read(message, &mut plain)?;
        number.try_into().map_err(|_| Error::Broken)
    }

    /// `purpose` keeps apart what is hashed for different reasons.
    fn hash(&self, purpose: &[u8; 7], numbers: &[&Number]) -> Number {
        let mut hash = DefaultResolver
            .resolve_hash(&HashChoice::Blake2s)
            .expect("the feature is on");
        hash.input(purpose);
        hash.input(&self.transcript);
        numbers.iter().for_each(|number| hash.input(*number));
        let mut result = [0; 32];
        hash.result(&mut result);
        result
    }

    fn met(self, of_caller: &Number, of_called: &Number) -> Met {
        let [a, b, c, d, e, f, g, h, ..] = self.hash(b"digits ", &[of_caller, of_called]);
        let number = u64::from_be_bytes([a, b, c, d, e, f, g, h]);
        Met {
            digits: (number % 1_000_000) as u32,
            connection: self.connection,
            other: self.other,
        }
    }
}

fn write(noise: &mut HandshakeState) -> Result<Vec<u8>, Error> {
    let mut message = vec![0; LONGEST];
    let length = noise.write_message(&[], &mut message)?;
    message.truncate(length);
    Ok(message)
}

fn read(noise: &mut HandshakeState, message: &[u8]) -> Result<(), Error> {
    match noise.read_message(message, &mut [0; LONGEST])? {
        0 => Ok(()),
        _ => Err(Error::Broken),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::tests::{no_random, random, send};

    fn new() -> Identity {
        Identity::new(random).unwrap()
    }

    fn sent(step: Result<Step, Error>) -> Vec<u8> {
        match step.unwrap() {
            Step::Send(message) => message,
            Step::Met(..) => panic!("too early"),
        }
    }

    fn met(step: Result<Step, Error>) -> (Met, Option<Vec<u8>>) {
        match step.unwrap() {
            Step::Met(met, last) => (met, last),
            Step::Send(_) => panic!("not yet"),
        }
    }

    /// The caller and the other side, with every message between them.
    fn meet(caller: &Identity, called: &Identity) -> (Met, Met, Vec<Vec<u8>>) {
        let (mut call, first) = Meeting::call(caller, random).unwrap();
        let mut answer = Meeting::answer(called, random).unwrap();
        let second = sent(answer.receive(&first));
        let third = sent(call.receive(&second));
        let number = sent(answer.receive(&third));
        let (here, last) = met(call.receive(&number));
        let last = last.unwrap();
        let (there, nothing) = met(answer.receive(&last));
        assert!(nothing.is_none());
        (here, there, Vec::from([first, second, third, number, last]))
    }

    #[test]
    fn both_sides_show_the_same_digits_and_learn_the_keys() {
        let (caller, called) = (new(), new());
        let (mut here, mut there, messages) = meet(&caller, &called);
        assert_eq!(here.digits, there.digits);
        assert!(here.digits < 1_000_000);
        assert_eq!(
            (&here.other, &there.other),
            (called.public(), caller.public())
        );
        assert!(messages.iter().all(|message| message.len() <= LONGEST));
        send(&mut here.connection, &mut there.connection, b"all devices");
        send(&mut there.connection, &mut here.connection, b"thanks");
        // The same two get other digits the next time.
        let again: Vec<u32> = (0..4).map(|_| meet(&caller, &called).0.digits).collect();
        assert!(again.iter().any(|&digits| digits != here.digits));
    }

    #[test]
    fn somebody_in_between_gets_other_digits() {
        let (caller, called, between) = (new(), new(), new());
        let (here, ..) = meet(&caller, &between);
        let (_, there, _) = meet(&between, &called);
        let is_same = here.digits == there.digits;
        // One in a million is allowed to happen, twice in a row is not.
        assert!(!is_same || meet(&caller, &between).0.digits != meet(&between, &called).1.digits);
    }

    #[test]
    fn nobody_can_change_the_number_after_seeing_the_other_one() {
        let (mut call, first) = Meeting::call(&new(), random).unwrap();
        let mut answer = Meeting::answer(&new(), random).unwrap();
        let second = sent(answer.receive(&first));
        let third = sent(call.receive(&second));
        let number = sent(answer.receive(&third));
        let State::TheirNumber(common, _) = &mut call.state else {
            panic!("the caller knows its number");
        };
        common.read(&number).unwrap();
        let other = common.write(&[7; 32]).unwrap();
        assert_eq!(answer.receive(&other).err(), Some(Error::Broken));
        assert_eq!(
            answer.receive(&other).err(),
            Some(Error::Broken),
            "it is over"
        );
    }

    #[test]
    fn every_changed_byte_ends_the_meeting() {
        let (caller, called) = (new(), new());
        let lengths: Vec<usize> = meet(&caller, &called).2.iter().map(Vec::len).collect();
        for (place, &length) in lengths.iter().enumerate() {
            for index in (0..length).step_by(5).chain([length - 1]) {
                let (mut call, first) = Meeting::call(&caller, random).unwrap();
                let mut answer = Meeting::answer(&called, random).unwrap();
                let mut message = first;
                let mut is_over = false;
                for step in 0..lengths.len() {
                    if step == place {
                        message[index] ^= 1;
                    }
                    let side = if step % 2 == 0 {
                        &mut answer
                    } else {
                        &mut call
                    };
                    match side.receive(&message) {
                        Ok(Step::Send(next) | Step::Met(_, Some(next))) => message = next,
                        Ok(Step::Met(_, None)) => break,
                        Err(_) => {
                            is_over = true;
                            break;
                        }
                    }
                }
                assert!(is_over, "message {place}, byte {index}");
            }
        }
    }

    #[test]
    fn wrong_messages_do_no_harm() {
        for length in [0, 1, 31, 32, 33, 96, LONGEST, 2000] {
            let mut answer = Meeting::answer(&new(), random).unwrap();
            // The first message has no proof in it, so its key can be anything.
            let _ = answer.receive(&vec![9; length]);
            assert!(answer.receive(&vec![9; length]).is_err());
            let (mut call, _) = Meeting::call(&new(), random).unwrap();
            assert!(call.receive(&vec![9; length]).is_err());
        }
        assert_eq!(Meeting::call(&new(), no_random).err(), Some(Error::Random));
    }

    #[test]
    fn a_meeting_is_no_connection_of_a_device() {
        let device = new();
        let (_, first) = Meeting::call(&new(), random).unwrap();
        let mut padded = [0; crate::FIRST];
        padded[..first.len()].copy_from_slice(&first);
        assert!(crate::accept(&device, &padded, random, |_| true).is_err());
    }
}
