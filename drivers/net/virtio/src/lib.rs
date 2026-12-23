//! Driver logic for VirtIO network cards, without the hardware.
//! `SOURCES.md` names the source of every constant.
#![cfg_attr(not(test), no_std)]

extern crate alloc;

pub mod card;
pub mod queue;
