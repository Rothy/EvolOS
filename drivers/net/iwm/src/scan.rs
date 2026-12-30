//! The order for the card to listen on all channels.

use crate::commands::HELPER;
use crate::frames::rate;
use alloc::vec::Vec;
use evolos_intel_wifi::bytes::Bytes;
use evolos_intel_wifi::station::FIRST_OFDM;

/// More channels do not fit into one order.
const MAX_CHANNELS: usize = 40;

const TELL_ALL: u32 = 1 << 0;
/// The card listens and does not call.
const ONLY_LISTEN: u32 = 1 << 1;
const CALL_FOR_NAME: u32 = 1 << 2;
const TELL_WHEN_DONE: u32 = 1 << 3;
const STAY_AS_NEEDED: u32 = 1 << 7;

const LOW_BAND: u32 = 1;
const BEACONS_AND_GROUPS: u32 = 1 << 6 | 1 << 2;
/// The card counts the frames, and Bluetooth has to wait.
const CALL_FLAGS: u32 = 1 << 13 | 1 << 12;
const IMPORTANT: u32 = 2;

const ONE_ROUND: u32 = 1 << 28;
const WITH_NAME: u32 = 1 << 1;

/// Milliseconds on a channel, if the card calls and if it only listens. The
/// others are for channels that the card leaves early and that it stays on.
const TIMES: [u8; 4] = [10, 110, 44, 90];

/// Places in the order.
const NAMES: usize = 56;
const PRIORITY: usize = 736;
const CHANNELS: usize = 764;
const CALL: usize = CHANNELS + 12 * MAX_CHANNELS;
const LENGTH: usize = CALL + 528;

const PROBE_REQUEST: u8 = 0x40;
const RATES: [u8; 8] = [2, 4, 11, 22, 12, 18, 24, 36];
const MORE_RATES: [u8; 4] = [48, 72, 96, 108];
const HIGH_RATES: [u8; 8] = [12, 18, 24, 36, 48, 72, 96, 108];

/// The frame with which the card calls, and where its parts are. The card
/// writes the name of the network into it.
fn call(own: [u8; 6]) -> Bytes {
    let frame = Bytes::default()
        .put(&[PROBE_REQUEST, 0, 0, 0])
        .put(&[0xff; 6])
        .put(&own)
        .put(&[0xff; 6])
        .put(&[0; 4]);
    let head = frame.0.len() as u16;
    let low = [&[1, 8][..], &RATES, &[50, 4], &MORE_RATES].concat();
    let high = [&[1, 8][..], &HIGH_RATES].concat();
    let (low_at, high_at) = (head, head + low.len() as u16);
    let end = high_at + high.len() as u16;
    let places = [
        (0, head),
        (low_at, low.len() as u16),
        (high_at, high.len() as u16),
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

/// `name` is a network to call for. `receiving` has one bit for each path to an
/// antenna. `is_joined` lets the card return to its access point in between.
pub fn scan(own: [u8; 6], channels: &[u8], receiving: u8, name: &[u8], is_joined: bool) -> Vec<u8> {
    let channels = &channels[..channels.len().min(MAX_CHANNELS)];
    let is_calling = !name.is_empty();
    let mode = if is_calling {
        CALL_FOR_NAME
    } else {
        ONLY_LISTEN
    };
    let paths = u16::from(receiving);
    let away = if is_joined { 120 } else { 0 };
    // How to call in each of the two bands.
    let ways = [[CALL_FLAGS, rate(FIRST_OFDM), HELPER.into()]; 2];
    let order = Bytes::default()
        .u32(0)
        .put(&[channels.len() as u8])
        .put(&TIMES)
        .u8(0)
        .u16(paths << 7 | paths << 4 | paths << 1 | 1)
        .u32(TELL_ALL | TELL_WHEN_DONE | STAY_AS_NEEDED | mode)
        .all(&[away, away])
        .u32(LOW_BAND)
        .u32(BEACONS_AND_GROUPS)
        .all(ways.as_flattened())
        .until(NAMES)
        .put(&[0, name.len() as u8])
        .put(name)
        .until(PRIORITY)
        .all(&[IMPORTANT, 1, 0])
        // One plan with one round, and no channel is left out.
        .put(&[0, 0, 1, 1, 0, 0, 0, 0])
        .put(&[0, 0, 1, 0, 0, 0, 1, 0])
        .until(CHANNELS);
    let order = channels.iter().fold(order, |order, channel| {
        let name = if is_calling { WITH_NAME } else { 0 };
        let order = order.u32(ONE_ROUND | name).u16((*channel).into());
        order.u16(1).u32(0)
    });
    order.until(CALL).put(&call(own).0).until(LENGTH).0
}

#[cfg(test)]
mod tests {
    use super::*;
    use evolos_intel_wifi::bytes::{u16_at, u32_at};

    #[test]
    fn an_order_has_its_parts_where_the_card_looks() {
        let own = [2, 0, 0, 0, 0, 1];
        let order = scan(own, &[1, 6, 36], 0b11, b"Home", true);
        assert_eq!(order.len(), 1772);
        assert_eq!(order[4..10], [3, 10, 110, 44, 90, 0]);
        assert_eq!(u16_at(&order, 10), Some(0x1b7));
        assert_eq!(u32_at(&order, 12), Some(0x8d));
        assert_eq!(
            (u32_at(&order, 16), u32_at(&order, 20)),
            (Some(120), Some(120))
        );
        assert_eq!(
            (u32_at(&order, 24), u32_at(&order, 28)),
            (Some(1), Some(0x44))
        );
        assert_eq!(
            (u32_at(&order, 32), u32_at(&order, 44)),
            (Some(0x3000), Some(0x3000))
        );
        assert_eq!((order[40], order[52]), (1, 1));
        assert_eq!(order[56..62], *b"\0\x04Home");
        assert_eq!(
            (u32_at(&order, 736), u32_at(&order, 740)),
            (Some(2), Some(1))
        );
        assert_eq!(
            order[748..764],
            [0, 0, 1, 1, 0, 0, 0, 0, 0, 0, 1, 0, 0, 0, 1, 0]
        );
        let channel = |index: usize| {
            let start = CHANNELS + 12 * index;
            (
                u32_at(&order, start).unwrap(),
                order[start + 4],
                order[start + 6],
            )
        };
        assert_eq!(channel(0), (0x1000_0002, 1, 1));
        assert_eq!(channel(2), (0x1000_0002, 36, 1));
        assert_eq!(channel(3), (0, 0, 0));
        let call = &order[CALL..];
        assert_eq!(
            call[..16],
            [0, 0, 26, 0, 26, 0, 16, 0, 42, 0, 10, 0, 52, 0, 0, 0]
        );
        assert_eq!((call[16], &call[26..32]), (PROBE_REQUEST, &own[..]));
        let listen = scan(own, &[1; 60], 1, b"", false);
        assert_eq!((listen.len(), listen[4]), (1772, 40));
        assert_eq!(u32_at(&listen, 12), Some(0x8b));
        assert_eq!(u32_at(&listen, 16), Some(0));
        assert_eq!(u32_at(&listen, CHANNELS), Some(0x1000_0000));
    }
}
