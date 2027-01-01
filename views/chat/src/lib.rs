//! The desktop of EvolOS: a conversation with the model and a view of the
//! cells. This part knows no kernel, so it can be tested on any PC.
#![cfg_attr(not(test), no_std)]

extern crate alloc;

mod afar;
pub mod app;
mod arriving;
mod automation;
mod camera;
mod card;
mod devices;
mod drivers;
mod hands;
pub mod hosted;
mod kept;
mod kiosk;
mod line;
mod listed;
mod made;
mod music;
mod orders;
mod parts;
mod reach;
mod remote;
pub mod scene;
mod settings;
mod share;
mod shelf;
mod shown;
mod tasks;
mod things;
pub mod turn;
mod unlock;
mod upcycling;
mod view;
pub mod web;
pub mod wish;
mod workshop;
