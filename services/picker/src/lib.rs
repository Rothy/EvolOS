//! Decides which model answers. The best one the user chose comes first, the
//! model on this PC always comes last.
#![cfg_attr(not(test), no_std)]

extern crate alloc;

mod claude;
mod http;
mod lookup;
mod message;
mod openai;
mod picker;
mod question;
mod speech;
#[cfg(test)]
mod tests;

pub use picker::{Input, Output, Picker};
