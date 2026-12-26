//! Each chip gets one file here. Everything else is the same for all.

#[cfg(feature = "esp32")]
#[path = "esp32.rs"]
mod this;
#[cfg(feature = "esp32c3")]
#[path = "esp32c3.rs"]
mod this;

pub use this::*;
