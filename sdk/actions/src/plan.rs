//! What a person wants to happen by itself, as a model writes it down. The names are the
//! words of the person. Whoever knows the things finds out which ones are meant, and the
//! person sees the whole plan before it counts.

use alloc::string::String;
use evolos_protocol::{PlanDoes, Side};

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum StartWish {
    /// As in [`evolos_protocol::PlanStart::At`].
    At {
        minute: u16,
        days: u8,
    },
    Contact {
        name: String,
        on: bool,
    },
    /// In thousandths of the unit.
    Value {
        name: String,
        side: Side,
        at: i32,
    },
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PlanWish {
    pub start: StartWish,
    pub between: Option<(u16, u16)>,
    /// An output or a group.
    pub target: String,
    pub does: PlanDoes,
}
