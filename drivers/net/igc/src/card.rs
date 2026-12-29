//! The network card: start, and frames in both directions.

use crate::{
    registers::*,
    ring::{Receiving, Sending},
};
use alloc::{format, string::String, vec::Vec};
use core::time::Duration;
use evolos_cell::{DeviceMemory, Memory};
use evolos_protocol::{Broken, Ethernet};

/// Gaps between frames, in units of the card.
const FRAME_GAPS: u32 = 8 | 8 << 10 | 6 << 20;
/// The part of them between two frames that follow each other.
const NEXT_FRAME: u32 = 0x3FF;
const USUAL_GAP: u32 = 8;
/// The first I225 lose frames at 2.5 gigabits with a smaller one, and one of
/// them may be at the other end of the cable.
const WIDE_GAP: u32 = 11;
/// How long the card may take to send one frame.
const PATIENCE: Duration = Duration::from_secs(5);
const SPEED: u32 = status::SPEED_100 | status::SPEED_1000 | status::SPEED_2500;
/// Numbers that tell a developer in which state the card was.
const DIAGNOSIS: [usize; 4] = [STATUS, CTRL_EXT, FWSM, SW_FW_SYNC];

type Prepared<M> = ([u8; 6], Receiving<M>, Sending<M>);

pub struct Card<R, P, M> {
    hardware: Hardware<R, P>,
    address: [u8; 6],
    receiving: Receiving<M>,
    sending: Sending<M>,
    /// Cable and speed as the driver last saw them.
    connection: u32,
    /// The frame that waits to be sent, and since when.
    waiting: Option<(usize, Duration)>,
}

impl<R: Memory, P: Fn(Duration), M: DeviceMemory> Card<R, P, M> {
    /// The reason of a failure continues the sentence "the card ...".
    pub fn start(registers: R, memory: [M; 2], pause: P) -> Result<Self, String> {
        let hardware = Hardware { registers, pause };
        match Self::prepare(&hardware, memory) {
            Ok((address, receiving, sending)) => Ok(Card {
                hardware,
                address,
                receiving,
                sending,
                connection: 0,
                waiting: None,
            }),
            Err(reason) => {
                let [a, b, c, d] = DIAGNOSIS.map(|register| hardware.read(register));
                Err(format!("{reason} ({a:x} {b:x} {c:x} {d:x})"))
            }
        }
    }

    fn prepare(card: &Hardware<R, P>, memory: [M; 2]) -> Result<Prepared<M>, Reason> {
        if card.read(STATUS) == u32::MAX {
            return Err("does not answer");
        }
        card.change(CTRL_EXT, 0, ctrl_ext::DRIVER_LOADED);
        card.reset()?;
        if card.read(STATUS) == u32::MAX {
            return Err("does not come back from its reset");
        }
        card.change(CTRL_EXT, 0, ctrl_ext::DRIVER_LOADED);
        let address = hardware_address(card).ok_or("has no valid address")?;
        (0..128).for_each(|group| card.write(MTA + group * 4, 0));

        card.change(
            CTRL,
            ctrl::FORCE_SPEED | ctrl::FORCE_DUPLEX | ctrl::MASTER_DISABLE,
            ctrl::LINK_UP,
        );
        // If the firmware keeps the PHY, it has set up the connection as well.
        if !card.has(MANC, manc::KEEP_PHY) {
            card.with_phy(|phy| {
                phy.reset()?;
                card.change(PHPM, phpm::DISCONNECT, 0);
                phy.negotiate()
            })?;
        }

        let [receive, send] = memory;
        card.stop_queue(TXDCTL);
        let sending = Sending::new(send, &card.registers, &ADVANCED);
        card.start_queue(TXDCTL, SEND_QUEUE)?;
        card.write(TIPG, FRAME_GAPS);
        card.write(
            TCTL,
            tctl::ENABLE
                | tctl::PAD
                | tctl::COLLISION_THRESHOLD
                | tctl::COLLISION_DISTANCE
                | tctl::RETRY_LATE,
        );

        card.stop_queue(RXDCTL);
        card.change(RXCSUM, rxcsum::OFFLOADS, 0);
        let receiving = Receiving::new(receive, &card.registers, &ADVANCED);
        card.write(SRRCTL, BUFFERS);
        card.start_queue(RXDCTL, RECEIVE_QUEUE)?;
        let accepted = rctl::MULTICAST | rctl::BROADCAST;
        card.write(RCTL, rctl::ENABLE | accepted | rctl::STRIP_CHECKSUM);
        receiving.open(&card.registers);
        Ok((address, receiving, sending))
    }
}

impl<R: Memory, P: Fn(Duration), M: DeviceMemory> Ethernet for Card<R, P, M> {
    fn address(&self) -> [u8; 6] {
        self.address
    }

    fn has_cable(&mut self) -> bool {
        let status = self.hardware.read(STATUS);
        if status == u32::MAX {
            return false;
        }
        let connection = status & (status::LINK | SPEED | status::FULL_DUPLEX);
        if connection != self.connection {
            self.connection = connection;
            let gap = match self.speed() {
                Some(2500) => WIDE_GAP,
                _ => USUAL_GAP,
            };
            self.hardware.change(TIPG, NEXT_FRAME, gap);
        }
        status & status::LINK != 0
    }

    fn speed(&mut self) -> Option<u32> {
        if self.connection & status::LINK == 0 {
            return None;
        }
        let speed = self.connection & SPEED;
        Some(match speed {
            0 => 10,
            status::SPEED_100 => 100,
            _ if speed & status::SPEED_2500 != 0 => 2500,
            _ => 1000,
        })
    }

    fn has_stopped(&mut self, time: Duration) -> bool {
        let receiving = self.hardware.read(RCTL);
        if receiving == u32::MAX || receiving & rctl::ENABLE == 0 {
            return true;
        }
        let frame = self.sending.waiting();
        self.waiting = match (frame, self.waiting) {
            _ if self.connection & status::LINK == 0 => None,
            (Some(frame), Some((last, since))) if frame == last => Some((frame, since)),
            (frame, _) => frame.map(|frame| (frame, time)),
        };
        let since = self.waiting.map_or(time, |(_, since)| since);
        time.saturating_sub(since) >= PATIENCE
    }

    fn receive(&mut self) -> Result<Option<Vec<u8>>, Broken> {
        self.receiving.receive(&self.hardware.registers)
    }

    fn send(&mut self, frame: &[u8]) -> Result<bool, Broken> {
        Ok(self.sending.send(&self.hardware.registers, frame))
    }
}

/// The card reads its address from its permanent memory during a reset.
fn hardware_address<R: Memory, P: Fn(Duration)>(card: &Hardware<R, P>) -> Option<[u8; 6]> {
    let (low, high) = (card.read(RAL), card.read(RAH));
    let [a, b, c, d] = low.to_le_bytes();
    let [e, f, ..] = high.to_le_bytes();
    let address = [a, b, c, d, e, f];
    let is_valid = high & ADDRESS_VALID != 0 && a & 1 == 0 && address != [0; 6];
    is_valid.then_some(address)
}

#[cfg(test)]
mod tests;
