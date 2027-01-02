//! Shows automations as a net: what starts something, where it is, and what happens then.
//! A person makes and changes them there, see docs/adr/0057-the-net-of-automations.md

mod arrange;
mod choices;
mod devices;
mod dials;
mod draft;
mod drafting;
mod editor;
mod foot;
mod groups;
mod keyboard;
mod kind;
mod list;
mod model;
mod notice;
mod now;
mod paths;
mod picture;
mod propose;
mod route;
mod screens;
mod sensors;
mod sentence;
mod state;
mod tell;
#[cfg(test)]
mod tests;
mod told;
mod view;
mod words;

pub use devices::EditStep;
pub use draft::{Dial, DraftStep};
pub use kind::Kind;
pub use model::Source;
pub use now::NoSight;
pub use sentence::Part;
pub use state::Step;

pub(crate) use state::NetView;
pub(crate) use told::Told;
pub(crate) use words::TO_NET;
