//! What the tool for the cable reads and says, without the cable itself.

mod description;
mod owners;
mod words;

pub use description::{description, listed};
pub use owners::{key, owners, rights};
pub use words::{about, network, refusal, task};
