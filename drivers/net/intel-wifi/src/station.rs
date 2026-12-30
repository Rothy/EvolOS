//! The connection with one access point: what every card has to know about it,
//! and the keys.

use crate::bytes::Bytes;
use crate::hardware::millis;
use crate::radio::Card;
use alloc::{string::String, vec::Vec};
use core::time::Duration;
use evolos_protocol::{RadioKey, RadioKeyKind, Station};

/// Channels above this are in the band of 5 GHz.
pub const LAST_OF_LOW_BAND: u8 = 14;

/// The numbers of the bands in messages.
pub const LOW_BAND: u8 = 1;
pub const HIGH_BAND: u8 = 0;

pub fn band(channel: u8) -> u8 {
    match channel {
        ..=LAST_OF_LOW_BAND => LOW_BAND,
        _ => HIGH_BAND,
    }
}

/// Rates in 500 kbit/s, in the order of the numbers that the card uses.
const CCK: [u8; 4] = [2, 4, 11, 22];
const OFDM: [u8; 8] = [12, 18, 24, 36, 48, 72, 96, 108];
const EVERYBODY_KNOWS: u8 = 0x80;
/// The place of 6 Mbit/s in the row of all rates.
pub const FIRST_OFDM: usize = CCK.len();

const MAC_TYPE: u32 = 5;
const PROTECT: u32 = 1 << 3;
const SHORT_SLOT: u32 = 1 << 4;
const SHORT_PREAMBLE: u32 = 1 << 5;
const TO_GROUPS: u32 = 1 << 2;
const BEACONS: u32 = 1 << 6;
const BEACONS_WITHOUT_LISTENING: u32 = 10;

/// How long a sender waits for its turn, by the kind of traffic: background,
/// others, video, voice. The numbers are CWmin, CWmax, AIFSN and TXOP.
const TURNS: [(u16, u16, u8, u16); 4] = [
    (15, 1023, 7, 0),
    (15, 1023, 3, 0),
    (7, 15, 2, 94),
    (3, 7, 2, 47),
];

pub const LIMITS_ON: u32 = 1;
pub const LIMITS_OFF: u32 = 3;

/// One counter for each kind of traffic, and one for management frames.
pub const COUNTERS: usize = 17;

/// A key that the card has, and the last numbers that were used with it.
pub struct HeldKey {
    pub kind: RadioKeyKind,
    pub id: u8,
    pub last: [u64; COUNTERS],
}

/// When the access point sends what it kept for all.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Beat {
    /// The clock of the card and of the access point, at the same beacon.
    pub card_time: u32,
    pub time: u64,
    /// Beacons until it is time, and from one time to the next.
    pub left: u8,
    pub period: u8,
}

impl Beat {
    /// Reads the content of a beacon.
    pub fn read(body: &[u8], card_time: u32) -> Option<Beat> {
        const TRAFFIC_MAP: u8 = 5;
        let time = u64::from_le_bytes(*body.first_chunk()?);
        let mut elements = body.get(12..)?;
        loop {
            let (&[id, length], rest) = elements.split_first_chunk::<2>()?;
            let (content, rest) = rest.split_at_checked(length.into())?;
            if id == TRAFFIC_MAP {
                let &[left, period, ..] = content else {
                    return None;
                };
                return (period > 0).then_some(Beat {
                    card_time,
                    time,
                    left,
                    period,
                });
            }
            elements = rest;
        }
    }
}

pub struct Connection {
    pub station: Station,
    pub keys: Vec<HeldKey>,
    /// The number that the access point gave to this PC.
    pub number: Option<u16>,
    pub beat: Option<Beat>,
    /// The card knows that the access point accepted this PC.
    pub is_settled: bool,
    /// The card stays on the channel for some time.
    pub stays: bool,
}

fn has(rates: &[u8], rate: u8) -> bool {
    rates.contains(&(rate | EVERYBODY_KNOWS))
}

