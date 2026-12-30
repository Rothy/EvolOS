//! Frames in the air, as IEEE 802.11 and the card have them, and what the
//! network of this PC makes of them.

use crate::bytes::u16_at;
use crate::station::{COUNTERS, HeldKey};
use alloc::vec::Vec;
use evolos_protocol::{MAX_FRAME, RadioKeyKind};

pub const HEADER: usize = 24;
const ETHERNET: usize = 14;
/// In front of the content of data frames, followed by the type.
const TYPED: [u8; 6] = [0xaa, 0xaa, 3, 0, 0, 0];
const KEYS: u16 = 0x888e;

/// In the first two bytes of a frame.
const KIND: u8 = 0x0c;
const MANAGEMENT: u8 = 0;
const DATA: u8 = 0x08;
const EMPTY: u8 = 0x40;
const HAS_CLASS: u8 = 0x80;
const TO_ACCESS_POINT: u8 = 0x01;
const FROM_ACCESS_POINT: u8 = 0x02;
const IN_PIECES: u8 = 0x04;
const AGAIN: u8 = 0x08;
pub const PROTECTED: u8 = 0x40;
const LONGER_HEADER: u8 = 0x80;

/// What the card says about a frame.
const IS_WHOLE: u32 = 1 << 0 | 1 << 1;
const IS_PROVEN: u32 = 1 << 6;
const IS_REPLAY: u32 = 1 << 7;
const PROTECTION: u32 = 7 << 8;
const BY_AES: u32 = 2 << 8;
const BY_INTEGRITY_KEY: u32 = 6 << 8;
const IS_OPENED: u32 = 1 << 11;

/// In front of encrypted content: the number of the frame and of the key.
const NUMBER: usize = 8;
const LONG_NUMBER: u8 = 0x20;

/// A frame that arrived, already opened by the card.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Frame {
    pub channel: u8,
    /// In dBm.
    pub signal: i8,
    pub card_time: u32,
    pub bytes: Vec<u8>,
    /// The bytes before the content.
    head: usize,
    /// The number of the key, and of the frame with that key.
    opened: Option<(u8, u64)>,
    /// The integrity key proves it.
    is_proven: bool,
}

/// What a data frame has for this PC.
#[derive(Debug, PartialEq, Eq)]
pub enum Content {
    Keys(Vec<u8>),
    Ethernet(Vec<u8>),
}

/// The signal in dBm, from what each antenna heard. 0 stands for nothing.
pub fn strength(energies: &[u8]) -> i8 {
    let heard = energies.iter().filter(|energy| **energy != 0).min();
    heard.map_or(i8::MIN, |energy| 0i8.saturating_sub_unsigned(*energy))
}

/// A frame as the card hands it over.
pub struct Heard<'a> {
    pub status: u32,
    pub channel: u8,
    /// In dBm.
    pub signal: i8,
    pub card_time: u32,
    pub bytes: &'a [u8],
    /// Two bytes fill the header up to a multiple of 4.
    pub has_gap: bool,
}

impl Frame {
    /// Reads a frame that is of any use to this PC.
    pub fn read(heard: Heard) -> Option<Frame> {
        let status = heard.status;
        let mut bytes = heard.bytes.to_vec();
        let &[kind, flags, ..] = bytes.first_chunk::<HEADER>()?;
        let is_data = kind & KIND == DATA;
        let is_known = match is_data {
            true => flags & 3 == FROM_ACCESS_POINT && kind & EMPTY == 0,
            false => kind & KIND == MANAGEMENT,
        };
        let in_pieces = flags & IN_PIECES != 0 || bytes[22] & 0xf != 0;
        let is_odd = flags & LONGER_HEADER != 0;
        if status & IS_WHOLE != IS_WHOLE || !is_known || in_pieces || is_odd {
            return None;
        }
        let head = match is_data && kind & HAS_CLASS != 0 {
            true => HEADER + 2,
            false => HEADER,
        };
        if heard.has_gap {
            let is_encrypted = status & PROTECTION == BY_AES;
            let gap = head + if is_encrypted { NUMBER } else { 0 };
            bytes.get(gap..gap + 2)?;
            bytes.drain(gap..gap + 2);
        }
        bytes.get(..head)?;
        let mut opened = None;
        if flags & PROTECTED != 0 {
            let is_opened = status & (PROTECTION | IS_OPENED | IS_PROVEN);
            let number: [u8; NUMBER] = *bytes.get(head..)?.first_chunk()?;
            let [a, b, _, id, c, d, e, f] = number;
            if is_opened != BY_AES | IS_OPENED | IS_PROVEN || id & LONG_NUMBER == 0 {
                return None;
            }
            let count = u64::from_le_bytes([a, b, c, d, e, f, 0, 0]);
            opened = Some((id >> 6, count));
            bytes.drain(head..head + NUMBER);
        }
        let proof = status & (PROTECTION | IS_PROVEN | IS_REPLAY);
        Some(Frame {
            channel: heard.channel,
            signal: heard.signal,
            card_time: heard.card_time,
            bytes,
            head,
            opened,
            is_proven: proof == BY_INTEGRITY_KEY | IS_PROVEN,
        })
    }

