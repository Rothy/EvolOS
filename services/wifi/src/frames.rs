//! Management frames, as IEEE 802.11-2020 has them in 9.3.3 and 9.4.

use alloc::vec::Vec;

pub type Address = [u8; 6];
pub const EVERYBODY: Address = [0xff; 6];

pub const ASSOCIATION_REQUEST: u8 = 0;
pub const ASSOCIATION_RESPONSE: u8 = 1;
pub const PROBE_RESPONSE: u8 = 5;
pub const BEACON: u8 = 8;
pub const DISASSOCIATION: u8 = 10;
pub const AUTHENTICATION: u8 = 11;
pub const DEAUTHENTICATION: u8 = 12;
pub const ACTION: u8 = 13;

const HEADER: usize = 24;
const PROTECTED: u8 = 0x40;
/// Four more bytes follow the header.
const ORDER: u8 = 0x80;

/// The IDs of the elements.
pub const NAME: u8 = 0;
pub const RATES: u8 = 1;
pub const CHANNEL: u8 = 3;
pub const OLD_STATIONS: u8 = 42;
pub const RSN: u8 = 48;
pub const MORE_RATES: u8 = 50;
pub const TIMEOUT: u8 = 56;
pub const HT_OPERATION: u8 = 61;
pub const VENDOR: u8 = 221;
pub const RSN_MORE: u8 = 244;
pub const EXTENSION: u8 = 255;

#[derive(Debug, PartialEq, Eq)]
pub struct Frame<'a> {
    pub kind: u8,
    pub to: Address,
    pub from: Address,
    pub access_point: Address,
    pub body: &'a [u8],
}

impl<'a> Frame<'a> {
    /// Reads management frames only.
    pub fn read(frame: &'a [u8]) -> Option<Self> {
        let (header, mut body) = frame.split_first_chunk::<HEADER>()?;
        if header[0] & 0x0f != 0 {
            return None;
        }
        if header[1] & ORDER != 0 {
            body = body.get(4..)?;
        }
        let address = |at: usize| header[at..at + 6].try_into().expect("6 bytes");
        Some(Self {
            kind: header[0] >> 4,
            to: address(4),
            from: address(10),
            access_point: address(16),
            body,
        })
    }
}

/// A frame from this PC to its access point.
pub fn write(kind: u8, own: Address, access_point: Address, safe: bool, body: &[u8]) -> Vec<u8> {
    let control = [kind << 4, if safe { PROTECTED } else { 0 }, 0, 0];
    [
        &control,
        &access_point[..],
        &own,
        &access_point,
        &[0; 2],
        body,
    ]
    .concat()
}

/// ID and content of each element. It ends where one is cut off.
pub fn elements(mut body: &[u8]) -> impl Iterator<Item = (u8, &[u8])> {
    core::iter::from_fn(move || {
        let (&[id, length], rest) = body.split_first_chunk::<2>()?;
        let (content, rest) = rest.split_at_checked(usize::from(length))?;
        body = rest;
        Some((id, content))
    })
}

pub fn element(id: u8, content: &[u8]) -> Vec<u8> {
    [&[id, content.len() as u8], content].concat()
}

/// Reads 16 bits at this place.
pub fn number(body: &[u8], at: usize) -> Option<u16> {
    let bytes = body.get(at..at + 2)?;
    Some(u16::from_le_bytes(bytes.try_into().ok()?))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_frame_keeps_its_parts() {
        let (own, access_point) = ([1; 6], [2; 6]);
        let bytes = write(AUTHENTICATION, own, access_point, false, &[7, 8]);
        assert_eq!(bytes[..4], [0xb0, 0, 0, 0]);
        let frame = Frame::read(&bytes).unwrap();
        assert_eq!(frame.kind, AUTHENTICATION);
        assert_eq!((frame.to, frame.from), (access_point, own));
        assert_eq!(frame.access_point, access_point);
        assert_eq!(frame.body, [7, 8]);
        assert_eq!(write(ACTION, own, access_point, true, &[])[1], PROTECTED);
    }

    #[test]
    fn other_frames_are_nothing() {
        let bytes = write(BEACON, [1; 6], [2; 6], false, &[5; 6]);
        assert!(Frame::read(&bytes[..23]).is_none());
        let changed = |at: usize, value| {
            let mut changed = bytes.clone();
            changed[at] = value;
            changed
        };
        assert!(Frame::read(&changed(0, 0x88)).is_none(), "data");
        assert!(Frame::read(&changed(0, 0x81)).is_none(), "another version");
        assert_eq!(Frame::read(&changed(1, ORDER)).unwrap().body, [5; 2]);
        assert!(Frame::read(&changed(1, ORDER)[..27]).is_none());
    }

    #[test]
    fn elements_end_where_they_are_cut() {
        let body = [&element(NAME, b"Home")[..], &[RATES, 3, 1, 2]].concat();
        let read: Vec<_> = elements(&body).collect();
        assert_eq!(read, [(NAME, &b"Home"[..])]);
        assert_eq!(elements(&[]).count(), 0);
        assert_eq!(elements(&[1]).count(), 0);
        assert_eq!(elements(&[1, 0]).next(), Some((1, &[][..])));
    }

    #[test]
    fn numbers_stay_inside() {
        assert_eq!(number(&[1, 2, 3], 1), Some(0x0302));
        assert_eq!(number(&[1, 2, 3], 2), None);
    }
}
