//! The commands for the connection with one access point.

use crate::card::Card;
use crate::commands::{self, ADD, CHANGE, REMOVE};
use crate::ring::{FRAME_QUEUE, FRAMES, LENGTHS};
use alloc::{string::String, vec::Vec};
use evolos_cell::Memory;
use evolos_intel_wifi::bytes::{Bytes, u16_at};
use evolos_intel_wifi::hardware::Host;
use evolos_intel_wifi::ring::Rings;
use evolos_intel_wifi::station::{
    Beat, Connection, LIMITS_OFF, LIMITS_ON, band, common_rates, group_filter, keep_alive, limits,
};
use evolos_protocol::{RadioKey, RadioKeyKind, Station};

const NOTHING: u32 = u32::MAX;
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

/// The longest frame, as IEEE 802.11 has it, with key, proof and checksum.
const MAX_AIR_FRAME: u16 = 2312;

fn describe_channel(action: u32, channel: u8) -> Vec<u8> {
    let command = Bytes::default().all(&[0, action, channel.into()]);
    command.u8(band(channel)).until(32).0
}

fn bind(action: u32) -> Vec<u8> {
    let command = Bytes::default().all(&[0, action, 0, NOTHING, NOTHING, 0, 0]);
    command.0
}

impl<R: Memory, H: Host> Card<R, H> {
    /// Tells the card about the access point, part by part.
    pub fn build(&mut self, connection: &Connection) -> Result<bool, String> {
        let station = &connection.station;
        let channel = describe_channel(ADD, station.channel);
        self.command(commands::PHY, &channel)?;
        self.parts = 1;
        let paths = u32::from(self.receiving) << 1 | 1 << 10 | 1 << 12;
        let paths = Bytes::default().all(&[0, paths]).until(32);
        self.command(commands::PATHS_OF_CHANNEL, &paths.0)?;
        let mac = connection.describe_mac(ADD, self.address, true);
        self.command(commands::MAC, &mac)?;
        self.parts = 2;
        if self.exchange.ask(commands::BINDING, &bind(ADD))? != 0 {
            return Ok(false);
        }
        self.parts = 3;
        if !self.describe_station(station.address, 0, 0)? {
            return Ok(false);
        }
        self.parts = 4;
        let rings = &mut self.exchange.rings;
        rings.forget_frames();
        let queue = Bytes::default()
            .all(&[0, 1, ALL_TRAFFIC, 0, QUEUE_PLACES])
            .u64(rings.bus(LENGTHS))
            .u64(rings.bus(FRAMES));
        let answer = self.command(commands::QUEUE, &queue.0)?;
        self.parts = 5;
        let is_right =
            u16_at(&answer, 0) == Some(FRAME_QUEUE as u16) && u16_at(&answer, 4) == Some(0);
        match is_right {
            true => Ok(true),
            false => Err("gives an unknown queue for frames".into()),
        }
    }

    /// The opposite of [`Self::build`], for as much as was built.
    pub fn take_down(&mut self, station: &Station) -> Result<(), String> {
        if self.parts >= 5 {
            let queue = Bytes::default().all(&[1, 1, ALL_TRAFFIC]).until(36);
            self.command(commands::QUEUE, &queue.0)?;
            self.exchange.rings.forget_frames();
        }
        if self.parts >= 4 {
            self.command(commands::REMOVE_STATION, &[0; 4])?;
        }
        if self.parts >= 3 {
            self.exchange.ask(commands::BINDING, &bind(REMOVE))?;
        }
        if self.parts >= 2 {
            let mac = Bytes::default().all(&[0, REMOVE]).until(148);
            self.command(commands::MAC, &mac.0)?;
        }
        if self.parts >= 1 {
            let channel = describe_channel(REMOVE, station.channel);
            self.command(commands::PHY, &channel)?;
        }
        self.parts = 0;
        Ok(())
    }

