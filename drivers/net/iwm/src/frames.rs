//! Frames as these cards have them.

use alloc::vec::Vec;
use evolos_intel_wifi::bytes::{Bytes, u16_at, u32_at};
use evolos_intel_wifi::frames::{Frame, HEADER, Heard, PROTECTED, Way, strength};
use evolos_intel_wifi::station::{FIRST_OFDM, common_rates, safe_rate};
use evolos_protocol::Station;

const KIND: u8 = 0x0c;
const DATA: u8 = 0x08;
/// The first byte of the frames that ask to join.
const JOINING: [u8; 2] = [0x00, 0x20];

const IS_CCK: u32 = 1 << 9;
pub const FIRST_ANTENNA: u32 = 1 << 14;
/// How the card names the rates, from 1 to 54 Mbit/s.
const RATES: [u32; 12] = [10, 20, 55, 110, 13, 15, 5, 7, 9, 11, 1, 3];

/// The bytes of the key number in front of the content, and of the proof
/// behind it.
const NUMBER: usize = 8;
const PROOF: usize = 8;
/// The checksum and the mark between two frames.
const AROUND: usize = 8;

/// A place in the row of all rates, as the card wants it.
pub fn rate(place: usize) -> u32 {
    let kind = if place < FIRST_OFDM { IS_CCK } else { 0 };
    RATES[place] | kind | FIRST_ANTENNA
}

/// What the card says about the radio before it hands over a frame.
#[derive(Clone, Copy)]
pub struct Signal {
    channel: u8,
    strength: i8,
    card_time: u32,
}

impl Signal {
    pub fn read(data: &[u8]) -> Option<Signal> {
        const MOST_VALUES: u8 = 20;
        let is_known = *data.get(1)? <= MOST_VALUES;
        let signal = Signal {
            channel: u16_at(data, 22)?.try_into().ok()?,
            strength: strength(data.get(28..31)?),
            card_time: u32_at(data, 4)?,
        };
        is_known.then_some(signal)
    }

    /// Reads the frame. What the card says about it is behind it.
    pub fn frame(self, data: &[u8]) -> Option<Frame> {
        let length = usize::from(u16_at(data, 0)?);
        Frame::read(Heard {
            status: u32_at(data, 4 + length)?,
            channel: self.channel,
            signal: self.strength,
            card_time: self.card_time,
            bytes: &data[4..4 + length],
            has_gap: false,
        })
    }
}

/// The key for everything that this PC sends.
pub struct SendingKey {
    pub id: u8,
    pub key: [u8; 16],
    /// Each number is only used once with a key.
    pub last: u64,
}

impl SendingKey {
    /// The next number, as it stands in front of the content.
    fn number(&mut self) -> [u8; NUMBER] {
        const LONG_NUMBER: u8 = 0x20;
        self.last += 1;
        let [a, b, c, d, e, f, _, _] = self.last.to_le_bytes();
        [a, b, 0, self.id << 6 | LONG_NUMBER, c, d, e, f]
    }
}

/// A frame for the ring.
pub struct Outgoing {
    /// What the card has to know, with the header.
    pub head: Vec<u8>,
    pub content: Vec<u8>,
    /// The length in the air, in units of 4 bytes.
    pub words: u16,
}