    pub fn is_data(&self) -> bool {
        self.bytes[0] & KIND == DATA
    }

    /// Beacons and the answers to calls. All of them tell about a network.
    pub fn is_about_network(&self) -> bool {
        matches!(self.bytes[0], 0x80 | 0x50)
    }

    pub fn is_beacon(&self) -> bool {
        self.bytes[0] == 0x80
    }

    pub fn content(&self) -> &[u8] {
        &self.bytes[self.head..]
    }

    fn receiver(&self) -> &[u8] {
        &self.bytes[4..10]
    }

    fn is_for_all(&self) -> bool {
        self.bytes[4] & 1 != 0
    }

    pub fn is_for(&self, own: [u8; 6]) -> bool {
        self.is_for_all() || self.receiver() == own
    }

    pub fn is_from(&self, access_point: [u8; 6]) -> bool {
        self.bytes[10..16] == access_point
    }

    /// Each class of data counts on its own, and so do management frames.
    fn class(&self) -> usize {
        match (self.is_data(), self.head > HEADER) {
            (true, true) => usize::from(self.bytes[HEADER] & 0xf),
            (true, false) => 0,
            (false, _) => COUNTERS - 1,
        }
    }

    /// Whether the frame is protected by a key of the connection. Nothing for
    /// a frame that came before, or with a wrong key.
    pub fn check(&self, keys: &mut [HeldKey]) -> Option<bool> {
        let Some((id, number)) = self.opened else {
            let has_key = keys.iter().any(|key| key.kind == RadioKeyKind::Integrity);
            return Some(self.is_proven && has_key && self.is_for_all());
        };
        let kind = match self.is_for_all() {
            true => RadioKeyKind::Group,
            false => RadioKeyKind::Pairwise,
        };
        let mut keys = keys.iter_mut();
        let key = keys.find(|key| (key.kind, key.id) == (kind, id))?;
        let last = &mut key.last[self.class()];
        if number <= *last {
            return None;
        }
        *last = number;
        Some(true)
    }

    /// Whether the access point sent this frame twice.
    pub fn is_again(&self, last: &mut [Option<u16>; COUNTERS]) -> bool {
        if self.is_for_all() || self.opened.is_some() {
            return false;
        }
        let number = u16_at(&self.bytes, 22);
        let last = core::mem::replace(&mut last[self.class()], number);
        self.bytes[1] & AGAIN != 0 && last == number
    }

    pub fn unpack(&self, own: [u8; 6]) -> Option<Content> {
        let source = &self.bytes[16..22];
        let (start, rest) = self.content().split_first_chunk::<8>()?;
        // What this PC sent to all comes back from the access point.
        if start[..6] != TYPED || source == own {
            return None;
        }
        let kind = [start[6], start[7]];
        if u16::from_be_bytes(kind) == KEYS {
            return Some(Content::Keys(rest.into()));
        }
        let mut frame = [self.receiver(), source, &kind, rest].concat();
        // Some cards leave their proof at the end.
        frame.truncate(MAX_FRAME);
        Some(Content::Ethernet(frame))
    }
}

/// The header and the content of a data frame for the access point.
pub fn pack(
    ethernet: &[u8],
    own: [u8; 6],
    access_point: [u8; 6],
    is_protected: bool,
) -> Option<([u8; HEADER], Vec<u8>)> {
    let (head, content) = ethernet.split_first_chunk::<ETHERNET>()?;
    let kind = u16::from_be_bytes([head[12], head[13]]);
    if kind < 0x600 {
        return None;
    }
    let flags = if is_protected { PROTECTED } else { 0 };
    let mut header = [0; HEADER];
    header[0] = DATA;
    header[1] = TO_ACCESS_POINT | flags;
    header[4..10].copy_from_slice(&access_point);
    header[10..16].copy_from_slice(&own);
    header[16..22].copy_from_slice(&head[..6]);
    Some((header, [&TYPED, &head[12..], content].concat()))
}

/// The frame about keys as Ethernet has it.
pub fn about_keys(content: &[u8], own: [u8; 6], access_point: [u8; 6]) -> Vec<u8> {
    [&access_point[..], &own, &KEYS.to_be_bytes(), content].concat()
}

