//! What a driver for USB devices has to know, without the hardware.
#![cfg_attr(not(test), no_std)]

extern crate alloc;

pub mod descriptor;
pub mod hid;
pub mod loan;
pub mod ports;
pub mod recovery;
pub mod serial;
pub mod storage;
pub mod stream;