/// The rates for answers of the card: those that everybody knows, and the
/// slower ones that IEEE 802.11 demands.
fn answer_rates(station: &Station) -> (u32, u32) {
    let bits = |all: &[u8], demanded: &[u8]| {
        let known = |rate: &u8| has(&station.rates, *rate);
        let lowest = all.iter().copied().find(|rate| known(rate));
        let wanted = |rate: &u8| {
            let is_lower = demanded.contains(rate) && lowest.is_some_and(|lowest| *rate < lowest);
            known(rate) || is_lower || *rate == all[0]
        };
        let bits = all.iter().enumerate().filter(|(_, rate)| wanted(rate));
        bits.fold(0, |bits, (index, _)| bits | 1 << index)
    };
    let is_low = station.channel <= LAST_OF_LOW_BAND;
    let cck = if is_low { bits(&CCK, &CCK) } else { 1 };
    (cck, bits(&OFDM, &[12, 24, 48]))
}

/// All rates that both sides know, in one row that starts with 1 Mbit/s.
pub fn common_rates(station: &Station) -> u16 {
    let is_low = station.channel <= LAST_OF_LOW_BAND;
    let all = CCK.iter().chain(&OFDM).enumerate();
    let common = all.filter(|(index, rate)| {
        let is_possible = is_low || *index >= CCK.len();
        is_possible && (has(&station.rates, **rate) || station.rates.contains(rate))
    });
    common.fold(0, |bits, (index, _)| bits | 1 << index)
}

/// The place of the slowest rate that everybody knows, in the same row.
pub fn safe_rate(station: &Station) -> usize {
    let find = |all: &[u8]| all.iter().position(|rate| has(&station.rates, *rate));
    match station.channel <= LAST_OF_LOW_BAND {
        true => find(&CCK).unwrap_or(0),
        false => FIRST_OFDM + find(&OFDM).unwrap_or(0),
    }
}

/// How long the card collects packets before it hands them over.
pub fn limits(state: u32, is_joined: bool) -> Vec<u8> {
    const LONG: u32 = 1_000_000;
    let rows: [[u32; 2]; 5] = match is_joined {
        true => {
            let one = [2016, 320];
            [one, one, [10016, 2016], one, one]
        }
        false => [[400, 160]; 5],
    };
    let room = if is_joined { 4096 } else { 8192 };
    Bytes::default()
        .all(&[state, 4096, room])
        .all(&[LONG; 10])
        .all(rows.as_flattened())
        .0
}

/// Which frames to groups may pass: all that come from this access point.
pub fn group_filter(station: &Station) -> Vec<u8> {
    let command = Bytes::default().put(&[1, 0, 0, 1]);
    command.put(&station.address).until(12).0
}

/// How often the card tells the access point that this PC is there. It does
/// not save power.
pub fn keep_alive(station: &Station, beat: Beat) -> Vec<u8> {
    let period = u32::from(station.interval) * 1024 / 1000 * u32::from(beat.period);
    let alive = (3 * period).max(25_000).div_ceil(1000);
    let power = Bytes::default().u32(0).u16(0).u16(alive as u16);
    power.until(40).0
}

impl Connection {
    /// Prepares the card for this access point. Without a connection, the card
    /// did not want this and is as before.
    pub fn tune(card: &mut impl Card, station: Station) -> Result<Option<Connection>, String> {
        if !card.channels().contains(&station.channel) {
            return Ok(None);
        }
        let mut connection = Connection {
            station,
            keys: Vec::new(),
            number: None,
            beat: None,
            is_settled: false,
            stays: false,
        };
        if !card.tune(&connection)? {
            return Ok(None);
        }
        connection.stay(card)?;
        Ok(Some(connection))
    }