    /// Adds the station, or changes it if it is there already.
    fn describe_station(
        &mut self,
        address: [u8; 6],
        flags: u32,
        changed: u32,
    ) -> Result<bool, String> {
        let is_there = self.parts >= 4;
        let address = if is_there { [0; 6] } else { address };
        let changed = if changed == 0 { WIDE_OR_MANY } else { changed };
        let command = Bytes::default()
            .all(&[is_there.into(), 0])
            .put(&address)
            .until(20)
            .all(&[flags, changed])
            .until(48);
        let status = self.exchange.ask(commands::STATION, &command.0)?;
        Ok(status & STATUS == FINE)
    }

    /// Asks the card to stay on the channel for nine beacons.
    pub fn stay_on_channel(&mut self, station: &Station) -> Result<(), String> {
        let time = match station.interval {
            0 => 900,
            interval => u32::from(interval) * 9,
        };
        let command = Bytes::default().all(&[0, ADD, 0, time, 0, 0]);
        self.command(commands::STAY_ON_CHANNEL, &command.0)?;
        Ok(())
    }

    /// The access point accepted this PC.
    pub fn complete(&mut self, connection: &Connection, beat: Beat) -> Result<(), String> {
        let station = &connection.station;
        if !self.describe_station(station.address, 0, 0)? {
            return Err("does not accept the access point".into());
        }
        let mac = connection.describe_mac(CHANGE, self.address, true);
        self.command(commands::MAC, &mac)?;
        self.command(commands::QUEUE_LIMITS, &limits(LIMITS_ON, true))?;
        self.command(commands::GROUP_FILTER, &group_filter(station))?;
        self.command(commands::POWER, &[0; 4])?;
        self.command(commands::MAC_POWER, &keep_alive(station, beat))?;
        let rates = Bytes::default()
            .u32(0)
            .put(&[0, 0, 1, 0])
            .u16(0)
            .u16(common_rates(station))
            .until(24)
            .u16(MAX_AIR_FRAME)
            .until(28);
        self.command(commands::RATES, &rates.0)?;
        Ok(())
    }

    pub fn give_key(&mut self, key: &RadioKey, protects_farewells: bool) -> Result<(), String> {
        let flags = key_flags(key.kind, protects_farewells);
        let command = Bytes::default()
            .all(&[ADD, 1, key.id.into(), flags])
            .put(&key.key)
            .until(80);
        self.command(commands::KEY, &command.0)?;
        Ok(())
    }

    pub fn take_key(&mut self, kind: RadioKeyKind, id: u8) -> Result<(), String> {
        let command = Bytes::default().all(&[REMOVE, 1, id.into(), key_flags(kind, false)]);
        self.command(commands::KEY, &command.until(80).0)?;
        Ok(())
    }

    /// The card forgets the access point.
    pub fn undo(&mut self, connection: &Connection) -> Result<(), String> {
        self.flush()?;
        if connection.is_settled {
            self.command(commands::QUEUE_LIMITS, &limits(LIMITS_OFF, false))?;
            self.command(commands::BEACON_FILTER, &[0; 60])?;
            let mac = connection.describe_mac(CHANGE, self.address, true);
            self.command(commands::MAC, &mac)?;
        }
        if connection.stays {
            let command = Bytes::default().all(&[0, REMOVE, 0, 0, 0, 0]);
            self.command(commands::STAY_ON_CHANNEL, &command.0)?;
        }
        self.take_down(&connection.station)
    }

    /// Drops the frames that were not sent yet.
    fn flush(&mut self) -> Result<(), String> {
        self.describe_station([0; 6], DRAIN, DRAIN)?;
        let command = Bytes::default().u32(0).u16(0xffff).zeros(2);
        let answer = self.command(commands::FLUSH, &command.0)?;
        if answer.len() != FLUSH_ANSWER {
            return Err("does not say what it dropped".into());
        }
        let count = usize::from(u16_at(&answer, 2).unwrap_or(0));
        let queues = answer[4..].as_chunks::<8>().0.iter().take(count);
        for queue in queues {
            let at = |offset| u16_at(queue, offset).unwrap_or(0);
            if u32::from(at(2)) == FRAME_QUEUE {
                Rings::<R, H>::sent(&mut self.exchange.rings, at(6));
            }
        }
        self.describe_station([0; 6], 0, DRAIN)?;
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
