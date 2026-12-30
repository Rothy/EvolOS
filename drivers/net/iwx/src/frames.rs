//! Frames as these cards have them.

use alloc::vec::Vec;
use evolos_intel_wifi::bytes::{Bytes, u16_at, u32_at};
use evolos_intel_wifi::frames::{Frame, HEADER, Heard, PROTECTED, Way, strength};
use evolos_intel_wifi::station::FIRST_OFDM;

const HAS_GAP: u8 = 0x20;
const WAS_JOINED: u8 = 0x40;

const IS_OFDM: u32 = 1 << 8;
const FIRST_ANTENNA: u32 = 1 << 14;

/// Reads what the card says about a frame, and the frame behind it.
pub fn read(data: &[u8], is_new: bool) -> Option<Frame> {
    let (start, about) = if is_new { (64, 40) } else { (48, 32) };
    let length = usize::from(u16_at(data, 0)?);
    let marks = *data.get(3)?;
    if marks & WAS_JOINED != 0 {
        return None;
    }
    let bytes = data.get(start..)?.get(..length)?;
    Frame::read(Heard {
        status: u32_at(data, 12)?,
        channel: data[about + 2],
        signal: strength(&data[about..about + 2]),
        card_time: u32_at(data, about + 4)?,
        bytes,
        has_gap: marks & HAS_GAP != 0,
    })
}

/// A place in the row of all rates, as the card wants it.
fn rate(place: usize) -> u32 {
    let rate = match place.checked_sub(FIRST_OFDM) {
        Some(place) => place as u32 | IS_OFDM,
        None => place as u32,
    };
    rate | FIRST_ANTENNA
}

/// What the card has to know about a frame, with the header.
pub fn describe(is_new: bool, header: &[u8; HEADER], content: usize, way: Way) -> Vec<u8> {
    const FIXED_RATE: u32 = 1 << 0;
    const NOT_ENCRYPTED: u32 = 1 << 1;
    const URGENT: u32 = 1 << 2;
    const HEADER_WORDS: u32 = (HEADER as u32 / 2) << 8;
    let flag = |is_set: bool, bit| if is_set { bit } else { 0 };
    let flags = flag(way.rate.is_some(), FIXED_RATE)
        | flag(header[1] & PROTECTED == 0, NOT_ENCRYPTED)
        | flag(way.is_urgent, URGENT);
    let command = Bytes::default().u16((HEADER + content) as u16);
    let command = match is_new {
        true => command.u16(flags as u16).u32(HEADER_WORDS),
        false => command.u16(HEADER_WORDS as u16).u32(flags),
    };
    let command = command.zeros(8).u32(way.rate.map_or(0, rate));
    let gap = if is_new { 8 } else { 0 };
    command.zeros(gap).put(header).0
}

#[cfg(test)]
pub mod tests {
    use super::*;
    use evolos_intel_wifi::fake::{OWN, POINT, frame};

    /// What the card tells for a frame.
    pub fn received(is_new: bool, marks: u8, status: u32, frame: &[u8]) -> Vec<u8> {
        let (start, about) = if is_new { (64, 40) } else { (48, 32) };
        let packet = Bytes::default().u16(frame.len() as u16).put(&[0, marks]);
        let packet = packet.until(12).u32(status).until(about);
        let packet = packet.put(&[60, 0, 6, 0]).u32(1234);
        packet.until(start).put(frame).put(&[7; 4]).0
    }

    #[test]
    fn old_and_new_cards_tell_the_same() {
        let beacon = frame([0x80, 0], [0xff; 6], 1, b"body");
        for is_new in [false, true] {
            let data = received(is_new, 0, 3, &beacon);
            let heard = read(&data, is_new).unwrap();
            assert_eq!((heard.channel, heard.signal), (6, -60));
            assert_eq!((heard.card_time, heard.content()), (1234, &b"body"[..]));
            assert!(heard.is_beacon() && heard.is_from(POINT) && heard.is_for(OWN));
            for length in 0..data.len() - 4 {
                assert_eq!(read(&data[..length], is_new), None);
            }
            assert_eq!(
                read(&received(is_new, WAS_JOINED, 3, &beacon), is_new),
                None
            );
            let gap = received(is_new, HAS_GAP, 3, &beacon);
            assert_eq!(read(&gap, is_new).unwrap().content(), b"dy");
        }
    }

    #[test]
    fn rates_have_the_numbers_of_the_card() {
        assert_eq!(rate(2), 2 | FIRST_ANTENNA);
        assert_eq!(rate(4), IS_OFDM | FIRST_ANTENNA);
        assert_eq!(rate(6), 2 | IS_OFDM | FIRST_ANTENNA);
    }

    #[test]
    fn the_card_learns_how_to_send() {
        let mut header = [0; HEADER];
        header[0] = 8;
        let way = Way {
            rate: Some(4),
            is_urgent: true,
        };
        let old = describe(false, &header, 100, way);
        assert_eq!((old.len(), u16_at(&old, 0)), (20 + HEADER, Some(124)));
        assert_eq!((u16_at(&old, 2), u32_at(&old, 4)), (Some(0xc00), Some(7)));
        assert_eq!((u32_at(&old, 16), old[20]), (Some(0x4100), 8));
        header[1] = PROTECTED;
        let new = describe(true, &header, 100, Way::default());
        assert_eq!((new.len(), u16_at(&new, 2)), (28 + HEADER, Some(0)));
        assert_eq!((u32_at(&new, 4), new[28]), (Some(0xc00), 8));
    }
}
