//! Registers of the card and how to work with them. `SOURCES.md` names the
//! source of every number.

use core::time::Duration;
use evolos_cell::Memory;

/// Ends the sentence "the card ...".
pub type Reason = &'static str;

pub const CTRL: usize = 0x0000;
pub const STATUS: usize = 0x0008;
pub const EECD: usize = 0x0010;
pub const CTRL_EXT: usize = 0x0018;
pub const MDIC: usize = 0x0020;
pub const FEXTNVM4: usize = 0x0024;
pub const FEXTNVM: usize = 0x0028;
pub const FEXTNVM3: usize = 0x003C;
pub const ICR: usize = 0x00C0;
pub const IMC: usize = 0x00D8;
pub const FEXTNVM7: usize = 0x00E4;
pub const RCTL: usize = 0x0100;
pub const TCTL: usize = 0x0400;
pub const TIPG: usize = 0x0410;
pub const EXTCNF_CTRL: usize = 0x0F00;
pub const PHY_CTRL: usize = 0x0F10;
pub const IOSFPC: usize = 0x0F28;
pub const PBA: usize = 0x1000;
pub const PBECCSTS: usize = 0x100C;
pub const RDBAL: usize = 0x2800;
pub const RDBAH: usize = 0x2804;
pub const RDLEN: usize = 0x2808;
pub const RDH: usize = 0x2810;
pub const RDT: usize = 0x2818;
pub const RDTR: usize = 0x2820;
pub const RADV: usize = 0x282C;
pub const TDBAL: usize = 0x3800;
pub const TDBAH: usize = 0x3804;
pub const TDLEN: usize = 0x3808;
pub const TDH: usize = 0x3810;
pub const TDT: usize = 0x3818;
pub const TIDV: usize = 0x3820;
pub const TXDCTL: [usize; 2] = [0x3828, 0x3928];
pub const TADV: usize = 0x382C;
pub const TARC: [usize; 2] = [0x3840, 0x3940];
pub const RXCSUM: usize = 0x5000;
pub const RFCTL: usize = 0x5008;
pub const MTA: usize = 0x5200;
pub const RAL: usize = 0x5400;
pub const RAH: usize = 0x5404;
pub const WUFC: usize = 0x5808;
pub const GCR: usize = 0x5B00;
pub const H2ME: usize = 0x5B50;
pub const FWSM: usize = 0x5B54;
pub const GCR2: usize = 0x5B64;
pub const FEXTNVM11: usize = 0x5BBC;

pub mod ctrl {
    pub const MASTER_DISABLE: u32 = 1 << 2;
    pub const LINK_UP: u32 = 1 << 6;
    pub const FORCE_SPEED: u32 = 1 << 11;
    pub const FORCE_DUPLEX: u32 = 1 << 12;
    pub const PHY_POWER_OVERRIDE: u32 = 1 << 16;
    pub const PHY_POWER: u32 = 1 << 17;
    pub const MEMORY_ERRORS: u32 = 1 << 19;
    pub const RESET: u32 = 1 << 26;
    pub const PHY_RESET: u32 = 1 << 31;
}

pub mod status {
    pub const FULL_DUPLEX: u32 = 1 << 0;
    pub const LINK: u32 = 1 << 1;
    pub const SPEED: u32 = 3 << 6;
    pub const SPEED_10: u32 = 0;
    pub const SPEED_100: u32 = 1 << 6;
    pub const SPEED_1000: u32 = 2 << 6;
    pub const INIT_DONE: u32 = 1 << 9;
    pub const PHY_WAS_RESET: u32 = 1 << 10;
    pub const MASTER: u32 = 1 << 19;
}

pub mod ctrl_ext {
    pub const PHY_HAS_POWER: u32 = 1 << 2;
    pub const FORCE_SMBUS: u32 = 1 << 11;
    pub const NO_RELAXED_ORDER: u32 = 1 << 17;
    pub const PHY_POWER_DOWN: u32 = 1 << 20;
    pub const DRIVER_LOADED: u32 = 1 << 28;
}

pub mod rctl {
    pub const ENABLE: u32 = 1 << 1;
    /// Every multicast frame. IPv6 finds its neighbors with them.
    pub const MULTICAST: u32 = 1 << 4;
    pub const BROADCAST: u32 = 1 << 15;
    pub const STRIP_CHECKSUM: u32 = 1 << 26;
}

pub mod tctl {
    pub const ENABLE: u32 = 1 << 1;
    pub const PAD: u32 = 1 << 3;
    pub const COLLISION_THRESHOLD: u32 = 15 << 4;
    pub const COLLISION_DISTANCE: u32 = 63 << 12;
    pub const RETRY_LATE: u32 = 1 << 24;
    pub const MANY_REQUESTS: u32 = 1 << 28;
}

pub mod txdctl {
    pub const PREFETCH: u32 = 0x3F3F;
    pub const WRITE_BACK: u32 = 0x3F << 16;
    pub const MOST_PREFETCH: u32 = 0x0100_011F;
    pub const WRITE_BACK_EACH: u32 = 0x0101_0000;
    pub const COUNT_DESCRIPTORS: u32 = 1 << 22;
}

pub mod rfctl {
    pub const NO_NFS: u32 = 3 << 6;
    pub const NO_FAST_ACK: u32 = 1 << 12;
    pub const EXTENDED: u32 = 1 << 15;
}

pub mod extcnf {
    /// Software uses the PHY. The firmware waits meanwhile.
    pub const SOFTWARE: u32 = 1 << 5;
    pub const NO_AUTOMATIC_PHY_SETUP: u32 = 1 << 7;
}

pub mod fwsm {
    pub const PHY_RESET_ALLOWED: u32 = 1 << 6;
    pub const DEEP_SLEEP_CHANGES: u32 = 1 << 10;
    pub const HAS_FIRMWARE: u32 = 1 << 15;
}

pub mod h2me {
    pub const DEEP_SLEEP: u32 = 1 << 11;
    pub const ENFORCE: u32 = 1 << 12;
}

pub mod mdic {
    pub const REGISTER: u32 = 0x1F << 16;
    pub const WRITE: u32 = 1 << 26;
    pub const READ: u32 = 2 << 26;
    pub const READY: u32 = 1 << 28;
    pub const ERROR: u32 = 1 << 30;
}

pub const ADDRESS_VALID: u32 = 1 << 31;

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

    /// Ends all traffic, so the card touches no memory during a reset.
    pub fn stop(&self) {
        self.change(CTRL, 0, ctrl::MASTER_DISABLE);
        // The reset follows in any case.
        self.wait_until(80, 1, |card| !card.has(STATUS, status::MASTER));
        self.no_interrupts();
        self.write(RCTL, 0);
        self.write(TCTL, tctl::PAD);
        self.flush();
        self.pause(10);
    }

    pub fn no_interrupts(&self) {
        self.write(IMC, u32::MAX);
        self.read(ICR);
    }
}
