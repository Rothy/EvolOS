use serde::{Deserialize, Serialize};

use crate::{Owners, PublicKey};

/// How much higher the number of a new leader may be at once. Otherwise a stolen
/// key could take the highest one, and nobody would get past it.
pub const MAX_STEP: u32 = 1000;

/// Several EvolOS that manage the same devices. A device takes orders from only
/// one of them, the leader. The others may read.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Managers {
    /// Grows each time somebody else becomes the leader.
    pub number: u32,
    /// Grows with each change of the list under the same leader.
    pub counter: u32,
    /// Each of them is an owner too. Empty without a unit.
    pub all: Owners,
    /// `None` after it was removed over the cable, until another one leads.
    pub leader: Option<PublicKey>,
}
