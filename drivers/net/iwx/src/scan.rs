//! The order for the card to listen on all channels.

use crate::bytes::Bytes;
use crate::card::LAST_OF_LOW_BAND;
use alloc::vec::Vec;

/// More channels do not fit into one order.
const MAX_CHANNELS: usize = 67;
const IMPORTANT: u32 = 6;

const TELL_ALL: u16 = 1 << 1;
const TELL_WHEN_DONE: u16 = 1 << 2;
const STAY_AS_NEEDED: u16 = 1 << 7;
/// The card listens and does not call.
const ONLY_LISTEN: u16 = 1 << 11;
const IN_ORDER: u8 = 1 << 5;

/// Milliseconds on a channel, if the card calls and if it only listens.
const CALLING: u8 = 10;
const LISTENING: u8 = 110;

/// Places in the order, as version 14 of the message has them.
const CHANNELS: usize = 8 + 36;
const TIMES: usize = 8 + 576;
const CALL: usize = 8 + 588;
const NAMES: usize = CALL + 536;
const LENGTH: usize = 1940;

/// The numbers of the bands in messages.
const LOW_BAND: u8 = 1;
const HIGH_BAND: u8 = 0;

pub fn band(channel: u8) -> u8 {
    match channel {
        ..=LAST_OF_LOW_BAND => LOW_BAND,
        _ => HIGH_BAND,
    }
}

const PROBE_REQUEST: u8 = 0x40;
const RATES: [u8; 8] = [2, 4, 11, 22, 12, 18, 24, 36];
const MORE_RATES: [u8; 4] = [48, 72, 96, 108];
const HIGH_RATES: [u8; 8] = [12, 18, 24, 36, 48, 72, 96, 108];

/// The frame with which the card calls, and where its parts are. The card
/// writes the name of the network and the channel into it.
fn call(own: [u8; 6]) -> Bytes {
    let frame = Bytes::default()
        .put(&[PROBE_REQUEST, 0, 0, 0])
        .put(&[0xff; 6])
        .put(&own)
        .put(&[0xff; 6])
        .put(&[0; 4]);
    let head = frame.0.len() as u16;
    let low = [&[1, 8][..], &RATES, &[50, 4], &MORE_RATES, &[3, 1, 0]].concat();
    let high = [&[1, 8][..], &HIGH_RATES].concat();
    let (low_at, high_at) = (head, head + low.len() as u16);
    let end = high_at + high.len() as u16;
    let places = [
        (0, head),
        (low_at, low.len() as u16),
        (high_at, high.len() as u16),
        (0, 0),
        (end, 0),
    ];
    places
        .into_iter()
        .fold(Bytes::default(), |bytes, (at, length)| {
            bytes.u16(at).u16(length)
        })
        .put(&frame.0)
        .put(&low)
        .put(&high)
}

/// `name` is a network to call for. `is_joined` lets the card return to its
/// access point in between.
pub fn scan(own: [u8; 6], channels: &[u8], name: &[u8], is_joined: bool) -> Vec<u8> {
    let mut flags = TELL_ALL | TELL_WHEN_DONE | STAY_AS_NEEDED;
    if name.is_empty() {
        flags |= ONLY_LISTEN;
    }
    let (budget, away) = if is_joined { (100, 120) } else { (300, 0) };
    let channels = &channels[..channels.len().min(MAX_CHANNELS)];
    let order = Bytes::default()
        .u32(0)
        .u32(IMPORTANT)
        .u16(flags)
        .zeros(2)
        .put(&[CALLING, CALLING])
        // How many access points the card expects on a channel.
        .put(&[2, 8, 10, 0])
        .u16(budget)
        .all(&[away; 2])
        .all(&[away; 2])
        .u32(IMPORTANT)
        .put(&[LISTENING, LISTENING, 0, 0])
        .until(CHANNELS)
        .put(&[IN_ORDER, channels.len() as u8, 10, 2]);
    let order = channels.iter().fold(order, |order, channel| {
        order
            .u32(u32::from(!name.is_empty()))
            .put(&[*channel, band(*channel), 1, 0])
    });
    order
        .until(TIMES)
        .u16(0)
        .u8(1)
        .until(CALL)
        .put(&call(own).0)
        .until(NAMES)
        .put(&[0, name.len() as u8])
        .put(name)
        .until(LENGTH)
        .0
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::bytes::{u16_at, u32_at};

    const OWN: [u8; 6] = [2, 3, 4, 5, 6, 7];

    #[test]
    fn an_order_has_its_parts_in_place() {
        let order = scan(OWN, &[1, 14, 36], b"", false);
        assert_eq!(order.len(), 1940);
        assert_eq!(u16_at(&order, 8), Some(0x886));
        assert_eq!(order[12..18], [10, 10, 2, 8, 10, 0]);
        assert_eq!(
            (u16_at(&order, 18), u32_at(&order, 20)),
            (Some(300), Some(0))
        );
        assert_eq!((u32_at(&order, 36), order[40]), (Some(6), 110));
        assert_eq!(order[44..48], [0x20, 3, 10, 2]);
        assert_eq!(order[48..56], [0, 0, 0, 0, 1, LOW_BAND, 1, 0]);
        assert_eq!(order[64..72], [0, 0, 0, 0, 36, HIGH_BAND, 1, 0]);
        assert_eq!(order[584..588], [0, 0, 1, 0]);
        assert_eq!(order[NAMES..NAMES + 4], [0; 4]);
    }

    #[test]
    fn a_name_is_called() {
        let order = scan(OWN, &[6], b"Home", true);
        assert_eq!(u16_at(&order, 8), Some(0x86));
        assert_eq!(
            (u16_at(&order, 18), u32_at(&order, 28)),
            (Some(100), Some(120))
        );
        assert_eq!(order[48..53], [1, 0, 0, 0, 6]);
        assert_eq!(order[NAMES..NAMES + 6], *b"\0\x04Home");
        assert_eq!(scan(OWN, &[], &[1; 32], false).len(), LENGTH);
    }

    #[test]
    fn the_call_is_a_whole_frame() {
        let call = call(OWN).0;
        let (places, frame) = call.split_at(20);
        let place = |index: usize| {
            let start = usize::from(u16_at(places, 4 * index).unwrap());
            &frame[start..start + usize::from(u16_at(places, 4 * index + 2).unwrap())]
        };
        assert_eq!(place(0)[10..16], OWN);
        assert_eq!(place(0).len(), 26);
        assert_eq!(place(0)[24..], [0, 0], "an empty name");
        assert_eq!(place(1)[..3], [1, 8, 2]);
        assert_eq!(place(1)[10..12], [50, 4]);
        assert_eq!(place(1)[16..], [3, 1, 0]);
        assert_eq!(place(2)[..3], [1, 8, 12]);
        assert!(place(4).is_empty());
    }
}
