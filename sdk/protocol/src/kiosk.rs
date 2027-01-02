//! What a device with EvolOS does with a view that is assigned to it.
//! See docs/adr/0058-views-on-devices.md

use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum Shown {
    /// It is not there.
    Never,
    /// It is offered, and a person there puts it into the menu.
    Manual,
    /// It is in the menu.
    #[default]
    Automatic,
    /// The device starts into it and shows nothing else. People know this as kiosk mode.
    Forced,
}
