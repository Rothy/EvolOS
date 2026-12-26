//! A view in parts while it is open.

use alloc::{string::String, vec::Vec};
use evolos_parts::{Checked, Problem};

#[derive(Debug)]
pub struct Live {}

impl Live {
    /// `now` is in seconds since 1970, in the time of the user.
    pub fn new(_view: Checked, _now: f64, _seed: u64) -> Self {
        todo!()
    }

    /// Opens the view, draws it, presses and drags everything once and lets
    /// time pass. Nothing of it stays.
    pub fn trial(_view: &Checked) -> Result<(), Vec<Problem>> {
        todo!()
    }

    pub fn title(&self) -> &str {
        todo!()
    }

    /// The values as they are now, as JSON.
    pub fn values(&self) -> String {
        todo!()
    }

    /// The same view with other parts. Keeps the values that still fit.
    pub fn changed(self, _view: Checked) -> Self {
        todo!()
    }
}
