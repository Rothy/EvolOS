//! The commands for the connection with one access point.

use crate::card::{Card, FIRST_CHANNEL};
use crate::commands::{self, ADD, CHANGE, REMOVE};
use crate::frames::{SendingKey, rates};
use crate::ring::FRAME_QUEUE;
use alloc::{string::String, vec::Vec};
use evolos_cell::Memory;
use evolos_intel_wifi::bytes::{Bytes, u32_at};
use evolos_intel_wifi::hardware::{Host, millis};
use evolos_intel_wifi::ring::Rings;
use evolos_intel_wifi::station::{
    Beat, Connection, LIMITS_OFF, LIMITS_ON, band, group_filter, keep_alive, limits,
};
use evolos_protocol::{RadioKey, RadioKeyKind, Station};

const NOTHING: u32 = u32::MAX;
const WIDE_OR_MANY: u32 = 3 << 26 | 3 << 28;
const DRAIN: u32 = 1 << 12;
const FINE: u32 = 1;
const STATUS: u32 = 0xff;

/// Which numbers of a station change.
const QUEUES: u8 = 1 << 7;
const JOINED_FRAMES: u8 = 1 << 1;

/// All of the time on the air, in the parts in which the card counts it.
const WHOLE_TIME: u32 = 128;

pub const BEACON_FILTER_OFF: [u8; 44] = [0; 44];

/// Describes one of the channels that the card can hold. `paths` are those to
/// the antennas for sending and receiving, one bit for each.
pub fn describe_channel(number: u32, action: u32, channel: u8, paths: (u8, u8)) -> Vec<u8> {
    const ONE_AT_REST_AND_AT_WORK: u32 = 1 << 10 | 1 << 12;
    let (sending, receiving) = (u32::from(paths.0), u32::from(paths.1));
    Bytes::default()
        .all(&[number, action, 0, 0])
        .put(&[band(channel), channel, 0, 0])
        .all(&[sending, receiving << 1 | ONE_AT_REST_AND_AT_WORK, 0, 0])
        .0
}

/// Describes a station. `flags` are its flags, and which of them count.
pub fn describe_station(
    (action, number, mac): (u8, u8, u32),
    address: [u8; 6],
    changed: u8,
    flags: [u32; 2],
    queue: usize,
) -> Vec<u8> {
    const NO_JOINED_FRAMES: u16 = u16::MAX;
    Bytes::default()
        .put(&[action, 0])
        .u16(NO_JOINED_FRAMES)
        .u32(mac)
        .put(&address)
        .u16(0)
        .put(&[number, changed, 0, 0])
        .all(&flags)
        .until(40)
        .u32(1 << queue)
        .0
}

fn bind(action: u32) -> Vec<u8> {
    let command = Bytes::default().all(&[0, action, 0, NOTHING, NOTHING, 0]);
    command.0
}

/// Gives the time on the air to the one connection, or to nobody.
fn shares(time: u32) -> Vec<u8> {
    let none = [NOTHING, 0, 0];
    let command = Bytes::default().all(&[0, time, 0]);
    command.all(&none).all(&none).all(&none).0
}

fn stay_command(action: u32, event: u32, delay: u32, time: u32) -> Vec<u8> {
    const TELL_START: u16 = 1 << 0;
    const TELL_END: u16 = 1 << 1;
    const NOW: u16 = 1 << 11;
    let is_new = action == ADD;
    let policy = if is_new {
        TELL_START | TELL_END | NOW
    } else {
        0
    };
    let once = u8::from(is_new);
    Bytes::default()
        .all(&[0, action, event, 0, delay, 0, once.into(), time])
        .put(&[once, 0])
        .u16(policy)
        .0
}

impl<R: Memory, H: Host> Card<R, H> {
    /// Tells the card about the access point, part by part.
    pub fn build(&mut self, connection: &Connection) -> Result<bool, String> {
        let station = &connection.station;
        self.protects = station.protect;
        self.move_to(station.channel)?;
        let mac = connection.describe_mac(ADD, self.address, false);
        self.command(commands::MAC, &mac)?;
        self.parts = 1;
        if self.ask(commands::BINDING, &bind(ADD))? != 0 {
            return Ok(false);
        }
        self.parts = 2;
        let new = (0, 0, 0);
        let flags = [0, WIDE_OR_MANY];
        let describe = describe_station(new, station.address, 0, flags, FRAME_QUEUE);
        if self.ask(commands::STATION, &describe)? & STATUS != FINE {
            return Ok(false);
        }
        self.parts = 3;
        self.command(commands::RATES, &rates(station))?;
        Ok(true)
    }

