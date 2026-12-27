//! Fetches files from the internet over encrypted connections, and sends
//! something to the few places that take it. Knows nothing about what is in it.
#![cfg_attr(not(test), no_std)]

extern crate alloc;

mod fetcher;
mod http;
mod post;
#[cfg(test)]
mod tests;
mod tls;
mod web;
mod worker;

pub use fetcher::{Fetcher, File};
pub use post::{Post, Poster};
pub use web::WebFile;
pub use worker::{Input, Job, Output, Worker};
