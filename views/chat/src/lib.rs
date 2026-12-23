//! The desktop of EvolOS: a conversation with the model and a view of the
//! cells. This part knows no kernel, so it can be tested on any PC.
#![cfg_attr(not(test), no_std)]

extern crate alloc;

pub mod app;
pub mod editor;
mod hardware;
pub mod keyboard;
pub mod models;
pub mod network;
pub mod settings;
mod view;
pub mod wish;
