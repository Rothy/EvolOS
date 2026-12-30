//! The card with its running program.

use crate::about::About;
use crate::boot;
use crate::chip::{Settings, settings};
use crate::commands::{self, HELPER};
use crate::frames::{SendingKey, Signal, prepare};
use crate::image::{Image, Program};
use crate::registers::REVISION;
use crate::ring::{FRAME_QUEUE, HELPER_QUEUE, Rings, start_queue};
use crate::scan::scan;
use crate::station::{BEACON_FILTER_OFF, describe_channel, describe_station};
use alloc::{collections::BTreeMap, format, string::String, vec::Vec};
use core::time::Duration;
use evolos_cell::Memory;
use evolos_intel_wifi::bytes::{Bytes, u16_at, u32_at};
use evolos_intel_wifi::commands::is_name;
use evolos_intel_wifi::exchange::{ANSWER, Exchange, PREPARATION};
use evolos_intel_wifi::frames::{HEADER, Way};
use evolos_intel_wifi::hardware::{Hardware, Host, millis};
use evolos_intel_wifi::image::{receiving_paths, sending_paths};
use evolos_intel_wifi::radio::{self, LAST_WORD, Note};
use evolos_intel_wifi::station::{Beat, Connection, LIMITS_OFF, limits};
use evolos_protocol::{RadioKey, RadioKeyKind, Station};

const RUNS_WELL: u16 = 0xcafe;
/// Tables about errors are always above this place in the card.
const INNER_MEMORY: u32 = 0x80_0000;

/// The card can hold so many channels at once. One of them is used.
const HELD_CHANNELS: u32 = 3;
/// Where the card waits without a connection.
pub const FIRST_CHANNEL: u8 = 1;

/// The buffers in the card for frames of a station, and for all others.
const FOR_FRAMES: u8 = 1;
const FOR_HELPER: u8 = 5;
const ALL_KINDS: u8 = 8;
/// The number of the connection for the helper.
const HELPER_MAC: u32 = 4;

/// The kinds of measurements of the radio. The last two exist for each group of
/// channels.
const OF_CHANNELS: [u16; 2] = [4, 5];
const KINDS: [u16; 4] = [1, 2, 4, 5];
const MAX_GROUPS: u16 = 9;

pub struct Card<R, H: Host> {
    pub exchange: Exchange<R, H, Rings<H::Memory>>,
    pub address: [u8; 6],
    /// The paths to the antennas for sending and receiving, one bit for each.
    pub paths: (u8, u8),
    pub channels: Vec<u8>,
    /// How many parts of a connection the card has, see [`Card::build`].
    pub parts: u8,
    /// Frames of others need a warning before each of ours.
    pub protects: bool,
    /// The number under which the card stays on a channel.
    pub stay: Option<u32>,
    pub key: Option<SendingKey>,
    /// What the card said about the radio for the next frames.
    signal: Option<Signal>,
}

/// What the first program measured, by kind and group of channels. The second
/// one gets it as it came.
type Measurements = BTreeMap<(u16, u16), Vec<u8>>;

fn add_measurement(all: &mut Measurements, data: Vec<u8>) -> Option<()> {
    let (kind, length) = (u16_at(&data, 0)?, u16_at(&data, 2)?);
    let group = match OF_CHANNELS.contains(&kind) {
        true => u16_at(&data, 4)?,
        false => 0,
    };
    let is_known = KINDS.contains(&kind) && group < MAX_GROUPS;
    let end = 4 + usize::from(length);
    if is_known && length > 0 && data.len() >= end {
        all.insert((kind, group), data[..end].into());
    }
    Some(())
}

impl<R: Memory, H: Host> Card<R, H> {
    /// Starts the card. A reason why it does not work continues the sentence
    /// "the card ...".
    pub fn start(registers: R, host: H, device: u16) -> Result<Self, String> {
        let settings = settings(device).ok_or("is of a kind that EvolOS does not know yet")?;
        let hardware = Hardware::new(registers, host, false);
        let rings = Rings::new(&hardware.host);
        let rings = rings.ok_or("gets no memory for its packets")?;
        let mut card = Card {
            exchange: Exchange::new(hardware, rings),
            address: [0; 6],
            paths: (0, 0),
            channels: Vec::new(),
            parts: 0,
            protects: false,
            stay: None,
            key: None,
            signal: None,
        };
        let result = card.start_all(settings);
        if result.is_err() {
            boot::stop(&card.exchange.hardware);
        }
        result.map(|()| card)
    }

    fn start_all(&mut self, settings: Settings) -> Result<(), String> {
        let hardware = &self.exchange.hardware;
        boot::start_card(hardware, settings)?;
        let name = settings.file(hardware.read(REVISION));
        let file = hardware.host.file(name);
        let file = file.ok_or_else(|| format!("needs the file {name}"))?;
        let image = Image::read(&file)?;
        self.paths = (sending_paths(image.radio), receiving_paths(image.radio));

        self.run(settings, image.radio, &image.first)?;
        let measurements = self.measure(settings, &image)?;
        boot::stop(&self.exchange.hardware);
        boot::start_card(&self.exchange.hardware, settings)?;
        self.run(settings, image.radio, &image.second)?;
        self.set_up(&image, &measurements)
    }

