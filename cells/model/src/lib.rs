//! The language model. It only ever sees the model file and one channel.
#![cfg_attr(not(test), no_std)]

extern crate alloc;

pub mod engine;
pub mod session;
