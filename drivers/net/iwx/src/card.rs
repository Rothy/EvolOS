//! The card with its running program, and what it says about itself.

use crate::boot;
use crate::chip::{Chip, Program, Settings, settings};
use crate::commands;
use crate::frames::{describe, read};
use crate::image::{Image, extra};
use crate::registers::*;
use crate::ring::Rings;
use crate::scan::scan;
use alloc::{format, string::String, vec::Vec};
use core::time::Duration;
use evolos_cell::Memory;
use evolos_intel_wifi::bytes::{Bytes, u16_at, u32_at};
use evolos_intel_wifi::exchange::{ANSWER, Exchange, PREPARATION};
use evolos_intel_wifi::frames::{HEADER, Way};
use evolos_intel_wifi::hardware::{Hardware, Host};
use evolos_intel_wifi::image::{receiving_paths, sending_paths};
use evolos_intel_wifi::radio::{self, LAST_WORD, Note};
use evolos_intel_wifi::station::{Beat, Connection, LAST_OF_LOW_BAND};
use evolos_protocol::{RadioKey, RadioKeyKind, Station};

const RUNS_WELL: u16 = 0xcafe;
/// Tables about errors are always above this place in the card.
const INNER_MEMORY: u32 = 0x40_0000;

/// In what the card says about a channel.
const IS_USABLE: u32 = 1 << 0;
const HAS_HIGH_BAND: u32 = 1 << 1;

pub struct Card<R, H: Host> {
    pub exchange: Exchange<R, H, Rings<H::Memory>>,
    pub address: [u8; 6],
    /// One bit for each path to an antenna.
    pub receiving: u8,
    pub channels: Vec<u8>,
    /// How many parts of a connection the card has, see [`Card::build`].
    pub parts: u8,
}

/// All channels of 2.4 and 5 GHz, in the order in which the card lists them.
fn all_channels() -> impl Iterator<Item = u8> {
    (1..=14)
        .chain((36..=144).step_by(4))
        .chain((149..=181).step_by(4))
}

fn usable(list: &[u8], has_high_band: bool) -> Vec<u8> {
    let flags = list.as_chunks::<4>().0.iter().copied();
    all_channels()
        .zip(flags.map(u32::from_le_bytes))
        .filter(|(channel, flags)| {
            flags & IS_USABLE != 0 && (has_high_band || *channel <= LAST_OF_LOW_BAND)
        })
        .map(|(channel, _)| channel)
        .collect()
}

fn is_real(address: [u8; 6]) -> bool {
    const PLACEHOLDER: [u8; 6] = [0x02, 0xcc, 0xaa, 0xff, 0xee, 0x00];
    address[0] & 1 == 0 && address != [0; 6] && address != PLACEHOLDER
}

/// What the card tells when its program runs.
struct Alive {
    errors: [u32; 2],
    number: [u32; 3],
}

impl Alive {
    fn read(data: &[u8]) -> Option<Alive> {
        let at = |offset| u32_at(data, offset);
        if u16_at(data, 0)? != RUNS_WELL {
            return None;
        }
        Some(Alive {
            errors: [at(20)?, at(108)?],
            number: [at(116)?, at(120)?, at(124)?],
        })
    }
}

impl<R: Memory, H: Host> Card<R, H> {
    /// Starts the card. A reason why it does not work continues the sentence
    /// "the card ...".
    pub fn start(registers: R, host: H, device: u16) -> Result<Self, String> {
        let settings = settings(device).ok_or("is of a kind that EvolOS does not know yet")?;
        let hardware = Hardware::new(registers, host, settings.is_new);
        let rings = Rings::new(&hardware.host, settings.is_new);
        let rings = rings.ok_or("gets no memory for its packets")?;
        let mut card = Card {
            exchange: Exchange::new(hardware, rings),
            address: [0; 6],
            receiving: 0,
            channels: Vec::new(),
            parts: 0,
        };
        let result = card.start_all(settings, device);
        if result.is_err() {
            boot::stop(&card.exchange.hardware);
        }
        result.map(|()| card)
    }

