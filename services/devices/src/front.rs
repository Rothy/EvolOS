//! The side of a manager that does not keep the list: what its chat sees, and what becomes
//! of what a person wants there. The other side is [`crate::desk::Desk`], and
//! docs/adr/0051-units.md says why.
#![allow(
    dead_code,
    unused_variables,
    reason = "this side comes next, and until then each chat sees its own list"
)]

use alloc::{string::String, vec::Vec};
use core::{net::SocketAddr, time::Duration};
use evolos_device::{Function, PublicKey};
use evolos_protocol::{DeskState, DevicesEvent, DevicesRequest};

use crate::desk::{Carry, FromDesk, ToDesk, carry};

/// What the chat of this computer hears about the devices, and from whom.
#[derive(Default)]
pub struct Front {}

/// What has to happen now, in this order.
#[derive(Debug, Default)]
pub struct Turn {
    /// To the manager in [`There`].
    pub messages: Vec<ToDesk>,
    /// For the chat, before anything that [`Front::next`] gives.
    pub chat: Vec<DevicesEvent>,
    /// After `chat`, the chat gets everything from the own copy.
    pub shows_copy: bool,
    /// This computer keeps the list by now, so it adds these itself.
    pub add_here: Vec<PairedHere>,
    /// For the log. It names nobody.
    pub note: Option<&'static str>,
}

/// The content of [`ToDesk::Paired`] without `stream`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PairedHere {
    /// `None`: the chat that asked is gone. A new one counts its numbers from the beginning,
    /// so it must not hear this one. For [`ToDesk::Paired`], the front then takes a number
    /// from [`evolos_protocol::FROM_ANOTHER_PC`] on, which no chat can have.
    pub id: Option<u32>,
    pub device: PublicKey,
    pub name: String,
    pub is_typed: bool,
    pub at: Vec<SocketAddr>,
    pub functions: Vec<Function>,
}

/// The manager that keeps the list, if it is another one, and the line to it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct There {
    pub key: PublicKey,
    pub line: Option<u32>,
}

/// Whether this says how the list or a device is, so that two computers could contradict each
/// other. Everything else is only known here: the unit, a question of Automation, and the
/// answer to what was done or refused here. Somebody waits for these.
pub(crate) fn is_of_copy(event: &DevicesEvent) -> bool {
    matches!(carry(event), Carry::State | Carry::Page)
}

impl Front {
    pub fn state(&self) -> DeskState {
        DeskState::Here
    }

    /// Only [`crate::desk::Way::Desk`]. What cannot leave now is answered at once.
    pub fn ask(&mut self, request: DevicesRequest) -> Vec<DevicesEvent> {
        Vec::new()
    }

    /// A person paired a device at the cable here. The answer comes with [`Front::next`].
    pub fn paired(&mut self, paired: PairedHere, now: Duration) {}

    /// Without a stream, this is lost. Then a move that runs can take the device along.
    pub fn at_cable(&mut self, device: PublicKey) {}

    /// Whether the chat hears this event of the computer here. While the other one speaks,
    /// only the own copy is silent, see [`is_of_copy`].
    pub fn lets_through(&self, event: &DevicesEvent) -> bool {
        !is_of_copy(event) || self.is_copy_shown()
    }

    /// Not while the other one speaks.
    fn is_copy_shown(&self) -> bool {
        true
    }

    /// The chat got this, so the front knows what it has to take back later.
    pub fn told(&mut self, event: &DevicesEvent) {}

    /// `from`: who said it, and `line`: on which line. `Center` gives every message for the
    /// desk without looking at the role again: it was right when the message was read, and
    /// `Took` and a change of the role can arrive in one piece. The front knows whom it
    /// asked. A line can be new here, because [`FromDesk::Here`] can come before the first
    /// [`Front::go_on`] with it.
    pub fn receive(&mut self, message: FromDesk, from: PublicKey, line: u32, now: Duration) {}

    /// A message with the same form that cannot be read.
    pub fn unreadable(&mut self, from: PublicKey, line: u32) {}

    /// Everything of the own copy follows at once, and [`Front::lets_through`] has to let it
    /// pass until the next [`Front::go_on`].
    pub fn chat_connected(&mut self) {}

    pub fn chat_lost(&mut self) {}

    /// `there`: `None` if this computer keeps the list or has no unit. For
    /// [`Turn::add_here`], `Center::add` looks which of both it is. `Center` calls this
    /// after all messages of a step.
    pub fn go_on(&mut self, there: Option<There>, now: Duration) -> Turn {
        Turn::default()
    }

    /// The next event, asked for only while the own queue of the chat is empty.
    pub fn next(&mut self) -> Option<DevicesEvent> {
        None
    }

    /// When [`Front::go_on`] has something to do at the latest. After a [`Front::next`],
    /// that can be at once.
    pub fn deadline(&self) -> Option<Duration> {
        None
    }
}