/// `tries` is where the card notes how often it tried. Without a key, there is
/// nothing for a frame that has to be encrypted.
pub fn prepare(
    header: &[u8; HEADER],
    content: &[u8],
    way: Way,
    (is_protected, tries): (bool, u64),
    key: Option<&mut SendingKey>,
) -> Option<Outgoing> {
    const WANTS_PROTECTION: u32 = 1 << 0;
    const WANTS_ANSWER: u32 = 1 << 3;
    const RATE_OF_STATION: u32 = 1 << 4;
    const WITHOUT_BLUETOOTH: u32 = 1 << 12;
    const CARD_COUNTS: u32 = 1 << 13;
    const BY_AES: u8 = 2;
    const MANAGEMENT_TRAFFIC: u8 = 8;
    let is_data = header[0] & KIND == DATA;
    let flag = |is_set: bool, bit| if is_set { bit } else { 0 };
    let flags = WITHOUT_BLUETOOTH
        | CARD_COUNTS
        | flag(header[4] & 1 == 0, WANTS_ANSWER)
        | flag(way.rate.is_none(), RATE_OF_STATION)
        | flag(is_data && is_protected, WANTS_PROTECTION);
    let is_encrypted = header[1] & PROTECTED != 0;
    let (content, security, secret) = match is_encrypted {
        true => {
            let key = key?;
            ([&key.number(), content].concat(), BY_AES, key.key)
        }
        false => (content.to_vec(), 0, [0; 16]),
    };
    let length = HEADER + content.len();
    let (tries_of_data, traffic) = match is_data {
        true => (7, 0),
        false => (3, MANAGEMENT_TRAFFIC),
    };
    // Milliseconds that the card stays awake for an answer.
    let patience = match is_data {
        true => 0,
        false if JOINING.contains(&header[0]) => 3,
        false => 2,
    };
    let head = Bytes::default()
        .u16(length as u16)
        .u16(0)
        .u32(flags)
        .u32(0)
        .u32(way.rate.map_or(0, rate))
        .put(&[0, security, 0, 0])
        .put(&secret)
        .all(&[0, u32::MAX, tries as u32])
        .put(&[(tries >> 32) as u8 & 0xf, 3, tries_of_data, traffic])
        .u16(patience)
        .u16(0)
        .put(header);
    let proof = if is_encrypted { PROOF } else { 0 };
    let words = (length + proof + AROUND).div_ceil(4) as u16;
    Some(Outgoing {
        head: head.0,
        content,
        words,
    })
}

/// The rates for data: the fastest first. The card goes down this list as long
/// as nobody answers.
pub fn rates(station: &Station) -> Vec<u8> {
    const COUNT: usize = 16;
    const PROTECT: u8 = 1 << 0;
    const ONE_ANTENNA: u8 = 1;
    const TWO_ANTENNAS: u8 = 3;
    /// Microseconds for frames in one go, and how many of them.
    const LONGEST: u16 = 4000;
    const MOST: u8 = 63;
    let common = common_rates(station);
    let mut places: Vec<usize> = (0..RATES.len()).rev().collect();
    places.retain(|place| common >> place & 1 != 0);
    let slowest = places.last().copied().unwrap_or(safe_rate(station));
    places.resize(COUNT, slowest);
    let command = Bytes::default()
        .put(&[0, 0, 0, 0])
        .put(&[if station.protect { PROTECT } else { 0 }, 0])
        .put(&[ONE_ANTENNA, TWO_ANTENNAS, 0, 0, 0, 0])
        .u16(LONGEST)
        .put(&[3, MOST])
        .u32(0);
    let command = places.into_iter().map(rate).fold(command, Bytes::u32);
    command.u32(0).0
}

#[cfg(test)]
pub mod tests {
    use super::*;
    use evolos_intel_wifi::fake::{OWN, POINT, frame, station};

    /// What the card tells before a frame, and with it.
    pub fn received(status: u32, frame: &[u8]) -> [Vec<u8>; 2] {
        let signal = Bytes::default().put(&[0, 8, 0, 0]).u32(1234);
        let signal = signal.until(22).u16(6).until(28).put(&[60, 0, 70]);
        let packet = Bytes::default().u16(frame.len() as u16).u16(0);
        [signal.until(68).0, packet.put(frame).u32(status).0]
    }

