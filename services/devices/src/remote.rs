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
//! | The computer whose screen somebody wants to see | `remote: a manager wants See` |
//! | | `remote: agreed to See`, or `remote: refused: Busy` |
//! | | `remote: begins: See` |
//! | | `remote: over: StoppedThere` |
//! | The one that looks | `remote: See was accepted`, or `remote: refused: Busy` |
//! | | `remote: over: StoppedThere` |
//!
//! With mouse and keyboard, it is `Operate` in place of `See`.

mod here;
mod session;
mod there;

use alloc::string::String;
use evolos_device::PublicKey;
use evolos_protocol::{DevicesEvent, RemoteEnd, Visit};
use evolos_unit::{Answer, Call};

pub use here::{Here, Rules};
pub use session::{ForRemote, Wish};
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
    /// For the manager of the cells, or for the small cell of a session.
    Cells(ForRemote),
    /// The call with this number, or the connection that came of it or of this question,
    /// see `Managers::end_call`.
    EndCall {
        id: u32,
        has_goodbye: bool,
    },
    /// Somebody at this computer wants to see no other one any more.
    CloseLooker,
    VisitBegins(Visit),
    /// The last one.
    VisitEnds {
        seconds: u32,
        end: RemoteEnd,
    },
}
