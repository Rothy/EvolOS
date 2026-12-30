//! The screen of a computer on its way to another one of the unit:
//! docs/adr/0073-operate-another-evolos.md
//!
//! It knows neither cells nor a network. The cell `remote` at the computer that is
//! shown uses it, and the cell `afar` in the view of the one that looks.
#![cfg_attr(not(test), no_std)]

extern crate alloc;

mod flow;
mod moved;
mod session;
mod talk;
mod tiles;

pub use evolos_secure::{Error, Random};
pub use session::{Message, Session};
pub use talk::{
    ALIVE, CAME, HELD, Heard, MAX_HEIGHT, MAX_RECORD, MAX_TILE, MAX_WIDTH, MOST_WAITING, SEEN,
    SEEN_CARD, SILENCE, SLOW, TILE, Talk, ToLooker, ToShown,
};
pub use tiles::{Grid, News, Point, Receiver, Screen, Sender, Step};
