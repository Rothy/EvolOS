//! The parts of EvolOS that not every PC needs. What belongs to each of them is in the
//! table of `sdk/system-parts`.

use serde::{Deserialize, Serialize};

/// Not in a message to other computers, so the order may change with [`crate::VERSION`].
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
pub enum SystemPart {
    Music,
    Tasks,
    Devices,
    Automation,
    Upcycling,
    Workshop,
    WebPages,
    Camera,
    Sharing,
    /// Seeing and operating other computers, and being operated.
    OtherComputers,
}
