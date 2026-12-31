//! Knows the paired devices and decides what may be done with them.
//!
//! It turns requests of the chat into messages for the network. Why it is built this way:
//! docs/adr/0027-device-management.md
#![cfg_attr(not(test), no_std)]

extern crate alloc;

#[cfg(test)]
mod again_tests;
mod answers;
mod apart;
#[cfg(test)]
mod apart_tests;
mod arrivals;
#[cfg(test)]
mod arrivals_tests;
mod automation;
#[cfg(test)]
mod both_tests;
mod center;
#[cfg(test)]
mod center_tests;
#[cfg(test)]
mod changing_tests;
mod control;
#[cfg(test)]
mod control_tests;
mod desk;
#[cfg(test)]
mod desk_tests;
mod device;
mod devices;
mod front;
#[cfg(test)]
mod front_tests;
#[cfg(test)]
mod goodbye_tests;
mod guest;
mod host;
mod installing;
#[cfg(test)]
mod installing_tests;
mod introducing;
#[cfg(test)]
mod introducing_tests;
#[cfg(test)]
mod joined_tests;
#[cfg(test)]
mod joining_tests;
mod keeper;
#[cfg(test)]
mod leading_tests;
mod lines;
mod list_file;
#[cfg(test)]
mod managers_tests;
mod meeting;
mod moving;
#[cfg(test)]
mod moving_tests;
#[cfg(test)]
mod operating_tests;
mod pairing;
#[cfg(test)]
mod pairing_tests;
mod plugged;
mod probing;
#[cfg(test)]
mod probing_tests;
mod queue;
mod remote;
#[cfg(test)]
mod remote_tests;
mod saved;
mod stick;
#[cfg(test)]
mod talk {
    pub use evolos_unit::{PART, WINDOW};
}
#[cfg(test)]
mod tests;
mod unit_file;
#[cfg(test)]
mod unit_tests;
mod updating;
#[cfg(test)]
mod updating_tests;
mod wifi_rules;
mod wire;

pub use evolos_unit::Unreadable;

pub use arrivals::{Agreed, Arrivals};
pub use center::{Added, Center, Effect};
pub use control::retry_after;
pub use devices::{Devices, Input, NotAdded, Output, Watcher};
pub use installing::{Done, FirmwareFile, Installing, Place};
pub use list_file::{Change, ListFile};
pub use pairing::{Paired, Pairing, Progress, Wanted};
pub use plugged::{Ports, Told};
pub use probing::{Found, Probing};
pub use queue::Queue;
pub use remote::ForRemote;
pub use stick::OnStick;
