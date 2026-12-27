//! Another version of EvolOS on the stick: the manager decides what is written,
//! and the storage writes it.

use alloc::string::String;
use serde::{Deserialize, Serialize};

use crate::{BLOCK, MANY_BLOCKS};

/// Most bytes of [`StoreRequest::Part`], and the size of the memory for them.
pub const PIECE: usize = MANY_BLOCKS * BLOCK;

/// Every request but the first one gets one [`Stored`](crate::ToManager::Stored).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum StoreRequest {
    /// Comes with memory of [`PIECE`] bytes that only the manager can write.
    Window,
    /// Writes what the memory begins with. The start is that of a block.
    Part { place: u8, start: u32, bytes: u32 },
    /// Decides which version starts. The number belongs to the copied one.
    Choose { base: [u8; 16], choice: String },
}