    fn start_all(&mut self, settings: Settings, device: u16) -> Result<(), String> {
        let hardware = &self.exchange.hardware;
        boot::start_card(hardware, settings)?;
        let chip = Chip::new(hardware.read(REVISION), hardware.read(RADIO));
        let program = chip.program(device)?;
        let file = hardware.host.file(program.file);
        let file = file.ok_or_else(|| format!("needs the file {}", program.file))?;
        let image = Image::read(&file)?;
        boot::start_program(hardware, settings, &self.exchange.rings, &image)?;
        let alive = self.exchange.wait(commands::RUNS, ANSWER)?;
        let alive = Alive::read(&alive).ok_or("does not accept its program")?;
        let tables = alive.errors.into_iter();
        self.exchange.errors = tables.filter(|table| *table >= INNER_MEMORY).collect();
        if settings.is_new && alive.number != [0; 3] {
            self.give_extra(chip, program, alive.number)?;
        }
        self.command(commands::PREPARE, &commands::PREPARE_ALL.to_le_bytes())?;
        self.command(commands::NO_MORE_SETTINGS, &[0; 4])?;
        self.exchange.wait(commands::PREPARED, PREPARATION)?;
        self.set_up(settings, program, &image)
    }

    fn give_extra(&mut self, chip: Chip, program: Program, number: [u32; 3]) -> Result<(), String> {
        let hardware = &self.exchange.hardware;
        let file = program.extra.and_then(|name| hardware.host.file(name));
        let pieces = file.as_deref();
        let pieces = pieces.and_then(|file| extra(file, number, chip.kind, chip.radio));
        let pieces = pieces.unwrap_or_default();
        hardware.hold()?;
        let result = boot::give_extra(hardware, &self.exchange.rings, &pieces)
            .and_then(|()| self.exchange.wait(commands::EXTRA_DONE, PREPARATION));
        self.exchange.hardware.release();
        result.map(drop)
    }

    /// Reads what the card is and gives it its first settings.
    fn set_up(
        &mut self,
        settings: Settings,
        program: Program,
        image: &Image,
    ) -> Result<(), String> {
        let about = self.command(commands::ABOUT_CARD, &[0; 4])?;
        let at = |offset| u32_at(&about, offset).ok_or("says nothing about itself");
        let has_high_band = at(8)? & HAS_HIGH_BAND != 0;
        let paths = |of_program: u8, of_card: u32| match of_card as u8 {
            0 => of_program,
            of_card => of_program & of_card,
        };
        let sending = paths(sending_paths(image.radio), at(12)?);
        self.receiving = paths(receiving_paths(image.radio), at(16)?);
        let knows_country = at(20)? != 0;
        self.channels = usable(about.get(28..).unwrap_or_default(), has_high_band);
        self.address = self.read_address()?;

        self.command(commands::PATHS, &u32::from(sending).to_le_bytes())?;
        if program.picks_antenna {
            let calibration = Bytes::default().u32(image.radio).put(&image.calibration);
            self.command(commands::CALIBRATION, &calibration.0)?;
        }
        self.command(commands::BLUETOOTH, &commands::bluetooth())?;
        self.command(commands::CHIPSET, &commands::chipset(settings))?;
        self.command(commands::HEAT_LIMITS, &[0; 20])?;
        self.command(commands::POWER, &[0; 4])?;
        if knows_country {
            let answer = self.command(commands::COUNTRY, &commands::country())?;
            let list = answer.get(20..).ok_or("does not say where it may send")?;
            self.channels = usable(list, has_high_band);
        }
        let scan = commands::scan_settings(sending, self.receiving);
        self.command(commands::SCAN_SETTINGS, &scan)?;
        self.command(commands::BEACON_FILTER, &[0; 60])?;
        Ok(())
    }

    fn read_address(&self) -> Result<[u8; 6], String> {
        let hardware = &self.exchange.hardware;
        hardware.hold()?;
        let read = |register| {
            let [d, c, b, a] = hardware.read(register).to_le_bytes();
            let [f, e, _, _] = hardware.read(register + 4).to_le_bytes();
            [a, b, c, d, e, f]
        };
        let addresses = [ADDRESS_OF_BOARD, ADDRESS_OF_CARD].map(read);
        hardware.release();
        let address = addresses.into_iter().find(|address| is_real(*address));
        Ok(address.ok_or("has no address")?)
    }

