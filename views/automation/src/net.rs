//! Shows automations as a net: what starts something, the thing, and what follows,
//! see docs/adr/0057-the-net-of-automations.md

mod camera;
mod columns;
#[cfg(test)]
mod example;
mod groups;
mod list;
mod model;
mod nodes;
mod picture;
mod sensors;
mod state;
#[cfg(test)]
mod tests;
mod view;
mod whole;
mod words;

pub use model::{Addition, Away, Days, Does, Link, Mood, Net, Node, Pause, Start, State, What};
pub use state::Step;

pub(crate) use state::NetView;
pub(crate) use words::SHOW;
