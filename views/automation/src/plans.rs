//! What the program around the view may ask of the nets and their plans.

use alloc::string::String;
use evolos_actions::PlanWish;

use crate::state::Automation;

/// Why a wish of a person is no plan yet.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum NoPlan {
    /// Nothing in the open net has this name. The name is the one from the wish.
    Unknown(String),
    /// Several things have it.
    Several(String),
    /// It is there, but cannot start or do that.
    Unfit(String),
    /// Automation cannot save anything now.
    NotNow,
}

impl Automation {
    /// Shows a plan that nobody has agreed to yet. With `changes`, it takes the place of
    /// the selected plan. The person saves it or leaves it.
    pub fn propose(&mut self, _wish: &PlanWish, _changes: bool) -> Result<(), NoPlan> {
        Err(NoPlan::NotNow)
    }

    /// Asks the person whether the selected plan shall go. `false` if none is selected.
    pub fn propose_to_remove(&mut self) -> bool {
        false
    }

    /// For a model: the names in the open net, what is selected there, and all plans of it
    /// in sentences with how it goes with them. At most this many bytes.
    pub fn about_net(&self, _most: usize) -> String {
        String::new()
    }

    /// The IANA name of the zone that the person chose. Automation hears of it.
    pub fn set_zone(&mut self, _name: &'static str) {}
}
