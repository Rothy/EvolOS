//! What a sensor is for, and how Automation says that it goes. A person chooses
//! only the purpose, see docs/adr/0052-automation.md

use alloc::string::String;
use core::time::Duration;
use serde::{Deserialize, Serialize};

use crate::ThingId;

/// The answers to "What is this for?" about a temperature. Automation saves it, so
/// new ones stand at the end.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Use {
    Freezer,
    Fridge,
    Room,
    Outside,
    /// Something else. The value is only shown, and nobody asks again.
    Other,
}

/// When a value is a reason to speak up. All values are thousandths of the unit.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Limit {
    pub side: Side,
    /// Beyond this value, something is wrong.
    pub at: i32,
    /// From here on, all is well again. Apart from `at`, so that a value that
    /// trembles around the limit does not speak up again and again.
    pub well: i32,
    /// Seconds beyond the limit until somebody hears of it.
    pub lasts: u32,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
pub enum Side {
    Above,
    Below,
}

/// How it goes. All times are on the steady clock of all cells.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Watched {
    /// Nothing was measured yet, but it is too early to worry.
    New,
    /// It was never well so far, such as a freezer that is still warm. Nobody
    /// wants an alert for a sensor that is still on the table, but it must not stay
    /// that way for long.
    Settling {
        since: Duration,
    },
    Well,
    /// Beyond the limit, but not for long enough.
    Beyond {
        since: Duration,
    },
    /// A person has to do something.
    Alert {
        since: Duration,
    },
    /// No new value for too long, so the purpose is not kept.
    Silent {
        since: Duration,
    },
    /// There are values, but nobody knows how old they are.
    Unproven,
    /// EvolOS does not reach any device. That is one cause of its own and says
    /// nothing about this sensor.
    Away {
        since: Duration,
    },
    /// Somebody removed its device, but its automation is still there.
    Gone,
}

/// A person holds the sensor in the hand, and the value has to rise.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Proof {
    Waiting,
    Works,
    /// The time is over. It says nothing about why.
    NotProven,
}

/// One value that a device measures.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Sensor {
    /// All values of a device have the same owner.
    pub id: ThingId,
    /// In the words of the device, such as "temperature".
    pub what: String,
    pub unit: String,
    /// `None` if there is no value now.
    pub thousandths: Option<i32>,
    /// The name of the device.
    pub from: String,
    pub room: Option<String>,
    /// A person can say what it is for. At most one value of a device has this, so
    /// a board with many sensors asks only once.
    pub is_asked: bool,
    pub what_for: Option<Use>,
    /// What is a reason to speak up, if anything is.
    pub limit: Option<Limit>,
    pub watched: Watched,
    pub proof: Option<Proof>,
    /// A person wants no alert about it. The card still says all.
    pub is_quiet: bool,
}