    #[test]
    fn a_frame_comes_in_two_packets() {
        let beacon = frame([0x80, 0], [0xff; 6], 1, b"body");
        let [about, data] = received(3, &beacon);
        let signal = Signal::read(&about).unwrap();
        let heard = signal.frame(&data).unwrap();
        assert_eq!((heard.channel, heard.signal), (6, -60));
        assert_eq!((heard.card_time, heard.content()), (1234, &b"body"[..]));
        assert!(heard.is_beacon() && heard.is_from(POINT) && heard.is_for(OWN));
        for length in 0..data.len() {
            assert_eq!(signal.frame(&data[..length]), None);
        }
        for length in 0..31 {
            assert!(Signal::read(&about[..length]).is_none());
        }
        let mut odd = about;
        odd[1] = 21;
        assert!(Signal::read(&odd).is_none());
    }

    #[test]
    fn rates_have_the_names_of_the_card() {
        assert_eq!(rate(0), 10 | IS_CCK | FIRST_ANTENNA);
        assert_eq!(rate(FIRST_OFDM), 13 | FIRST_ANTENNA);
        assert_eq!(rate(11), 3 | FIRST_ANTENNA);
        // 1, 2, 6 and 54 Mbit/s.
        let list = rates(&station(6));
        let at = |index: usize| u32_at(&list, 20 + 4 * index);
        assert_eq!((list.len(), list[4], list[6]), (88, 0, 1));
        let expected = [11, 4, 1, 0, 0].map(|place| Some(rate(place)));
        assert_eq!([0, 1, 2, 3, 15].map(at), expected);
        let list = rates(&station(36));
        assert_eq!(u32_at(&list, 80), Some(rate(4)), "no slow ones there");
    }

    #[test]
    fn the_card_learns_how_to_send() {
        let mut header = [0; HEADER];
        header[0] = 0xb0;
        let way = Way {
            rate: Some(4),
            is_urgent: false,
        };
        let tries = 0x3_4567_89ac;
        let plain = prepare(&header, &[5; 6], way, (true, tries), None).unwrap();
        assert_eq!((plain.head.len(), plain.words), (56 + HEADER, 10));
        assert_eq!(u16_at(&plain.head, 0), Some(30));
        assert_eq!(u32_at(&plain.head, 4), Some(0x3008));
        assert_eq!(u32_at(&plain.head, 12), Some(rate(4)));
        assert_eq!(u32_at(&plain.head, 40), Some(u32::MAX));
        assert_eq!(u32_at(&plain.head, 44), Some(0x4567_89ac));
        assert_eq!(plain.head[48..56], [3, 3, 3, 8, 2, 0, 0, 0]);
        assert_eq!((plain.head[56], plain.content), (0xb0, vec![5; 6]));
        header[0] = 0;
        let joining = prepare(&header, &[], way, (false, 0), None).unwrap();
        assert_eq!(joining.head[52], 3);
    }

    #[test]
    fn a_number_is_never_used_twice() {
        let mut header = [0; HEADER];
        (header[0], header[1]) = (DATA, PROTECTED);
        let none = prepare(&header, &[5; 6], Way::default(), (false, 0), None);
        assert!(none.is_none());
        let mut key = SendingKey {
            id: 1,
            key: [7; 16],
            last: 0xfffe,
        };
        let mut next = || {
            let frame = prepare(&header, &[5; 6], Way::default(), (true, 0), Some(&mut key));
            frame.unwrap()
        };
        let frame = next();
        assert_eq!(frame.content[..9], [0xff, 0xff, 0, 0x60, 0, 0, 0, 0, 5]);
        assert_eq!((u16_at(&frame.head, 0), frame.words), (Some(38), 14));
        assert_eq!(u32_at(&frame.head, 4), Some(0x3019));
        assert_eq!((frame.head[17], frame.head[20]), (2, 7));
        assert_eq!(frame.head[48..56], [0, 3, 7, 0, 0, 0, 0, 0]);
        assert_eq!(next().content[..8], [0, 0, 0, 0x60, 1, 0, 0, 0]);
        assert_eq!(key.last, 0x1_0000);
    }
}