/// How the card has to send a frame.
#[derive(Clone, Copy, Default)]
pub struct Way {
    /// The place of the rate in the row that starts with 1 Mbit/s. Otherwise
    /// the card picks one.
    pub rate: Option<usize>,
    pub is_urgent: bool,
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::fake::{OTHER, OWN, POINT, frame};

    const ALL: [u8; 6] = [0xff; 6];
    const OPENED: u32 = IS_WHOLE | BY_AES | IS_OPENED | IS_PROVEN;

    fn read(status: u32, bytes: &[u8]) -> Option<Frame> {
        with_gap(status, bytes, false)
    }

    fn with_gap(status: u32, bytes: &[u8], has_gap: bool) -> Option<Frame> {
        Frame::read(Heard {
            status,
            channel: 6,
            signal: -60,
            card_time: 1234,
            bytes,
            has_gap,
        })
    }

    fn typed(kind: u16, content: &[u8]) -> Vec<u8> {
        [&TYPED[..], &kind.to_be_bytes(), content].concat()
    }

    fn numbered(id: u8, number: u8, content: &[u8]) -> Vec<u8> {
        [&[number, 0, 0, id << 6 | LONG_NUMBER, 0, 0, 0, 0], content].concat()
    }

    fn key(kind: RadioKeyKind, id: u8) -> HeldKey {
        HeldKey {
            kind,
            id,
            last: [3; COUNTERS],
        }
    }

    #[test]
    fn a_beacon_is_read() {
        let beacon = frame([0x80, 0], ALL, 1, b"body");
        let heard = read(IS_WHOLE, &beacon).unwrap();
        assert_eq!((heard.channel, heard.signal), (6, -60));
        assert_eq!((heard.card_time, heard.content()), (1234, &b"body"[..]));
        assert!(heard.is_beacon() && heard.is_from(POINT) && heard.is_for(OWN));
        for length in 0..HEADER {
            assert_eq!(read(IS_WHOLE, &beacon[..length]), None);
        }
        assert_eq!(strength(&[0, 0]), -128);
        assert_eq!(strength(&[70, 50]), -50);
        assert_eq!(strength(&[200, 0]), -128);
    }

    #[test]
    fn what_is_of_no_use_is_dropped() {
        let good = frame([DATA, 2], OWN, 1, &typed(0x800, b"x"));
        assert!(read(IS_WHOLE, &good).is_some());
        assert_eq!(read(1, &good), None);
        for (start, number) in [
            ([0xb4, 0], 1),
            ([DATA, 0], 1),
            ([DATA, 3], 1),
            ([DATA | EMPTY, 2], 1),
            ([DATA, 2 | IN_PIECES], 1),
            ([DATA, 2 | LONGER_HEADER], 1),
        ] {
            assert_eq!(
                read(IS_WHOLE, &frame(start, OWN, number, b"12345678")),
                None
            );
        }
        let mut piece = good.clone();
        piece[22] |= 1;
        assert_eq!(read(IS_WHOLE, &piece), None);
        let short = frame([DATA | HAS_CLASS, 2], OWN, 1, &[5]);
        assert_eq!(read(IS_WHOLE, &short), None, "half a class");
    }

    #[test]
    fn data_becomes_a_frame_of_the_network() {
        let heard = read(IS_WHOLE, &frame([DATA, 2], OWN, 1, &typed(0x800, b"hi"))).unwrap();
        let expected = [&OWN[..], &OTHER, &[8, 0], b"hi"].concat();
        assert_eq!(heard.unpack(OWN), Some(Content::Ethernet(expected)));
        assert_eq!(heard.unpack(OTHER), None, "the own frame comes back");
        let keys = read(IS_WHOLE, &frame([DATA, 2], OWN, 1, &typed(KEYS, b"key"))).unwrap();
        assert_eq!(keys.unpack(OWN), Some(Content::Keys(b"key".into())));
        for content in [&b""[..], b"1234567", b"12345678"] {
            let odd = read(IS_WHOLE, &frame([DATA, 2], OWN, 1, content)).unwrap();
            assert_eq!(odd.unpack(OWN), None);
        }
    }

