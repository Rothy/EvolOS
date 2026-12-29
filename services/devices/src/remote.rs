//! What managers of the unit may do at this computer, what they want, and what a
//! person here wants from another one:
//! docs/adr/0073-operate-another-evolos.md
//!
//! [`Here`] and [`There`] only decide. [`crate::Center`] does what they say. The scene
//! in QEMU waits for these lines in the log, with `{:?}` of the order and the refusal,
//! and never with a name or a key:
//!
//! | Where | Line |
//! |---|---|
//! | The computer that is asked | `remote: a manager wants Restart` |
//! | | `remote: the chat gets a question` |
//! | | `remote: agreed to Restart`, or `remote: refused: Never` |
//! | | `remote: the chat does not answer, so this computer restarts without it` |
//! | The one that asks | `remote: another computer has version 0.8.0, failed cells: 1`, only if it is new |
//! | | `remote: Restart was accepted`, or `remote: refused: Never` |

mod here;
mod there;

use alloc::string::String;
use evolos_device::PublicKey;
use evolos_protocol::DevicesEvent;
use evolos_unit::{Answer, Call};

pub use here::{Here, Rules};
pub use there::There;

/// What has to happen next.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Step {
    /// To the call with this number.
    Answer(u32, Answer),
    Call(PublicKey, Call),
    Chat(DevicesEvent),
    Log(String),
    /// This computer, without its chat.
    Restart,
}