    /// Starts a program and waits until it runs.
    fn run(&mut self, settings: Settings, radio: u32, program: &Program) -> Result<(), String> {
        self.exchange.forget_all();
        self.exchange.errors.clear();
        let Exchange {
            hardware, rings, ..
        } = &mut self.exchange;
        boot::start_program(hardware, settings, rings, radio, program)?;
        let alive = self.exchange.wait(commands::RUNS, ANSWER)?;
        let at = |offset| u32_at(&alive, offset).ok_or("does not accept its program");
        if u16_at(&alive, 0) != Some(RUNS_WELL) {
            return Err("does not accept its program".into());
        }
        let (errors, states) = (at(20)?, at(40)?);
        if errors >= INNER_MEMORY {
            self.exchange.errors.push(errors);
        }
        boot::start_queues(&self.exchange.hardware, &self.exchange.rings, states)
    }

    /// Asks the first program what the card is, and lets it measure the radio.
    fn measure(&mut self, settings: Settings, image: &Image) -> Result<Measurements, String> {
        self.command(commands::BLUETOOTH, &commands::bluetooth())?;
        let about = About::read(settings.has_channel_section, |question| {
            self.command(commands::ABOUT_CARD, question)
        })?;
        (self.address, self.channels) = (about.address, about.channels);
        self.command(commands::QUEUE_LIMITS, &limits(LIMITS_OFF, false))?;
        self.name_paths()?;
        self.calibrate(image.radio, &image.first)?;
        self.exchange.wait(commands::PREPARED, PREPARATION)?;
        let mut all = Measurements::new();
        while let Some(packet) = self.exchange.next_packet() {
            if is_name(&packet, commands::MEASURED) {
                add_measurement(&mut all, packet.data);
            }
        }
        match all.is_empty() {
            true => Err("does not measure its radio".into()),
            false => Ok(all),
        }
    }

    fn name_paths(&mut self) -> Result<(), String> {
        let sending = u32::from(self.paths.0).to_le_bytes();
        self.command(commands::PATHS, &sending).map(drop)
    }

    fn calibrate(&mut self, radio: u32, program: &Program) -> Result<(), String> {
        let command = Bytes::default().u32(radio).put(&program.calibration);
        self.command(commands::CALIBRATION, &command.0).map(drop)
    }

    /// Gives the second program its first settings.
    fn set_up(&mut self, image: &Image, measurements: &Measurements) -> Result<(), String> {
        self.name_paths()?;
        for measurement in measurements.values() {
            self.command(commands::MEASUREMENT, measurement)?;
            self.exchange.hardware.host.pause(millis(1));
        }
        self.calibrate(image.radio, &image.second)?;
        self.command(commands::BLUETOOTH, &commands::bluetooth())?;
        self.command(commands::NAME_QUEUES, &[0; 4])?;
        self.open_queue(HELPER_QUEUE, HELPER, ALL_KINDS, FOR_HELPER)?;
        let helper = (0, HELPER, HELPER_MAC);
        let helper = describe_station(helper, [0; 6], 0, [0; 2], HELPER_QUEUE);
        if self.ask(commands::STATION, &helper)? & 0xff != 1 {
            return Err("does not accept its first station".into());
        }
        for number in 0..HELD_CHANNELS {
            let channel = describe_channel(number, commands::ADD, FIRST_CHANNEL, self.paths);
            self.command(commands::PHY, &channel)?;
        }
        self.command(commands::BRAKE, &[0; 4])?;
        if image.watches_heat {
            self.command(commands::HEAT_LIMITS, &[0; 20])?;
        }
        self.command(commands::POWER, &[0; 4])?;
        if image.knows_country {
            self.command(commands::COUNTRY, &commands::country())?;
        }
        self.open_queue(FRAME_QUEUE, 0, 0, FOR_FRAMES)?;
        self.command(commands::BEACON_FILTER, &BEACON_FILTER_OFF)?;
        Ok(())
    }

    /// The queue starts at its first place. It stays open from then on, since
    /// the card gets stuck if a queue jumps by certain distances.
    fn open_queue(
        &mut self,
        queue: usize,
        station: u8,
        kind: u8,
        buffer: u8,
    ) -> Result<(), String> {
        start_queue(&self.exchange.hardware, queue);
        let command = commands::open_queue(queue as u8, station, kind, buffer);
        self.command(commands::OPEN_QUEUE, &command).map(drop)
    }

    /// The card has to stay awake while it reads a command.
    fn awake<T>(
        &mut self,
        work: impl FnOnce(&mut Exchange<R, H, Rings<H::Memory>>) -> Result<T, String>,
    ) -> Result<T, String> {
        self.exchange.hardware.hold()?;
        let result = work(&mut self.exchange);
        self.exchange.hardware.release();
        result
    }

    pub fn command(&mut self, name: commands::Name, content: &[u8]) -> Result<Vec<u8>, String> {
        self.awake(|exchange| exchange.command(name, content))
    }

