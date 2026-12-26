//! What the tool for the cable reads and says, without the cable itself.

mod description;
mod image;
mod owners;
mod words;

pub use description::{description, listed};
pub use image::firmware;
pub use owners::{key, owners, publishers, rights};
pub use words::{about, network, part, refusal, task};
