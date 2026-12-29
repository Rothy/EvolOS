//! The connection with one access point: what the card has to know about it,
//! and the keys.

use crate::bytes::{Bytes, u16_at, u32_at};
use crate::card::{Card, LAST_OF_LOW_BAND};
use crate::commands::{self, ADD, CHANGE, REMOVE};
use crate::hardware::{Host, millis};
use crate::ring::{FRAME_QUEUE, FRAMES, LENGTHS};
use crate::scan::band;
use alloc::{string::String, vec::Vec};
use core::time::Duration;
use evolos_cell::Memory;
use evolos_protocol::{RadioKey, RadioKeyKind, Station};

/// Rates in 500 kbit/s, in the order of the numbers that the card uses.
const CCK: [u8; 4] = [2, 4, 11, 22];
const OFDM: [u8; 8] = [12, 18, 24, 36, 48, 72, 96, 108];
const EVERYBODY_KNOWS: u8 = 0x80;
const IS_OFDM: u32 = 1 << 8;
const FIRST_ANTENNA: u32 = 1 << 14;

const NOTHING: u32 = u32::MAX;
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

const WIDE_OR_MANY: u32 = 3 << 26 | 3 << 28;
const DRAIN: u32 = 1 << 12;
const FINE: u32 = 1;
const STATUS: u32 = 0xff;
/// The kind of traffic that the queue is for: everything.
const ALL_TRAFFIC: u32 = 15;
const QUEUE_PLACES: u32 = 5;
const FLUSH_ANSWER: usize = 132;

const AES: u32 = 0x02;
const FOR_ALL: u32 = 0x40;
const PROTECTS_FAREWELLS: u32 = 0x20;

const LIMITS_ON: u32 = 1;
const LIMITS_OFF: u32 = 3;

/// The longest frame, as IEEE 802.11 has it, with key, proof and checksum.
const MAX_AIR_FRAME: u16 = 2312;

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
    number: Option<u16>,
    beat: Option<Beat>,
    /// The card knows that the access point accepted this PC.
    pub is_settled: bool,
    /// The card stays on the channel for some time.
    pub stays: bool,
    /// How many of the parts in [`Connection::build`] the card has.
    parts: u8,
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
fn common_rates(station: &Station) -> u16 {
    let is_low = station.channel <= LAST_OF_LOW_BAND;
    let all = CCK.iter().chain(&OFDM).enumerate();
    let common = all.filter(|(index, rate)| {
        let is_possible = is_low || *index >= CCK.len();
        is_possible && (has(&station.rates, **rate) || station.rates.contains(rate))
    });
    common.fold(0, |bits, (index, _)| bits | 1 << index)
}

/// The slowest rate that everybody knows, as the card wants it.
pub fn safe_rate(station: &Station) -> u32 {
    let find = |all: &[u8], flag: u32| {
        let index = all.iter().position(|rate| has(&station.rates, *rate))?;
        Some(index as u32 | flag)
    };
    let low = (station.channel <= LAST_OF_LOW_BAND).then(|| find(&CCK, 0).unwrap_or(0));
    let rate = low.or_else(|| find(&OFDM, IS_OFDM));
    rate.unwrap_or(IS_OFDM) | FIRST_ANTENNA
}

fn describe_channel(action: u32, channel: u8) -> Vec<u8> {
    let command = Bytes::default().all(&[0, action, channel.into()]);
    command.u8(band(channel)).until(32).0
}

fn bind(action: u32) -> Vec<u8> {
    let command = Bytes::default().all(&[0, action, 0, NOTHING, NOTHING, 0, 0]);
    command.0
}

