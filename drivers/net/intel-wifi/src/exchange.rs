//! Talks with the running program in the card: commands, answers and what the
//! card says on its own.

use crate::bytes::u32_at;
use crate::commands::{Name, RECEIVED, REFUSED, SEND, is_name};
use crate::hardware::{Hardware, Host, micros, millis};
use crate::registers::*;
use crate::ring::{Packet, Rings};
use crate::wake::check_switch;
use alloc::{collections::VecDeque, format, string::String, vec::Vec};
use core::time::Duration;
use evolos_cell::Memory;

const FAILED: u8 = 0x40;
/// More packets than this wait only while the card floods the driver.
const MAX_PACKETS: usize = 512;

pub const ANSWER: Duration = millis(1000);
pub const PREPARATION: Duration = millis(2000);
/// Even at the slowest rate, a frame is gone or given up long before.
const SENDING: Duration = millis(15_000);

pub struct Exchange<R, H, Q> {
    pub hardware: Hardware<R, H>,
    pub rings: Q,
    /// Where the program in the card notes its errors.
    pub errors: Vec<u32>,
    packets: VecDeque<Packet>,
    /// When the card was last done with a frame, or got the first one.
    progress: Duration,
}

impl<R: Memory, H: Host, Q: Rings<R, H>> Exchange<R, H, Q> {
    pub fn new(hardware: Hardware<R, H>, rings: Q) -> Self {
        Exchange {
            hardware,
            rings,
            errors: Vec::new(),
            packets: VecDeque::new(),
            progress: Duration::ZERO,
        }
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
            check_switch(&self.hardware)?;
        }
        if causes & PROGRAM_FAILED != 0 {
            return Err(self.error());
        }
        if causes & CARD_FAILED != 0 {
            return Err("stopped with an error".into());
        }
        for packet in self.rings.receive(&self.hardware) {
            if is_name(&packet, SEND) {
                if let Some(end) = self.rings.read_sent(&packet.data) {
                    self.rings.sent(end);
                    self.progress = self.hardware.host.now();
                }
            } else if self.packets.len() < MAX_PACKETS || !is_name(&packet, RECEIVED) {
                self.packets.push_back(packet);
            }
        }
        let is_late = self.hardware.host.now() >= self.progress + SENDING;
        match self.rings.waiting() > 0 && is_late {
            true => Err("does not send any more".into()),
            false => Ok(()),
        }
    }

    /// Has to be called before a frame goes to the card.
    pub fn starts_to_send(&mut self) {
        if self.rings.waiting() == 0 {
            self.progress = self.hardware.host.now();
        }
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
            let tables = self.errors.iter();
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

    /// Nothing that the card said before counts any more.
    pub fn forget_all(&mut self) {
        self.packets.clear();
    }

    /// Waits for a packet, at most until the limit.
    fn find(
        &mut self,
        limit: Duration,
        is_it: impl Fn(&Packet) -> bool,
    ) -> Result<Option<Packet>, String> {
        let end = self.hardware.host.now() + limit;
        loop {
            self.look()?;
            let index = self.packets.iter().position(&is_it);
            let packet = index.and_then(|index| self.packets.remove(index));
            if packet.is_some() || self.hardware.host.now() >= end {
                return Ok(packet);
            }
            self.hardware.host.pause(micros(50));
        }
    }

    /// Drops a packet that should come soon and that nobody needs any more.
    pub fn forget(&mut self, limit: Duration, name: Name) -> Result<(), String> {
        self.find(limit, |packet| is_name(packet, name)).map(drop)
    }

    pub fn wait(&mut self, name: Name, limit: Duration) -> Result<Vec<u8>, String> {
        let packet = self.find(limit, |packet| is_name(packet, name))?;
        Ok(packet.ok_or("does not answer")?.data)
    }

    /// Gives a command and waits for the answer.
    pub fn command(&mut self, name: Name, content: &[u8]) -> Result<Vec<u8>, String> {
        let (group, code, _) = name;
        let at = |reason: String| format!("{reason}, at the command {group}/{code:#04x}");
        let place = self.rings.command(&self.hardware, name, content);
        let is_answer = |packet: &Packet| (packet.queue, packet.place) == (0, place);
        let answer = self.find(ANSWER, is_answer).map_err(at)?;
        let answer = answer.ok_or_else(|| at("does not answer".into()))?;
        if answer.group & FAILED != 0 || is_name(&answer, REFUSED) {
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
}
