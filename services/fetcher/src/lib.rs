//! Fetches files from the internet over encrypted connections. Knows nothing
//! about what is in them.
#![cfg_attr(not(test), no_std)]

extern crate alloc;

mod fetcher;
mod http;
#[cfg(test)]
mod tests;
mod tls;

pub use fetcher::{Fetcher, Input, Output};