    /// The opposite of [`Self::build`], for as much as was built.
    pub fn take_down(&mut self) -> Result<(), String> {
        if self.parts >= 3 {
            self.command(commands::REMOVE_STATION, &[0; 4])?;
        }
        if self.parts >= 2 {
            self.ask(commands::BINDING, &bind(REMOVE))?;
        }
        if self.parts >= 1 {
            let mac = Bytes::default().all(&[0, REMOVE]).until(148);
            self.command(commands::MAC, &mac.0)?;
        }
        self.parts = 0;
        self.move_to(FIRST_CHANNEL)
    }

    fn move_to(&mut self, channel: u8) -> Result<(), String> {
        let channel = describe_channel(0, CHANGE, channel, self.paths);
        self.command(commands::PHY, &channel).map(drop)
    }

    fn change_station(&mut self, changed: u8, flags: [u32; 2]) -> Result<(), String> {
        let describe = describe_station((1, 0, 0), [0; 6], changed, flags, FRAME_QUEUE);
        match self.ask(commands::STATION, &describe)? & STATUS {
            FINE => Ok(()),
            _ => Err("does not accept the access point".into()),
        }
    }

    /// Asks the card to stay on the channel for nine beacons.
    pub fn stay_on_channel(&mut self, station: &Station) -> Result<(), String> {
        let interval = match station.interval {
            0 => 100,
            interval => u32::from(interval),
        };
        let command = stay_command(ADD, 0, interval / 2, interval * 9);
        let answer = self.command(commands::STAY_ON_CHANNEL, &command)?;
        // Without a number, the card has no time for it now.
        let number = u32_at(&answer, 8);
        self.stay = number.filter(|_| u32_at(&answer, 0) == Some(0));
        Ok(())
    }

    fn stop_staying(&mut self) -> Result<(), String> {
        if let Some(number) = self.stay.take() {
            let command = stay_command(REMOVE, number, 0, 0);
            self.command(commands::STAY_ON_CHANNEL, &command)?;
        }
        Ok(())
    }

    /// The access point accepted this PC.
    pub fn complete(&mut self, connection: &Connection, beat: Beat) -> Result<(), String> {
        let station = &connection.station;
        self.change_station(QUEUES | JOINED_FRAMES, [0, WIDE_OR_MANY])?;
        let mac = connection.describe_mac(CHANGE, self.address, false);
        self.command(commands::MAC, &mac)?;
        self.command(commands::QUEUE_LIMITS, &limits(LIMITS_ON, true))?;
        self.command(commands::GROUP_FILTER, &group_filter(station))?;
        self.command(commands::POWER, &[0; 4])?;
        self.command(commands::MAC_POWER, &keep_alive(station, beat))?;
        self.command(commands::SHARES, &shares(WHOLE_TIME))?;
        Ok(())
    }

    /// The card forgets the access point.
    pub fn undo(&mut self, connection: &Connection) -> Result<(), String> {
        if connection.is_settled {
            self.command(commands::QUEUE_LIMITS, &limits(LIMITS_OFF, false))?;
            self.command(commands::BEACON_FILTER, &BEACON_FILTER_OFF)?;
            self.command(commands::SHARES, &shares(0))?;
            let mac = connection.describe_mac(CHANGE, self.address, false);
            self.command(commands::MAC, &mac)?;
        }
        self.stop_staying()?;
        self.flush()?;
        self.take_down()
    }

    /// Drops the frames that were not sent yet.
    fn flush(&mut self) -> Result<(), String> {
        const UNTIL_EMPTY: u16 = 1 << 1;
        self.change_station(0, [DRAIN, DRAIN])?;
        let command = Bytes::default().u32(1 << FRAME_QUEUE).u16(UNTIL_EMPTY);
        self.command(commands::FLUSH, &command.u16(0).0)?;
        self.exchange.wait_until_sent(millis(2000))?;
        if Rings::<R, H>::waiting(&self.exchange.rings) > 0 {
            return Err("does not let go of its frames".into());
        }
        self.change_station(0, [0, DRAIN])
    }