    #[test]
    fn the_gap_and_the_number_go_away() {
        let mut content = vec![4, 0];
        content.extend(numbered(0, 9, &[0xee, 0xee]));
        content.extend(typed(0x800, b"hi"));
        let bytes = frame([DATA | HAS_CLASS, 2 | PROTECTED], OWN, 1, &content);
        let heard = with_gap(OPENED, &bytes, true).unwrap();
        assert_eq!((heard.opened, heard.class()), (Some((0, 9)), 4));
        assert_eq!(heard.content(), typed(0x800, b"hi"));
        let plain = [&[0, 0, 0xee, 0xee][..], &typed(0x800, b"hi")].concat();
        let bytes = frame([DATA | HAS_CLASS, 2], OWN, 1, &plain);
        let heard = with_gap(IS_WHOLE, &bytes, true).unwrap();
        assert_eq!(heard.content(), typed(0x800, b"hi"));
        let bytes = frame([DATA, 2], OWN, 1, &[1]);
        assert_eq!(with_gap(IS_WHOLE, &bytes, true), None);
    }

    #[test]
    fn only_opened_frames_count_as_protected() {
        let bytes = |id| frame([DATA, 2 | PROTECTED], OWN, 1, &numbered(id, 4, b"12345678"));
        assert!(read(OPENED, &bytes(0)).is_some());
        for missing in [IS_OPENED, IS_PROVEN, BY_AES] {
            assert_eq!(read(OPENED & !missing, &bytes(0)), None);
        }
        let mut short = bytes(0);
        short[HEADER + 3] = 0;
        assert_eq!(read(OPENED, &short), None);
        let mut keys = [key(RadioKeyKind::Pairwise, 0), key(RadioKeyKind::Group, 1)];
        let heard = read(OPENED, &bytes(0)).unwrap();
        assert_eq!(heard.check(&mut keys), Some(true));
        assert_eq!(heard.check(&mut keys), None, "the same number again");
        assert_eq!(read(OPENED, &bytes(1)).unwrap().check(&mut keys), None);
        assert_eq!(heard.check(&mut []), None);
        let to_all = frame([DATA, 2 | PROTECTED], ALL, 1, &numbered(1, 4, b"12345678"));
        assert_eq!(read(OPENED, &to_all).unwrap().check(&mut keys), Some(true));
        let old = frame([DATA, 2 | PROTECTED], ALL, 1, &numbered(1, 3, b"12345678"));
        assert_eq!(read(OPENED, &old).unwrap().check(&mut keys), None);
    }

    #[test]
    fn a_farewell_to_all_needs_the_integrity_key() {
        let proven = IS_WHOLE | BY_INTEGRITY_KEY | IS_PROVEN;
        let farewell = frame([0xc0, 0], ALL, 1, &[3, 0]);
        let mut keys = [key(RadioKeyKind::Integrity, 4)];
        let check = |status, keys: &mut [HeldKey]| read(status, &farewell).unwrap().check(keys);
        assert_eq!(check(proven, &mut keys), Some(true));
        assert_eq!(check(proven | IS_REPLAY, &mut keys), Some(false));
        assert_eq!(check(IS_WHOLE, &mut keys), Some(false));
        assert_eq!(check(proven, &mut []), Some(false));
    }

    #[test]
    fn a_repeated_frame_is_seen() {
        let mut last = [None; COUNTERS];
        let heard = |start, number| read(IS_WHOLE, &frame(start, OWN, number, b"12")).unwrap();
        assert!(
            !heard([0xb0, AGAIN], 5).is_again(&mut last),
            "the first was lost"
        );
        assert!(heard([0xb0, AGAIN], 5).is_again(&mut last));
        assert!(!heard([0xb0, 0], 5).is_again(&mut last));
        assert!(
            !heard([DATA, 2 | AGAIN], 5).is_again(&mut last),
            "another class"
        );
        assert!(!heard([0xb0, AGAIN], 6).is_again(&mut last));
    }

    #[test]
    fn a_frame_of_the_network_becomes_data() {
        let ethernet = [&OTHER[..], &OWN, &[8, 0], b"hi"].concat();
        let (header, content) = pack(&ethernet, OWN, POINT, true).unwrap();
        assert_eq!(header[..4], [DATA, 0x41, 0, 0]);
        assert_eq!((&header[4..10], &header[10..16]), (&POINT[..], &OWN[..]));
        assert_eq!(
            (&header[16..22], content),
            (&OTHER[..], typed(0x800, b"hi"))
        );
        assert_eq!(pack(&ethernet, OWN, POINT, false).unwrap().0[1], 1);
        assert!(pack(&ethernet[..13], OWN, POINT, false).is_none());
        let old = [&OTHER[..], &OWN, &[0, 2], b"hi"].concat();
        assert!(pack(&old, OWN, POINT, false).is_none());
        let keys = about_keys(b"key", OWN, POINT);
        let (_, content) = pack(&keys, OWN, POINT, false).unwrap();
        assert_eq!(content, typed(KEYS, b"key"));
    }
}
