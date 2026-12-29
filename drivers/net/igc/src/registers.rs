//! Registers of the card and how to work with them. `SOURCES.md` names the
//! source of every number. Those of the rings are in `evolos_e1000e`.

use crate::ring::Layout;
use core::time::Duration;
use evolos_cell::Memory;

/// Ends the sentence "the card ...".
pub type Reason = &'static str;

pub const CTRL: usize = 0x0000;
pub const STATUS: usize = 0x0008;
pub const EECD: usize = 0x0010;
pub const CTRL_EXT: usize = 0x0018;
pub const MDIC: usize = 0x0020;
pub const RCTL: usize = 0x0100;
pub const TCTL: usize = 0x0400;
pub const TIPG: usize = 0x0410;
pub const PHPM: usize = 0x0E14;
pub const ICR: usize = 0x1500;
pub const IMC: usize = 0x150C;
pub const EIMC: usize = 0x1528;
pub const SRRCTL: usize = 0x280C;
pub const RXDCTL: usize = 0x2828;
pub const TXDCTL: usize = 0x3828;
pub const RXCSUM: usize = 0x5000;
pub const MTA: usize = 0x5200;
pub const RAL: usize = 0x5400;
pub const RAH: usize = 0x5404;
pub const WUC: usize = 0x5800;
pub const MANC: usize = 0x5820;
pub const SWSM: usize = 0x5B50;
pub const FWSM: usize = 0x5B54;
pub const SW_FW_SYNC: usize = 0x5B5C;

pub mod ctrl {
    pub const MASTER_DISABLE: u32 = 1 << 2;
    pub const LINK_UP: u32 = 1 << 6;
    pub const FORCE_SPEED: u32 = 1 << 11;
    pub const FORCE_DUPLEX: u32 = 1 << 12;
    pub const RESET: u32 = 1 << 29;
    pub const PHY_RESET: u32 = 1 << 31;
}

pub mod status {
    pub const FULL_DUPLEX: u32 = 1 << 0;
    pub const LINK: u32 = 1 << 1;
    pub const SPEED_100: u32 = 1 << 6;
    pub const SPEED_1000: u32 = 1 << 7;
    pub const MASTER: u32 = 1 << 19;
    /// Only together with `SPEED_1000`.
    pub const SPEED_2500: u32 = 1 << 22;
}

pub mod eecd {
    /// The card has read its permanent memory.
    pub const WAS_READ: u32 = 1 << 9;
}

pub mod ctrl_ext {
    pub const DRIVER_LOADED: u32 = 1 << 28;
}

pub mod rctl {
    pub const ENABLE: u32 = 1 << 1;
    /// Every multicast frame. IPv6 finds its neighbors with them.
    pub const MULTICAST: u32 = 1 << 4;
    pub const BROADCAST: u32 = 1 << 15;
    pub const STRIP_CHECKSUM: u32 = 1 << 26;
}

pub mod rxcsum {
    /// The card checks nothing for us but its own checksum of a frame.
    pub const OFFLOADS: u32 = 1 << 8 | 1 << 9 | 1 << 11;
}

pub mod tctl {
    pub const ENABLE: u32 = 1 << 1;
    pub const PAD: u32 = 1 << 3;
    pub const COLLISION_THRESHOLD: u32 = 15 << 4;
    pub const COLLISION_DISTANCE: u32 = 63 << 12;
    pub const RETRY_LATE: u32 = 1 << 24;
}

pub mod phpm {
    pub const DISCONNECT: u32 = 1 << 5;
    pub const RESET_DONE: u32 = 1 << 8;
}

pub mod manc {
    pub const KEEP_PHY: u32 = 1 << 18;
}

pub mod swsm {
    /// Reading the register sets it, so whoever reads a zero has it.
    pub const DRIVER: u32 = 1 << 0;
    /// Only stays set while the firmware does not have it.
    pub const SOFTWARE: u32 = 1 << 1;
}

pub mod sw_fw_sync {
    pub const SOFTWARE_USES_PHY: u32 = 1 << 1;
    pub const FIRMWARE_USES_PHY: u32 = 1 << 17;
}