    /// Tells whether the card can use this key.
    pub fn give_key(&mut self, key: &RadioKey, station: &Station) -> Result<bool, String> {
        const BY_AES: u16 = 2;
        const PROTECTS_FAREWELLS: u16 = 1 << 15;
        let farewells = match station.safe_farewells {
            true => PROTECTS_FAREWELLS,
            false => 0,
        };
        let Some((place, flags)) = place_of_key(key.kind, key.id) else {
            return Ok(false);
        };
        let command = Bytes::default()
            .put(&[0, place])
            .u16(BY_AES | flags | farewells)
            .put(&key.key)
            .until(64);
        self.command(commands::KEY, &command.0)?;
        if key.kind == RadioKeyKind::Pairwise {
            self.key = Some(SendingKey {
                id: key.id,
                key: key.key,
                last: 0,
            });
        }
        Ok(true)
    }

    pub fn take_key(&mut self, kind: RadioKeyKind, id: u8) -> Result<(), String> {
        const IS_GONE: u16 = 1 << 11;
        if kind == RadioKeyKind::Pairwise {
            self.key = None;
        }
        if let Some((place, flags)) = place_of_key(kind, id) {
            let command = Bytes::default().put(&[0, place]).u16(IS_GONE | flags);
            self.command(commands::KEY, &command.until(64).0)?;
        }
        Ok(())
    }
}

/// Where the card keeps a key, and what it has to know about it. It has no way
/// to use an integrity key.
fn place_of_key(kind: RadioKeyKind, id: u8) -> Option<(u8, u16)> {
    const OF_STATION: u16 = 1 << 3;
    const FOR_ALL: u16 = 1 << 14;
    let id = id & 3;
    let flags = OF_STATION | u16::from(id) << 8;
    match kind {
        RadioKeyKind::Pairwise => Some((0, flags)),
        RadioKeyKind::Group => Some((1 + id, flags | FOR_ALL)),
        RadioKeyKind::Integrity => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use evolos_intel_wifi::bytes::u16_at;
    use evolos_intel_wifi::fake::POINT;

    #[test]
    fn commands_have_their_numbers_in_place() {
        let channel = describe_channel(2, ADD, 36, (1, 3));
        assert_eq!((channel.len(), &channel[16..20]), (36, &[0, 36, 0, 0][..]));
        assert_eq!(u32_at(&channel, 24), Some(0x1406));
        let station = describe_station((0, 0, 0), POINT, 0, [1, 2], 5);
        assert_eq!((station.len(), &station[8..14]), (44, &POINT[..]));
        assert_eq!(
            (u32_at(&station, 20), u32_at(&station, 24)),
            (Some(1), Some(2))
        );
        assert_eq!(u32_at(&station, 40), Some(0x20));
        assert_eq!((bind(ADD).len(), shares(128).len()), (24, 48));
        let stay = stay_command(ADD, 0, 50, 900);
        assert_eq!((stay.len(), stay[32], stay[33]), (36, 1, 0));
        assert_eq!((u32_at(&stay, 16), u32_at(&stay, 24)), (Some(50), Some(1)));
        assert_eq!(
            (u32_at(&stay, 28), u16_at(&stay, 34)),
            (Some(900), Some(0x803))
        );
        let end = stay_command(REMOVE, 77, 0, 0);
        assert_eq!((u32_at(&end, 4), u32_at(&end, 8)), (Some(REMOVE), Some(77)));
    }

    #[test]
    fn keys_never_share_a_place() {
        let mut places = vec![place_of_key(RadioKeyKind::Pairwise, 0).unwrap().0];
        places.extend((0..4).map(|id| place_of_key(RadioKeyKind::Group, id).unwrap().0));
        assert_eq!(places, [0, 1, 2, 3, 4]);
        assert_eq!(place_of_key(RadioKeyKind::Integrity, 4), None);
    }
}
