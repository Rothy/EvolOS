//! The decisions of the manager, without any kernel calls.
#![cfg_attr(not(test), no_std)]

extern crate alloc;

pub mod boot_info;
pub mod driver_offer;
pub mod hardware;
pub mod health;
pub mod installed;
pub mod manifest;
pub mod offer;
pub mod pci;
pub mod policy;
pub mod restart;
pub mod session;
pub mod switch;
pub mod trial;
pub mod update;
