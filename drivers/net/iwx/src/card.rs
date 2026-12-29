//! The card with its running program: commands, answers and what the card
//! says about itself.

use crate::boot;
use crate::bytes::{Bytes, u16_at, u32_at};
use crate::chip::{Chip, Program, Settings, settings};
use crate::commands::{self, Name};
use crate::hardware::{Hardware, Host, micros, millis};
use crate::image::{Image, extra};
use crate::registers::*;
use crate::ring::{Packet, Rings};
use alloc::{collections::VecDeque, format, string::String, vec::Vec};
use core::time::Duration;
use evolos_cell::Memory;

const RUNS_WELL: u16 = 0xcafe;
const FAILED: u8 = 0x40;
/// Tables about errors are always above this place in the card.
const INNER_MEMORY: u32 = 0x40_0000;
/// More packets than this wait only while the card floods the driver.
const MAX_PACKETS: usize = 512;

const ANSWER: Duration = millis(1000);
const PREPARATION: Duration = millis(2000);
/// Even at the slowest rate, a frame is gone or given up long before.
const SENDING: Duration = millis(15_000);

/// In what the card says about a channel.
const IS_USABLE: u32 = 1 << 0;
const HAS_HIGH_BAND: u32 = 1 << 1;

/// Channels above this are in the band of 5 GHz.
pub const LAST_OF_LOW_BAND: u8 = 14;