    /// Describes the connection in the 148 bytes that all cards know. Some of
    /// them want to get divisions as multiplications.
    pub fn describe_mac(&self, action: u32, own: [u8; 6], divides: bool) -> Vec<u8> {
        let station = &self.station;
        let flag = |is_set: bool, bit| if is_set { bit } else { 0 };
        let (cck, ofdm) = answer_rates(station);
        let command = Bytes::default()
            .all(&[0, action, MAC_TYPE, 0])
            .put(&own)
            .zeros(2)
            .put(&station.address)
            .zeros(2)
            .all(&[cck, ofdm, flag(station.protect, PROTECT)])
            .u32(flag(station.short_preamble, SHORT_PREAMBLE))
            .u32(flag(station.short_slot, SHORT_SLOT))
            // Beacons say how strong the access point is, so they all count.
            .all(&[TO_GROUPS | BEACONS, 0]);
        let turns = TURNS.into_iter().enumerate();
        let command = turns.fold(command, |command, (index, (least, most, wait, time))| {
            let command = command.u16(least).u16(most);
            command.put(&[wait, 1 << index]).u16(time * 32)
        });
        let interval = u32::from(station.interval);
        let inverse = |value: u32| match divides {
            true => 0,
            false => u32::MAX.checked_div(value).unwrap_or(0),
        };
        let command = command.until(100);
        let command = match (self.number, self.beat) {
            (Some(number), Some(beat)) => {
                let offset = u32::from(beat.left) * interval * 1024;
                let period = interval * u32::from(beat.period);
                command
                    .u32(1)
                    .u32(beat.card_time.wrapping_add(offset))
                    .u64(beat.time.wrapping_add(offset.into()))
                    .all(&[interval, inverse(interval), period, inverse(period)])
                    .all(&[BEACONS_WITHOUT_LISTENING, number.into(), beat.card_time])
            }
            _ => command
                .zeros(16)
                .all(&[interval, 0, 0, 0, BEACONS_WITHOUT_LISTENING, 0, 0]),
        };
        command.until(148).0
    }

    /// Asks the card to stay on the channel until the connection is complete.
    pub fn stay(&mut self, card: &mut impl Card) -> Result<(), String> {
        if !self.stays && !self.is_settled {
            card.stay(&self.station)?;
            self.stays = true;
        }
        Ok(())
    }

    pub fn accepted(&mut self, card: &mut impl Card, number: u16) -> Result<(), String> {
        self.number = Some(number & 0x3fff);
        self.settle(card)
    }

    pub fn heard_beacon(&mut self, card: &mut impl Card, beat: Beat) -> Result<(), String> {
        self.beat = Some(beat);
        self.settle(card)
    }

    /// Tells the card about the connection, as soon as everything is known.
    fn settle(&mut self, card: &mut impl Card) -> Result<(), String> {
        if let (Some(_), Some(beat), false) = (self.number, self.beat, self.is_settled) {
            card.settle(self, beat)?;
            self.is_settled = true;
        }
        Ok(())
    }

    pub fn has_key(&self, kind: RadioKeyKind) -> bool {
        self.keys.iter().any(|key| key.kind == kind)
    }

    pub fn add_key(&mut self, card: &mut impl Card, key: &RadioKey) -> Result<(), String> {
        let is_same = |held: &HeldKey| (held.kind, held.id) == (key.kind, key.id);
        if let Some(index) = self.keys.iter().position(is_same) {
            let old = self.keys.remove(index);
            card.remove_key(old.kind, old.id)?;
        }
        if !card.add_key(key, &self.station)? {
            return Ok(());
        }
        let mut last = [0; 8];
        last[..6].copy_from_slice(&key.counter);
        self.keys.push(HeldKey {
            kind: key.kind,
            id: key.id,
            last: [u64::from_le_bytes(last); COUNTERS],
        });
        Ok(())
    }

    /// The card forgets the access point and all keys.
    pub fn leave(mut self, card: &mut impl Card) -> Result<(), String> {
        // A farewell may still be on its way.
        card.wait_until_sent(millis(50))?;
        for key in core::mem::take(&mut self.keys) {
            card.remove_key(key.kind, key.id)?;
        }
        self.number = None;
        card.leave(&self)
    }
}

/// After this time without a sign, a connection that was never complete ends.
pub const PATIENCE: Duration = Duration::from_secs(10);

#[cfg(test)]
mod tests {
    use super::*;
    use crate::bytes::{u16_at, u32_at};
    use crate::commands::{ADD, CHANGE};

    fn station(channel: u8, rates: &[u8]) -> Station {
        Station {
            address: [2, 0, 0, 0, 0, 9],
            channel,
            interval: 100,
            rates: rates.into(),
            short_preamble: false,
            short_slot: true,
            protect: false,
            safe_farewells: false,
        }
    }