    pub fn command(&mut self, name: commands::Name, content: &[u8]) -> Result<Vec<u8>, String> {
        self.exchange.command(name, content)
    }
}

/// Whether the card stopped to stay on the channel.
fn has_ended(data: &[u8]) -> bool {
    u32_at(data, 8) == Some(0) && u32_at(data, 12) == Some(0)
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
        let is_new = self.exchange.hardware.is_new;
        while let Some(packet) = self.exchange.next_packet() {
            let data = &packet.data;
            let number = |offset| u32_at(data, offset).unwrap_or(0);
            let note = match (packet.group, packet.code, 0) {
                commands::RECEIVED => read(data, is_new).map(Note::Frame),
                commands::SCAN_DONE => Some(Note::ScanDone),
                commands::SCAN_ROUND_DONE => Some(Note::ScanRoundDone),
                commands::STAYS_ON_CHANNEL => has_ended(data).then_some(Note::LeftChannel),
                commands::MISSED_BEACONS | commands::NEW_MISSED_BEACONS => {
                    Some(Note::Missed(number(4)))
                }
                commands::CHANNEL_CHANGES => Some(Note::Moves),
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
        self.exchange.starts_to_send();
        let Exchange {
            hardware, rings, ..
        } = &mut self.exchange;
        let head = describe(hardware.is_new, header, content.len(), way);
        let length = HEADER + content.len();
        rings.send(hardware, commands::SEND.1, (&head, content), length);
    }

    fn wait_until_sent(&mut self, limit: Duration) -> Result<(), String> {
        self.exchange.wait_until_sent(limit)
    }

    fn scan(&mut self, name: &[u8], is_joined: bool) -> Result<(), String> {
        let order = scan(self.address, &self.channels, name, is_joined);
        self.command(commands::SCAN, &order).map(drop)
    }

    fn end_scan(&mut self) -> Result<(), String> {
        self.command(commands::END_SCAN, &[0; 8])?;
        // Its last word must not end the next scan.
        self.exchange.forget(LAST_WORD, commands::SCAN_DONE)
    }

    fn tune(&mut self, connection: &Connection) -> Result<bool, String> {
        let worked = self.build(connection)?;
        match worked {
            true => drop(self.command(commands::STATISTICS, &1u32.to_le_bytes())?),
            false => self.take_down(&connection.station)?,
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
        self.give_key(key, station.safe_farewells).map(|()| true)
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
    fn channels_have_their_places_in_the_list() {
        let all: Vec<u8> = all_channels().collect();
        assert_eq!(all.len(), 51);
        assert_eq!((all[13], all[14], all[41], all[42]), (14, 36, 144, 149));
        assert_eq!(all[50], 181);
    }

    #[test]
    fn only_allowed_channels_are_used() {
        let mut flags = [0u32; 110];
        (flags[0], flags[12], flags[14], flags[60]) = (9, 8, 1, 1);
        let list = Bytes::default().all(&flags).0;
        assert_eq!(usable(&list, true), [1, 36]);
        assert_eq!(usable(&list, false), [1]);
        assert!(usable(&[], true).is_empty());
        assert_eq!(usable(&list[..7], true), [1]);
    }

    #[test]
    fn made_up_addresses_are_not_taken() {
        assert!(is_real([0x3c, 1, 2, 3, 4, 5]));
        assert!(!is_real([0; 6]));
        assert!(!is_real([0xff; 6]));
        assert!(!is_real([0x02, 0xcc, 0xaa, 0xff, 0xee, 0]));
    }

    #[test]
    fn a_start_that_failed_is_seen() {
        let alive = |status: u16| Bytes::default().u16(status).until(144).0;
        assert!(Alive::read(&alive(RUNS_WELL)).is_some());
        assert!(Alive::read(&alive(0xdead)).is_none());
        assert!(Alive::read(&alive(RUNS_WELL)[..100]).is_none());
        assert!(Alive::read(&[]).is_none());
    }
}
