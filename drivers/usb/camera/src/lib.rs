//! What cameras at USB have in common, without the hardware. A camera that
//! differs from the standard needs only a [`model::Model`] of its own.
#![cfg_attr(not(test), no_std)]

extern crate alloc;

pub mod camera;
pub mod described;
pub mod descriptor;
pub mod model;
pub mod picture;
pub mod standard;
pub mod viewer;