pub mod mdic {
    pub const REGISTER: u32 = 0x1F << 16;
    pub const WRITE: u32 = 1 << 26;
    pub const READ: u32 = 2 << 26;
    pub const READY: u32 = 1 << 28;
    pub const ERROR: u32 = 1 << 30;
}

pub const ADDRESS_VALID: u32 = 1 << 31;

/// One buffer of 2 KiB for each frame.
pub const BUFFERS: u32 = 2 | 1 << 25;
pub const QUEUE_ENABLE: u32 = 1 << 25;
/// The card reports every frame at once, since the driver only looks at the
/// memory.
pub const RECEIVE_QUEUE: u32 = 8 | 8 << 8 | 1 << 16;
pub const SEND_QUEUE: u32 = 8 | 1 << 8;

pub const ADVANCED: Layout = Layout {
    damaged: 1 << 31,
    command: 3 << 20 | 1 << 29,
    total: Some(14),
};

/// The card, and `pause` to give it time.
pub struct Hardware<R, P> {
    pub registers: R,
    pub pause: P,
}

impl<R: Memory, P: Fn(Duration)> Hardware<R, P> {
    pub fn read(&self, register: usize) -> u32 {
        self.registers.read(register)
    }

    pub fn write(&self, register: usize, value: u32) {
        self.registers.write(register, value);
    }

    pub fn change(&self, register: usize, clear: u32, set: u32) {
        self.write(register, self.read(register) & !clear | set);
    }

    pub fn has(&self, register: usize, bit: u32) -> bool {
        self.read(register) & bit != 0
    }

    pub fn pause(&self, milliseconds: u64) {
        (self.pause)(Duration::from_millis(milliseconds));
    }

    /// Reading anything makes sure that all writes have arrived.
    pub fn flush(&self) {
        self.read(STATUS);
    }

    /// Returns whether it happened in time.
    pub fn wait_until(
        &self,
        attempts: usize,
        milliseconds: u64,
        happened: impl Fn(&Self) -> bool,
    ) -> bool {
        (0..attempts).any(|_| {
            let happened = happened(self);
            if !happened {
                self.pause(milliseconds);
            }
            happened
        })
    }

    pub fn no_interrupts(&self) {
        self.write(IMC, u32::MAX);
        self.write(EIMC, u32::MAX);
        self.read(ICR);
    }

    /// Ends all traffic first, so the card touches no memory during the reset.
    pub fn reset(&self) -> Result<(), Reason> {
        self.change(CTRL, 0, ctrl::MASTER_DISABLE);
        // The reset follows in any case.
        self.wait_until(80, 1, |card| !card.has(STATUS, status::MASTER));
        self.no_interrupts();
        self.write(RCTL, 0);
        self.write(TCTL, tctl::PAD);
        self.flush();
        self.pause(10);

        self.change(CTRL, 0, ctrl::RESET);
        // The card must be left alone meanwhile.
        self.pause(10);
        if !self.wait_until(100, 1, |card| !card.has(CTRL, ctrl::RESET)) {
            return Err("does not come back from its reset");
        }
        // Without it there is no valid address, and that is checked later.
        self.wait_until(100, 1, |card| card.has(EECD, eecd::WAS_READ));
        self.no_interrupts();
        self.write(WUC, 0);
        Ok(())
    }

    /// Head and tail start at zero when a queue goes on, so it goes off first.
    pub fn stop_queue(&self, control: usize) {
        self.write(control, 0);
        // The reset has emptied the queue in any case.
        self.wait_until(100, 1, |card| !card.has(control, QUEUE_ENABLE));
    }

    /// The card ignores a new tail before this.
    pub fn start_queue(&self, control: usize, thresholds: u32) -> Result<(), Reason> {
        self.write(control, thresholds | QUEUE_ENABLE);
        let is_on = self.wait_until(100, 1, |card| card.has(control, QUEUE_ENABLE));
        is_on.then_some(()).ok_or("does not start its queues")
    }
}