fn limits(state: u32, is_joined: bool) -> Vec<u8> {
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

impl Connection {
    /// Prepares the card for this access point. Without a connection, the card
    /// did not want this and is as before.
    pub fn tune<R: Memory, H: Host>(
        card: &mut Card<R, H>,
        station: Station,
    ) -> Result<Option<Connection>, String> {
        if !card.channels.contains(&station.channel) {
            return Ok(None);
        }
        let mut connection = Connection {
            station,
            keys: Vec::new(),
            number: None,
            beat: None,
            is_settled: false,
            stays: false,
            parts: 0,
        };
        if !connection.build(card)? {
            connection.take_down(card)?;
            return Ok(None);
        }
        card.command(commands::STATISTICS, &1u32.to_le_bytes())?;
        connection.stay(card)?;
        Ok(Some(connection))
    }

    fn build<R: Memory, H: Host>(&mut self, card: &mut Card<R, H>) -> Result<bool, String> {
        let channel = describe_channel(ADD, self.station.channel);
        card.command(commands::PHY, &channel)?;
        self.parts = 1;
        let paths = u32::from(card.receiving) << 1 | 1 << 10 | 1 << 12;
        let paths = Bytes::default().all(&[0, paths]).until(32);
        card.command(commands::PATHS_OF_CHANNEL, &paths.0)?;
        let mac = self.describe_mac(ADD, card.address);
        card.command(commands::MAC, &mac)?;
        self.parts = 2;
        if card.ask(commands::BINDING, &bind(ADD))? != 0 {
            return Ok(false);
        }
        self.parts = 3;
        if !self.describe_station(card, 0, 0)? {
            return Ok(false);
        }
        self.parts = 4;
        card.rings.forget_frames();
        let queue = Bytes::default()
            .all(&[0, 1, ALL_TRAFFIC, 0, QUEUE_PLACES])
            .u64(card.rings.bus(LENGTHS))
            .u64(card.rings.bus(FRAMES));
        let answer = card.command(commands::QUEUE, &queue.0)?;
        self.parts = 5;
        let is_right =
            u16_at(&answer, 0) == Some(FRAME_QUEUE as u16) && u16_at(&answer, 4) == Some(0);
        match is_right {
            true => Ok(true),
            false => Err("gives an unknown queue for frames".into()),
        }
    }

    /// The opposite of [`Self::build`], for as much as was built.
    fn take_down<R: Memory, H: Host>(&mut self, card: &mut Card<R, H>) -> Result<(), String> {
        if self.parts >= 5 {
            let queue = Bytes::default().all(&[1, 1, ALL_TRAFFIC]).until(36);
            card.command(commands::QUEUE, &queue.0)?;
            card.rings.forget_frames();
        }
        if self.parts >= 4 {
            card.command(commands::REMOVE_STATION, &[0; 4])?;
        }
        if self.parts >= 3 {
            card.ask(commands::BINDING, &bind(REMOVE))?;
        }
        if self.parts >= 2 {
            let mac = Bytes::default().all(&[0, REMOVE]).until(148);
            card.command(commands::MAC, &mac.0)?;
        }
        if self.parts >= 1 {
            let channel = describe_channel(REMOVE, self.station.channel);
            card.command(commands::PHY, &channel)?;
        }
        self.parts = 0;
        Ok(())
    }

    fn describe_mac(&self, action: u32, own: [u8; 6]) -> Vec<u8> {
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
        let command = command.until(100);
        let command = match (self.number, self.beat) {
            (Some(number), Some(beat)) => {
                let offset = u32::from(beat.left) * interval * 1024;
                command
                    .u32(1)
                    .u32(beat.card_time.wrapping_add(offset))
                    .u64(beat.time.wrapping_add(offset.into()))
                    .all(&[interval, 0, interval * u32::from(beat.period), 0])
                    .all(&[BEACONS_WITHOUT_LISTENING, number.into(), beat.card_time])
            }
            _ => command
                .zeros(16)
                .all(&[interval, 0, 0, 0, BEACONS_WITHOUT_LISTENING, 0, 0]),
        };
        command.until(148).0
    }

    /// Adds the station, or changes it if it is there already.
    fn describe_station<R: Memory, H: Host>(
        &self,
        card: &mut Card<R, H>,
        flags: u32,
        changed: u32,
    ) -> Result<bool, String> {
        let is_there = self.parts >= 4;
        let address = if is_there {
            [0; 6]
        } else {
            self.station.address
        };
        let changed = if changed == 0 { WIDE_OR_MANY } else { changed };
        let command = Bytes::default()
            .all(&[is_there.into(), 0])
            .put(&address)
            .until(20)
            .all(&[flags, changed])
            .until(48);
        let status = card.ask(commands::STATION, &command.0)?;
        Ok(status & STATUS == FINE)
    }

    /// Asks the card to stay on the channel for nine beacons.
    pub fn stay<R: Memory, H: Host>(&mut self, card: &mut Card<R, H>) -> Result<(), String> {
        if self.stays || self.is_settled {
            return Ok(());
        }
        let time = match self.station.interval {
            0 => 900,
            interval => u32::from(interval) * 9,
        };
        let command = Bytes::default().all(&[0, ADD, 0, time, 0, 0]);
        card.command(commands::STAY_ON_CHANNEL, &command.0)?;
        self.stays = true;
        Ok(())
    }

    pub fn accepted<R: Memory, H: Host>(
        &mut self,
        card: &mut Card<R, H>,
        number: u16,
    ) -> Result<(), String> {
        self.number = Some(number & 0x3fff);
        self.settle(card)
    }

    pub fn heard_beacon<R: Memory, H: Host>(
        &mut self,
        card: &mut Card<R, H>,
        beat: Beat,
    ) -> Result<(), String> {
        self.beat = Some(beat);
        self.settle(card)
    }

    /// Tells the card about the connection, as soon as everything is known.
    fn settle<R: Memory, H: Host>(&mut self, card: &mut Card<R, H>) -> Result<(), String> {
        let (Some(_), Some(beat), false) = (self.number, self.beat, self.is_settled) else {
            return Ok(());
        };
        if !self.describe_station(card, 0, 0)? {
            return Err("does not accept the access point".into());
        }
        let mac = self.describe_mac(CHANGE, card.address);
        card.command(commands::MAC, &mac)?;
        card.command(commands::QUEUE_LIMITS, &limits(LIMITS_ON, true))?;
        let groups = Bytes::default()
            .put(&[1, 0, 0, 1])
            .put(&self.station.address);
        card.command(commands::GROUP_FILTER, &groups.until(12).0)?;
        card.command(commands::POWER, &[0; 4])?;
        let period = u32::from(self.station.interval) * 1024 / 1000 * u32::from(beat.period);
        let alive = (3 * period).max(25_000).div_ceil(1000);
        let power = Bytes::default().u32(0).u16(0).u16(alive as u16);
        card.command(commands::MAC_POWER, &power.until(40).0)?;
        let rates = Bytes::default()
            .u32(0)
            .put(&[0, 0, 1, 0])
            .u16(0)
            .u16(common_rates(&self.station))
            .until(24)
            .u16(MAX_AIR_FRAME)
            .until(28);
        card.command(commands::RATES, &rates.0)?;
        self.is_settled = true;
        Ok(())
    }

    pub fn has_key(&self, kind: RadioKeyKind) -> bool {
        self.keys.iter().any(|key| key.kind == kind)
    }

    pub fn add_key<R: Memory, H: Host>(
        &mut self,
        card: &mut Card<R, H>,
        key: &RadioKey,
    ) -> Result<(), String> {
        let is_same = |held: &HeldKey| (held.kind, held.id) == (key.kind, key.id);
        if let Some(index) = self.keys.iter().position(is_same) {
            let old = self.keys.remove(index);
            remove_key(card, &old)?;
        }
        let flags = key_flags(key.kind, self.station.safe_farewells);
        let command = Bytes::default()
            .all(&[ADD, 1, key.id.into(), flags])
            .put(&key.key)
            .until(80);
        card.command(commands::KEY, &command.0)?;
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
    pub fn leave<R: Memory, H: Host>(mut self, card: &mut Card<R, H>) -> Result<(), String> {
        // A farewell may still be on its way.
        card.wait_until_sent(millis(50))?;
        for key in core::mem::take(&mut self.keys) {
            remove_key(card, &key)?;
        }
        self.flush(card)?;
        if self.is_settled {
            card.command(commands::QUEUE_LIMITS, &limits(LIMITS_OFF, false))?;
            card.command(commands::BEACON_FILTER, &[0; 60])?;
            self.number = None;
            let mac = self.describe_mac(CHANGE, card.address);
            card.command(commands::MAC, &mac)?;
        }
        if self.stays {
            let command = Bytes::default().all(&[0, REMOVE, 0, 0, 0, 0]);
            card.command(commands::STAY_ON_CHANNEL, &command.0)?;
        }
        self.take_down(card)
    }

    /// Drops the frames that were not sent yet.
    fn flush<R: Memory, H: Host>(&self, card: &mut Card<R, H>) -> Result<(), String> {
        self.describe_station(card, DRAIN, DRAIN)?;
        let command = Bytes::default().u32(0).u16(0xffff).zeros(2);
        let answer = card.command(commands::FLUSH, &command.0)?;
        if answer.len() != FLUSH_ANSWER {
            return Err("does not say what it dropped".into());
        }
        let count = usize::from(u16_at(&answer, 2).unwrap_or(0));
        let queues = answer[4..].as_chunks::<8>().0.iter().take(count);
        for queue in queues {
            let at = |offset| u16_at(queue, offset).unwrap_or(0);
            if u32::from(at(2)) == FRAME_QUEUE {
                card.rings.sent(at(6));
            }
        }
        self.describe_station(card, 0, DRAIN)?;
        Ok(())
    }
}

fn key_flags(kind: RadioKeyKind, protects_farewells: bool) -> u32 {
    match kind {
        RadioKeyKind::Pairwise if protects_farewells => AES | PROTECTS_FAREWELLS,
        RadioKeyKind::Pairwise => AES,
        RadioKeyKind::Group => AES | FOR_ALL,
        RadioKeyKind::Integrity => AES | FOR_ALL | PROTECTS_FAREWELLS,
    }
}

fn remove_key<R: Memory, H: Host>(card: &mut Card<R, H>, key: &HeldKey) -> Result<(), String> {
    let flags = key_flags(key.kind, false);
    let command = Bytes::default().all(&[REMOVE, 1, key.id.into(), flags]);
    card.command(commands::KEY, &command.until(80).0)?;
    Ok(())
}

/// Whether the card stopped to stay on the channel.
pub fn has_ended(data: &[u8]) -> bool {
    u32_at(data, 8) == Some(0) && u32_at(data, 12) == Some(0)
}

/// Reads for how many beacons in a row nothing came from the access point.
pub fn missed(data: &[u8]) -> u32 {
    u32_at(data, 4).unwrap_or(0)
}

/// After this time without a sign, a connection that was never complete ends.
pub const PATIENCE: Duration = Duration::from_secs(10);

#[cfg(test)]
mod tests {
    use super::*;

    pub fn station(channel: u8, rates: &[u8]) -> Station {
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
        assert_eq!(safe_rate(&station(1, &[0x82, 0x84])), FIRST_ANTENNA);
        assert_eq!(safe_rate(&station(1, &[2, 4, 0x8b])), 2 | FIRST_ANTENNA);
        assert_eq!(safe_rate(&station(1, &[])), FIRST_ANTENNA);
        let ofdm = IS_OFDM | FIRST_ANTENNA;
        assert_eq!(safe_rate(&station(36, &[0x98])), 2 | ofdm);
        assert_eq!(safe_rate(&station(36, &[0x82])), ofdm);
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
    fn descriptions_have_their_places() {
        let mut connection = Connection {
            station: station(6, &[0x82]),
            keys: Vec::new(),
            number: None,
            beat: None,
            is_settled: false,
            stays: false,
            parts: 0,
        };
        let mac = connection.describe_mac(ADD, [2; 6]);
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
        let mac = connection.describe_mac(CHANGE, [2; 6]);
        let at = |offset| u32_at(&mac, offset).unwrap();
        assert_eq!((at(100), at(104), at(108)), (1, 102_399, 102_405));
        assert_eq!((at(116), at(124), at(132), at(136)), (100, 200, 10, 3));
        assert_eq!((at(140), mac.len()), (u32::MAX, 148));
        assert_eq!(limits(LIMITS_ON, true).len(), 92);
        assert_eq!(bind(ADD).len(), 28);
    }
}
