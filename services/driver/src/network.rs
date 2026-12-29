//! What a program can do as the driver of a network card. Frames lie in the memory
//! that it took for the card, so they need not pass through its values.

use alloc::{collections::VecDeque, string::String, vec::Vec};
use core::time::Duration;
use evolos_protocol::{Broken, Ethernet, MAX_FRAME};
use evolos_script::Value;

use crate::calls::{Given, State};

/// In each direction. The network asks again for what is lost.
const MOST_WAITING: usize = 64;
/// Without the checksum, which the card adds.
const SHORTEST_FRAME: usize = 60;
/// Two addresses and the kind.
const HEAD: usize = 14;
const GROUP: u8 = 1;

#[derive(Default)]
pub struct Card {
    address: [u8; 6],
    has_cable: bool,
    arrived: VecDeque<Vec<u8>>,
    to_send: VecDeque<Vec<u8>>,
}

impl Ethernet for Card {
    fn address(&self) -> [u8; 6] {
        self.address
    }

    fn has_cable(&mut self) -> bool {
        self.has_cable
    }

    /// The program looks at its card from time to time, so it is slower than the
    /// cable. Without a speed, cards with a driver of EvolOS go first.
    fn speed(&mut self) -> Option<u32> {
        None
    }

    fn has_stopped(&mut self, _: Duration) -> bool {
        false
    }

    fn receive(&mut self) -> Result<Option<Vec<u8>>, Broken> {
        Ok(self.arrived.pop_front())
    }

    fn send(&mut self, frame: &[u8]) -> Result<bool, Broken> {
        let has_room = self.to_send.len() < MOST_WAITING;
        if has_room {
            self.to_send.push_back(frame.into());
        }
        Ok(has_room)
    }
}

pub fn network(state: &mut State, function: &str, given: &Given) -> Result<Value, String> {
    match function {
        "card" => {
            let address = given.bytes(0, "the address", 6)?;
            let own = <[u8; 6]>::try_from(address).ok();
            let Some(own) = own.filter(|own| own[0] & GROUP == 0 && *own != [0; 6]) else {
                return given.wrong("the 6 bytes of one card", "the address", 0);
            };
            let has_cable = given.flag(1, "whether there is a cable")?;
            let card = state.card.get_or_insert_default();
            (card.address, card.has_cable) = (own, has_cable);
            Ok(Value::Undefined)
        }
        "receive" => {
            let address = given.address(0)?;
            let length = given.whole(1, "the length", HEAD as i64..=MAX_FRAME as i64)? as usize;
            let frame = state.copy_from(address, length)?;
            if let Some(card) = &mut state.card {
                if card.arrived.len() == MOST_WAITING {
                    card.arrived.pop_front();
                }
                card.arrived.push_back(frame);
            }
            Ok(Value::Undefined)
        }
        "next" => {
            let address = given.address(0)?;
            state.block(address, MAX_FRAME)?;
            let waiting = state
                .card
                .as_mut()
                .and_then(|card| card.to_send.pop_front());
            let Some(mut frame) = waiting else {
                return Ok(Value::Number(0.0));
            };
            frame.resize(frame.len().max(SHORTEST_FRAME), 0);
            state.copy_to(address, &frame)?;
            Ok(Value::Number(frame.len() as f64))
        }
        _ => given.unknown("network.card, receive and next"),
    }
}
