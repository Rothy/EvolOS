//! A session: somebody sees the screen of another computer of the unit, or operates it
//! with mouse and keyboard. This side only decides when it begins and ends. The picture
//! and the input go from one small cell to the other one, over the connection of the call
//! that led to it.
//!
//! [`Shown`] is the computer whose screen it is, [`Looker`] the one that looks. A
//! computer can be both at the same time.

mod looker;
mod shown;

use alloc::string::String;
use core::time::Duration;
use evolos_protocol::{MAX_LAYOUT, RemoteRefusal, RemoteSide, SessionRequest, What};

pub use looker::{Looker, Wish};
pub use shown::{Shown, Wanted};

/// The channel to a small cell comes from the manager, in no order with the rest.
const CHANNEL: Duration = Duration::from_secs(2);
/// A small cell says goodbye within this time. If the connection ended first, it has as
/// long to say why.
const GOODBYE: Duration = Duration::from_secs(1);

/// What a session needs from other cells, see [`crate::Center::next_remote`].
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ForRemote {
    /// `ToManager::OpenRemote`
    Open(What),
    /// `ToManager::CloseRemote`
    Close,
    /// To the small cell on this side. With `Start`, the channel that waits becomes the
    /// one of the session.
    Say(RemoteSide, SessionRequest),
    /// The session is over, so its channel can close. One that waits stays.
    Drop(RemoteSide),
}

/// It comes from another cell or from another computer.
pub fn short_layout(mut layout: String) -> String {
    layout.truncate(layout.floor_char_boundary(MAX_LAYOUT));
    layout
}

/// For the log, so without the name.
pub fn refusal_word(why: &RemoteRefusal) -> &'static str {
    match why {
        RemoteRefusal::Never => "Never",
        RemoteRefusal::No => "No",
        RemoteRefusal::NoAnswer => "NoAnswer",
        RemoteRefusal::Busy(_) => "Busy",
        RemoteRefusal::TooOld => "TooOld",
        RemoteRefusal::TooLarge => "TooLarge",
        RemoteRefusal::NotNow => "NotNow",
        RemoteRefusal::Unreachable => "Unreachable",
        RemoteRefusal::Elsewhere(_) => "Elsewhere",
    }
}
