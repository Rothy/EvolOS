//! Driver logic for NVMe disks, without the hardware. It only reads: there is
//! no command that writes. `SOURCES.md` names the source of every constant.
#![cfg_attr(not(test), no_std)]

extern crate alloc;

pub mod controller;
pub mod disks;
#[cfg(test)]
mod fake;
mod queue;
mod registers;
