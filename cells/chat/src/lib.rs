//! The desktop of EvolOS: a conversation with the model and a view of the
//! cells. This part knows no kernel, so it can be tested on any PC.
#![cfg_attr(not(test), no_std)]

extern crate alloc;

pub mod app;
pub mod editor;
pub mod font;
pub mod keyboard;
pub mod layout;
pub mod markdown;
pub mod paint;
mod view;
