//! Access to the registers of the card and to the computer around it.

use crate::registers::*;
use alloc::{string::String, vec::Vec};
use core::time::Duration;
use evolos_cell::{DeviceMemory, Memory};

/// What the new cards add to the address of some parts.
pub const NEW_OFFSET: u32 = 0x0030_0000;

/// What the driver needs of the computer.
pub trait Host {
    type Memory: DeviceMemory;
    fn now(&self) -> Duration;
    fn pause(&self, time: Duration);
    /// New memory in one piece that the card reaches as well. It is zero.
    fn memory(&self, bytes: usize) -> Option<Self::Memory>;
    /// A program for the card.
    fn file(&self, name: &str) -> Option<Vec<u8>>;
}

pub const fn millis(count: u64) -> Duration {
    Duration::from_millis(count)
}

pub const fn micros(count: u64) -> Duration {
    Duration::from_micros(count)
}

pub struct Hardware<R, H> {
    registers: R,
    pub host: H,
    /// AX210 and later. They start in another way, and some parts moved.
    pub is_new: bool,
}

impl<R: Memory, H: Host> Hardware<R, H> {
    pub fn new(registers: R, host: H, is_new: bool) -> Self {
        Hardware {
            registers,
            host,
            is_new,
        }
    }

    pub fn registers(&self) -> &R {
        &self.registers
    }

    pub fn read(&self, register: usize) -> u32 {
        self.registers.read(register)
    }

    pub fn write(&self, register: usize, value: u32) {
        self.registers.write(register, value);
    }

    pub fn write_byte(&self, register: usize, value: u8) {
        self.registers.write(register, value);
    }

    pub fn set(&self, register: usize, bits: u32) {
        self.write(register, self.read(register) | bits);
    }

    pub fn clear(&self, register: usize, bits: u32) {
        self.write(register, self.read(register) & !bits);
    }

    /// Two writes, since some cards lose one of 64 bits.
    pub fn write_address(&self, register: usize, address: u64) {
        self.write(register, address as u32);
        self.write(register + 4, (address >> 32) as u32);
    }

    pub fn wait_for(
        &self,
        limit: Duration,
        step: Duration,
        mut is_done: impl FnMut(&Self) -> bool,
    ) -> bool {
        let end = self.host.now() + limit;
        loop {
            if is_done(self) {
                return true;
            }
            if self.host.now() >= end {
                return false;
            }
            self.host.pause(step);
        }
    }

    /// Keeps the card awake until [`Self::release`]. All parts need that.
    pub fn hold(&self) -> Result<(), String> {
        self.set(CONTROL, CONTROL_STAY_AWAKE);
        self.host.pause(micros(2));
        let is_awake = self.wait_for(millis(150), micros(10), |card| {
            let state = card.read(CONTROL) & (CONTROL_CLOCK | CONTROL_FALLS_ASLEEP);
            state == CONTROL_CLOCK
        });
        if is_awake {
            return Ok(());
        }
        self.release();
        Err("does not wake up".into())
    }

    pub fn release(&self) {
        self.clear(CONTROL, CONTROL_STAY_AWAKE);
    }

    /// Does something for which the card has to stay awake.
    pub fn awake<T>(&self, work: impl FnOnce(&Self) -> T) -> Result<T, String> {
        self.hold()?;
        let result = work(self);
        self.release();
        Ok(result)
    }

    pub fn read_part(&self, address: u32) -> u32 {
        self.write(PART_READ_ADDRESS, self.window(address));
        self.read(PART_READ)
    }

    pub fn write_part(&self, address: u32, value: u32) {
        self.write(PART_WRITE_ADDRESS, self.window(address));
        self.write(PART_WRITE, value);
    }

    fn window(&self, address: u32) -> u32 {
        let mask = match self.is_new {
            true => 0x00ff_ffff,
            false => 0x000f_ffff,
        };
        address & mask | 3 << 24
    }

    /// The address of a part that moved in the new cards.
    pub fn moved(&self, address: u32) -> u32 {
        address + u32::from(self.is_new) * NEW_OFFSET
    }

    /// Reads two numbers from the memory inside the card.
    pub fn read_inner(&self, address: u32) -> [u32; 2] {
        self.write(INNER_READ_ADDRESS, address);
        [(); 2].map(|()| self.read(INNER_READ))
    }
}
