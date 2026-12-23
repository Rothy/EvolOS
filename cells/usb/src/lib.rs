//! What a driver for USB keyboards and mice has to know, without the hardware.
#![cfg_attr(not(test), no_std)]

extern crate alloc;

pub mod descriptor;
pub mod hid;
pub mod recovery;