    /// Gives a command that the card answers with a number.
    pub fn ask(&mut self, name: commands::Name, content: &[u8]) -> Result<u32, String> {
        self.awake(|exchange| exchange.ask(name, content))
    }
}

impl<R: Memory, H: Host> radio::Card for Card<R, H> {
    fn address(&self) -> [u8; 6] {
        self.address
    }

    fn channels(&self) -> &[u8] {
        &self.channels
    }

    fn now(&self) -> Duration {
        self.exchange.hardware.host.now()
    }

    fn look(&mut self) -> Result<(), String> {
        self.exchange.look()
    }

    fn next_note(&mut self) -> Option<Note> {
        const HAS_ENDED: u32 = 1 << 1;
        while let Some(packet) = self.exchange.next_packet() {
            let data = &packet.data;
            let number = |offset| u32_at(data, offset).unwrap_or(0);
            let note = match (packet.group, packet.code, 0) {
                commands::HEARD => {
                    self.signal = Signal::read(data);
                    None
                }
                commands::RECEIVED => {
                    let frame = self.signal.and_then(|signal| signal.frame(data));
                    frame.map(Note::Frame)
                }
                commands::SCAN_DONE => Some(Note::ScanDone),
                commands::SCAN_ROUND_DONE => Some(Note::ScanRoundDone),
                commands::STAYS_ON_CHANNEL => {
                    let is_ours = self.stay.is_some() && self.stay == u32_at(data, 8);
                    let has_ended = is_ours && number(16) & HAS_ENDED != 0;
                    has_ended.then(|| {
                        self.stay = None;
                        Note::LeftChannel
                    })
                }
                commands::MISSED_BEACONS => Some(Note::Missed(number(4))),
                commands::TOO_HOT => Some(Note::TooHot(number(0) as u16)),
                _ => None,
            };
            if note.is_some() {
                return note;
            }
        }
        None
    }

    fn has_room(&self) -> bool {
        self.exchange.rings.has_room()
    }

    fn send(&mut self, header: &[u8; HEADER], content: &[u8], way: Way) {
        let about = (self.protects, self.exchange.rings.tries());
        let frame = prepare(header, content, way, about, self.key.as_mut());
        if let Some(frame) = frame {
            self.exchange.starts_to_send();
            let Exchange {
                hardware, rings, ..
            } = &mut self.exchange;
            rings.send(hardware, (&frame.head, &frame.content), frame.words);
        }
    }

    fn wait_until_sent(&mut self, limit: Duration) -> Result<(), String> {
        self.exchange.wait_until_sent(limit)
    }

    fn scan(&mut self, name: &[u8], is_joined: bool) -> Result<(), String> {
        let order = scan(self.address, &self.channels, self.paths.1, name, is_joined);
        self.command(commands::SCAN, &order).map(drop)
    }

    fn end_scan(&mut self) -> Result<(), String> {
        const WILL_END: u32 = 1;
        if self.ask(commands::END_SCAN, &[])? == WILL_END {
            // Its last words must not end the next scan.
            self.exchange.forget(LAST_WORD, commands::SCAN_DONE)?;
        }
        self.exchange
            .forget(Duration::ZERO, commands::SCAN_ROUND_DONE)
    }

    fn tune(&mut self, connection: &Connection) -> Result<bool, String> {
        let worked = self.build(connection)?;
        if !worked {
            self.take_down()?;
        }
        Ok(worked)
    }

    fn stay(&mut self, station: &Station) -> Result<(), String> {
        self.stay_on_channel(station)
    }

    fn settle(&mut self, connection: &Connection, beat: Beat) -> Result<(), String> {
        self.complete(connection, beat)
    }

    fn add_key(&mut self, key: &RadioKey, station: &Station) -> Result<bool, String> {
        self.give_key(key, station)
    }

    fn remove_key(&mut self, kind: RadioKeyKind, id: u8) -> Result<(), String> {
        self.take_key(kind, id)
    }

    fn leave(&mut self, connection: &Connection) -> Result<(), String> {
        self.undo(connection)
    }

    fn stop(&self) {
        boot::stop(&self.exchange.hardware);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn measurements_are_kept_in_order() {
        let mut all = Measurements::new();
        let mut add = |kind: u16, length: u16, content: &[u8]| {
            let data = Bytes::default().u16(kind).u16(length).put(content);
            add_measurement(&mut all, data.0)
        };
        add(5, 3, &[1, 0, 7]);
        add(4, 2, &[8, 0]);
        add(4, 2, &[9, 0]);
        add(5, 3, &[0, 0, 8, 99]);
        add(1, 1, &[1]);
        add(1, 1, &[2]);
        add(2, 0, &[]);
        add(2, 9, &[1, 2]);
        add(3, 1, &[1]);
        assert_eq!(add(4, 2, &[]), None);
        let expected = [(1, 0), (4, 8), (5, 0), (5, 1)];
        assert_eq!(all.keys().copied().collect::<Vec<_>>(), expected);
        assert_eq!(all[&(1, 0)], [1, 0, 1, 0, 2], "the last one counts");
        assert_eq!(all[&(5, 0)], [5, 0, 3, 0, 0, 0, 8]);
    }
}
