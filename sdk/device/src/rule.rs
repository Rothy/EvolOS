//! What a device does by itself, also while nobody is connected, and whether an
//! output is as somebody wants it.

use heapless::{String, Vec};
use serde::{Deserialize, Serialize};

use crate::Name;

pub const MAX_RULES: usize = 8;

pub type Rules = Vec<Rule, MAX_RULES>;

/// All times in a rule are milliseconds between these two. The longest is a day.
pub const TIMES: core::ops::RangeInclusive<u32> = 100..=86_400_000;

/// An output has at most one, so two rules never contradict each other.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Rule {
    pub output: Name,
    /// Otherwise it is kept, but switches nothing.
    pub runs: bool,
    pub when: When,
    /// For how long the output may leave its safe state at a time. It holds
    /// for everybody, also while the rule does not run.
    pub longest: Option<u32>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum When {
    /// On and off again and again, for example to blink.
    Repeat { on: u32, off: u32 },
    /// On for this time when the input goes on. If it goes off and on again
    /// before, the time begins anew. Only [`Rule::longest`] limits that.
    /// Firmware before 0.10.1 lets the first time run out.
    Pressed { input: Name, time: u32 },
    /// A value of a part on the bus, in thousandths. If `on` is the higher one,
    /// the output is on from there up, otherwise from there down. Between both
    /// it stays as it is, so it does not switch all the time.
    Measured {
        address: u8,
        what: String<16>,
        on: i32,
        off: i32,
    },
}

/// The answer to what an output should do and what it does.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Status {
    /// `None` for an input.
    pub desired: Option<Desired>,
    /// Measured at the pin. Only the device can say this. It does not prove that
    /// a motor behind the pin turns.
    pub reported: bool,
    /// Why the device does not do what is desired. If it is `None` and both
    /// differ, something else holds the pin.
    pub stopped: Option<Stopped>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Desired {
    pub on: bool,
    pub by: By,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum By {
    /// Nobody asked for anything yet, so it is the safe state.
    Start,
    /// Somebody switched it. A rule waits until [`crate::Request::Resume`].
    Request,
    Rule,
    /// Another device switched it. The last wish counts, theirs or of a person.
    Neighbor,
}

/// Why an output does not do what is desired. For one of this device, it is in
/// its safe state then.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Stopped {
    /// [`Rule::longest`] is over. It ends when the safe state is desired.
    Longest,
    /// The value for the rule is missing. It ends when the value is back.
    NoValue,
    /// The device with this output does not answer. What it reported before may
    /// be old.
    NoAnswer,
    /// The device with this output does not allow it.
    Refused,
}