pub struct Card<R, H: Host> {
    pub hardware: Hardware<R, H>,
    pub rings: Rings<H::Memory>,
    pub address: [u8; 6],
    /// One bit for each path to an antenna.
    pub receiving: u8,
    /// Where this card may be used, by its own word.
    pub channels: Vec<u8>,
    packets: VecDeque<Packet>,
    errors: [u32; 2],
    /// When the card was last done with a frame, or got the first one.
    progress: Duration,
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
        let mut card = Card {
            rings: rings.ok_or("gets no memory for its packets")?,
            hardware,
            address: [0; 6],
            receiving: 0,
            channels: Vec::new(),
            packets: VecDeque::new(),
            errors: [0; 2],
            progress: Duration::ZERO,
        };
        let result = card.start_all(settings, device);
        if result.is_err() {
            card.stop();
        }
        result.map(|()| card)
    }

    fn start_all(&mut self, settings: Settings, device: u16) -> Result<(), String> {
        boot::start_card(&self.hardware, settings)?;
        let hardware = &self.hardware;
        let chip = Chip::new(hardware.read(REVISION), hardware.read(RADIO));
        let program = chip.program(device)?;
        let file = hardware.host.file(program.file);
        let file = file.ok_or_else(|| format!("needs the file {}", program.file))?;
        let image = Image::read(file)?;
        boot::start_program(hardware, settings, &self.rings, &image)?;
        let alive = self.wait(commands::RUNS, ANSWER)?;
        let alive = Alive::read(&alive).ok_or("does not accept its program")?;
        self.errors = alive.errors;
        if settings.is_new && alive.number != [0; 3] {
            self.give_extra(chip, program, alive.number)?;
        }
        self.command(commands::PREPARE, &commands::PREPARE_ALL.to_le_bytes())?;
        self.command(commands::NO_MORE_SETTINGS, &[0; 4])?;
        self.wait(commands::PREPARED, PREPARATION)?;
        self.set_up(settings, program, &image)
    }

    fn give_extra(&mut self, chip: Chip, program: Program, number: [u32; 3]) -> Result<(), String> {
        let file = program.extra.and_then(|name| self.hardware.host.file(name));
        let pieces = file.and_then(|file| extra(file, number, chip.kind, chip.radio));
        let pieces = pieces.unwrap_or_default();
        self.hardware.hold()?;
        let result = boot::give_extra(&self.hardware, &self.rings, &pieces)
            .and_then(|()| self.wait(commands::EXTRA_DONE, PREPARATION));
        self.hardware.release();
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
        let sending = paths(image.sending_paths(), at(12)?);
        self.receiving = paths(image.receiving_paths(), at(16)?);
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
        self.hardware.hold()?;
        let read = |register| {
            let [d, c, b, a] = self.hardware.read(register).to_le_bytes();
            let [f, e, _, _] = self.hardware.read(register + 4).to_le_bytes();
            [a, b, c, d, e, f]
        };
        let addresses = [ADDRESS_OF_BOARD, ADDRESS_OF_CARD].map(read);
        self.hardware.release();
        let address = addresses.into_iter().find(|address| is_real(*address));
        Ok(address.ok_or("has no address")?)
    }

    /// Looks what happened and collects new packets.
    pub fn look(&mut self) -> Result<(), String> {
        let causes = self.hardware.read(CAUSES);
        if causes == u32::MAX || causes & 0xffff_fff0 == 0xa5a5_a5a0 {
            return Err("does not answer any more".into());
        }
        if causes != 0 {
            self.hardware.write(CAUSES, causes);
            self.hardware.write(TRANSFERS, TRANSFERS_RECEIVED);
        }
        if causes & PROGRAM_RUNS != 0 {
            self.rings.offer(&self.hardware);
        }
        if causes & RADIO_SWITCHED != 0 {
            boot::check_switch(&self.hardware)?;
        }
        if causes & PROGRAM_FAILED != 0 {
            return Err(self.error());
        }
        if causes & CARD_FAILED != 0 {
            return Err("stopped with an error".into());
        }
        for packet in self.rings.receive(&self.hardware) {
            if is_name(&packet, commands::SEND) {
                self.read_sent(&packet.data);
            } else if self.packets.len() < MAX_PACKETS || !is_name(&packet, commands::RECEIVED) {
                self.packets.push_back(packet);
            }
        }
        let is_late = self.hardware.host.now() >= self.progress + SENDING;
        match self.rings.waiting() > 0 && is_late {
            true => Err("does not send any more".into()),
            false => Ok(()),
        }
    }

    /// The card says up to which place it is done with the frames.
    fn read_sent(&mut self, data: &[u8]) {
        let is_single = data.first().is_some_and(|count| *count <= 1);
        let end = u32_at(data, 44).and_then(|end| u16::try_from(end).ok());
        if let Some(end) = end.filter(|_| is_single) {
            self.rings.sent(end);
            self.progress = self.hardware.host.now();
        }
    }

    /// Hands over a frame, see [`Rings::send`].
    pub fn send(&mut self, parts: (&[u8], &[u8]), length: usize) {
        if self.rings.waiting() == 0 {
            self.progress = self.hardware.host.now();
        }
        self.rings
            .send(&self.hardware, commands::SEND.1, parts, length);
    }

    /// Waits until the card is done with all frames, but not longer.
    pub fn wait_until_sent(&mut self, limit: Duration) -> Result<(), String> {
        let end = self.hardware.host.now() + limit;
        while self.rings.waiting() > 0 && self.hardware.host.now() < end {
            self.look()?;
            self.hardware.host.pause(micros(50));
        }
        Ok(())
    }

    /// The program in the card failed. It leaves a number that says why.
    fn error(&self) -> String {
        let mut numbers = Vec::new();
        if self.hardware.hold().is_ok() {
            let tables = self.errors.iter().filter(|table| **table >= INNER_MEMORY);
            numbers.extend(tables.map(|table| self.hardware.read_inner(*table)));
            self.hardware.release();
        }
        match numbers.iter().find(|[is_valid, _]| *is_valid != 0) {
            Some([_, number]) => format!("stopped with the error {number:#x}"),
            None => "stopped with an unknown error".into(),
        }
    }

    pub fn next_packet(&mut self) -> Option<Packet> {
        self.packets.pop_front()
    }

    fn wait_for(
        &mut self,
        limit: Duration,
        is_it: impl Fn(&Packet) -> bool,
    ) -> Result<Packet, String> {
        let end = self.hardware.host.now() + limit;
        loop {
            self.look()?;
            let index = self.packets.iter().position(&is_it);
            if let Some(packet) = index.and_then(|index| self.packets.remove(index)) {
                return Ok(packet);
            }
            if self.hardware.host.now() >= end {
                return Err("does not answer".into());
            }
            self.hardware.host.pause(micros(50));
        }
    }

    /// Drops a packet that should come soon and that nobody needs any more.
    pub fn forget(
        &mut self,
        limit: Duration,
        is_it: impl Fn(&Packet) -> bool,
    ) -> Result<(), String> {
        let end = self.hardware.host.now() + limit;
        loop {
            self.look()?;
            let index = self.packets.iter().position(&is_it);
            let packet = index.and_then(|index| self.packets.remove(index));
            if packet.is_some() || self.hardware.host.now() >= end {
                return Ok(());
            }
            self.hardware.host.pause(micros(50));
        }
    }

    fn wait(&mut self, name: Name, limit: Duration) -> Result<Vec<u8>, String> {
        let packet = self.wait_for(limit, |packet| is_name(packet, name))?;
        Ok(packet.data)
    }

    /// Gives a command and waits for the answer.
    pub fn command(&mut self, name: Name, content: &[u8]) -> Result<Vec<u8>, String> {
        let (group, code, _) = name;
        let place = self.rings.command(&self.hardware, name, content);
        let is_answer = |packet: &Packet| (packet.queue, packet.place) == (0, place);
        let answer = self
            .wait_for(ANSWER, is_answer)
            .map_err(|reason| format!("{reason}, at the command {group}/{code:#04x}"))?;
        if answer.group & FAILED != 0 || is_name(&answer, commands::REFUSED) {
            return Err(format!("refuses the command {group}/{code:#04x}"));
        }
        Ok(answer.data)
    }

    /// Gives a command that the card answers with a number.
    pub fn ask(&mut self, name: Name, content: &[u8]) -> Result<u32, String> {
        let answer = self.command(name, content)?;
        let number = u32_at(&answer, 0).filter(|_| answer.len() == 4);
        Ok(number.ok_or("gives an answer without a number")?)
    }

    pub fn stop(&self) {
        boot::stop(&self.hardware);
    }
}

pub fn is_name(packet: &Packet, (group, code, _): Name) -> bool {
    (packet.group, packet.code) == (group, code)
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
