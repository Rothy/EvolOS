//! Driver logic for NVMe disks, without the hardware. It writes only to a disk
//! that the manager opened. `SOURCES.md` names the source of every constant.
#![cfg_attr(not(test), no_std)]

extern crate alloc;

pub mod controller;
pub mod disks;
#[cfg(test)]
mod fake;
mod queue;
mod registers;