    #[test]
    fn answers_use_rates_that_everybody_knows() {
        // 1, 2, 5.5 and 11 Mbit/s, as most access points have them.
        let home = station(1, &[0x82, 0x84, 0x8b, 0x96, 12, 24, 48]);
        assert_eq!(answer_rates(&home), (0b1111, 1));
        // Only 11 Mbit/s demands all slower ones.
        assert_eq!(answer_rates(&station(1, &[0x96])).0, 0b1111);
        let high = station(36, &[0x8c, 18, 0x98, 36, 0xb0, 72, 96, 108]);
        assert_eq!(answer_rates(&high).1, 0b1_0101);
        assert_eq!(answer_rates(&station(36, &[0xb0])).1, 0b1_0101);
        assert_eq!(answer_rates(&station(36, &[0x98])).1, 0b101);
        assert_eq!(answer_rates(&station(36, &[])), (1, 1));
    }

    #[test]
    fn the_first_frames_use_the_slowest_common_rate() {
        assert_eq!(safe_rate(&station(1, &[0x82, 0x84])), 0);
        assert_eq!(safe_rate(&station(1, &[2, 4, 0x8b])), 2);
        assert_eq!(safe_rate(&station(1, &[])), 0);
        assert_eq!(safe_rate(&station(36, &[0x98])), 6);
        assert_eq!(safe_rate(&station(36, &[0x82])), 4);
    }

    #[test]
    fn the_card_learns_the_common_rates() {
        assert_eq!(
            common_rates(&station(1, &[0x82, 0x96, 12, 108])),
            0b1000_0001_1001
        );
        assert_eq!(common_rates(&station(36, &[0x82, 0x8c, 7])), 0b1_0000);
    }

    #[test]
    fn a_beacon_tells_the_beat() {
        let mut beacon = vec![0; 12];
        beacon[..8].copy_from_slice(&0x1_0000_0005u64.to_le_bytes());
        beacon.extend([0, 1, b'a', 5, 4, 1, 3, 0, 0]);
        let beat = Beat::read(&beacon, 77).unwrap();
        let expected = Beat {
            card_time: 77,
            time: 0x1_0000_0005,
            left: 1,
            period: 3,
        };
        assert_eq!(beat, expected);
        for length in 0..beacon.len() {
            assert_eq!(Beat::read(&beacon[..length], 0), None);
        }
        let zero = beacon.len() - 3;
        beacon[zero] = 0;
        assert_eq!(Beat::read(&beacon, 0), None);
    }

    #[test]
    fn the_card_says_often_enough_that_the_pc_is_there() {
        let seconds = |interval, period| {
            let station = Station {
                interval,
                ..station(1, &[])
            };
            let beat = Beat {
                card_time: 0,
                time: 0,
                left: 0,
                period,
            };
            u16_at(&keep_alive(&station, beat), 6)
        };
        assert_eq!(seconds(100, 1), Some(25));
        assert_eq!(seconds(1000, 10), Some(31));
    }

    #[test]
    fn descriptions_have_their_places() {
        let mut connection = Connection {
            station: station(6, &[0x82]),
            keys: Vec::new(),
            number: None,
            beat: None,
            is_settled: false,
            stays: false,
        };
        let mac = connection.describe_mac(ADD, [2; 6], true);
        assert_eq!((mac.len(), &mac[16..22], mac[24]), (148, &[2; 6][..], 2));
        assert_eq!(mac[60..68], [15, 0, 0xff, 3, 7, 1, 0, 0]);
        assert_eq!(u16_at(&mac, 60 + 3 * 8 + 6), Some(47 * 32));
        assert_eq!((u32_at(&mac, 100), u32_at(&mac, 116)), (Some(0), Some(100)));
        connection.number = Some(3);
        connection.beat = Some(Beat {
            card_time: u32::MAX,
            time: 5,
            left: 1,
            period: 2,
        });
        let mac = connection.describe_mac(CHANGE, [2; 6], true);
        let at = |offset| u32_at(&mac, offset).unwrap();
        assert_eq!((at(100), at(104), at(108)), (1, 102_399, 102_405));
        assert_eq!((at(116), at(124), at(132), at(136)), (100, 200, 10, 3));
        assert_eq!((at(140), mac.len()), (u32::MAX, 148));
        assert_eq!((at(120), at(128)), (0, 0));
        let mac = connection.describe_mac(CHANGE, [2; 6], false);
        let at = |offset| u32_at(&mac, offset).unwrap();
        assert_eq!((at(120), at(128)), (u32::MAX / 100, u32::MAX / 200));
        assert_eq!(limits(LIMITS_ON, true).len(), 92);
    }
}
