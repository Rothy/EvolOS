//! Giving away what was built, and the few places in the internet that take it.

use alloc::{string::String, vec::Vec};
use core::fmt;
use serde::{Deserialize, Serialize};

use crate::{Bus, DeviceIds, FetchProblem};

/// Views and drivers that may be on their way at the same time. Even the longest ones fit
/// into the queue to the sharing cell.
pub const MAX_SHARING: usize = 3;

/// Asks the sharing cell. Only a person may cause this, never a model.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum SharingRequest {
    /// A view, or parts of one, over several messages. If nobody is signed in,
    /// signing in comes first.
    View { id: u32, text: String, last: bool },
    /// Forgets everything that has not been sent yet and stops signing in. What
    /// GitHub gets at this moment still has an answer.
    Stop,
    /// A driver for a USB or PCI device, over several messages. The sharing cell writes
    /// the files from it, so nothing else about the PC can get into them.
    Driver {
        id: u32,
        part: DriverPart,
        last: bool,
    },
    /// What an AI found out about an old device, over several messages: its name,
    /// an empty line and the notes.
    OldDevice { id: u32, text: String, last: bool },
}

/// Each text can come in several messages, one after another.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum DriverPart {
    Device(TriedDevice),
    /// What the driver was made from, one document on each line.
    Documents(String),
    /// How the device works, with the source of every number.
    Description(String),
    /// Numbers in the program that no document has, with commas between them.
    Guesses(String),
    Program(String),
}

/// What others learn about a device. It has no serial number and no place.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct TriedDevice {
    pub vendor: u16,
    pub product: u16,
    pub name: String,
    /// A person used the driver and said so. Nothing else counts as tested.
    pub works: bool,
    /// The version of EvolOS that the driver was used with. Empty if nobody noted it.
    pub evolos: String,
    pub bus: Bus,
}

impl TriedDevice {
    pub const fn ids(&self) -> DeviceIds {
        DeviceIds {
            bus: self.bus,
            vendor: self.vendor,
            product: self.product,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum SharingEvent {
    /// Sent first and after every change.
    State(SignIn),
    /// Everybody can see it now, under this number and in this name.
    Shared {
        id: u32,
        number: u32,
        by: String,
    },
    Failed {
        id: u32,
        problem: SharingProblem,
    },
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum SignIn {
    #[default]
    Out,
    /// Waits for a code from GitHub.
    Asking,
    /// The person enters this at [`SIGN_IN_ADDRESS`].
    Code(String),
    In,
}

/// Where a person enters the code, on any device.
pub const SIGN_IN_ADDRESS: &str = "github.com/login/device";

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum SharingProblem {
    /// It is no view that EvolOS can show, or too much waits already.
    View,
    /// GitHub could not be reached or did not answer.
    Connection(FetchProblem),
    /// Nobody entered the code in time.
    TooLate,
    /// The person said no at GitHub.
    Denied,
    /// The person has to sign in again.
    SignedOut,
    /// GitHub does not take it. Says why as in HTTP.
    Refused(u16),
    /// It was sent, but nobody knows whether GitHub took it.
    Unconfirmed,
    /// It has more than [`MAX_ISSUE`] letters.
    TooLong,
    /// The driver has no sources, EvolOS cannot run it, or too much waits already.
    Driver,
    /// It says nothing about an old device.
    OldDevice,
}

/// GitHub takes no longer text in an issue, in letters.
pub const MAX_ISSUE: usize = 65_536;

/// Where the sharing cell can send something to. There is no way to name
/// another place.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum PostPlace {
    /// Where GitHub gives a code for signing in. Takes a form.
    SignInCode,
    /// Where GitHub gives the key once the code was entered. Takes a form.
    SignInKey,
    /// The list of issues of EvolOS. Takes JSON.
    Issues,
}

/// Asks the fetcher to send something to a place on the internet. Each cell
/// that may do so has its own kind of places.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum PostRequest<P> {
    /// Ends the one before, because there is one at a time. `size` bytes follow
    /// as [`PostRequest::Data`], at most [`MAX_POST`], or
    /// [`MAX_POST_WITH_PHOTO`] for a model that sees photos.
    Post {
        id: u32,
        place: P,
        /// Proves who sends it. Empty for the places that need no proof.
        key: String,
        size: u32,
    },
    /// At most [`crate::MAX_TEXT`] bytes.
    Data {
        id: u32,
        data: Vec<u8>,
    },
    Stop,
}

/// Says nothing about the key.
impl<P: fmt::Debug> fmt::Debug for PostRequest<P> {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        match self {
            PostRequest::Post {
                id, place, size, ..
            } => write!(f, "Post {id} of {size} bytes to {place:?}"),
            PostRequest::Data { id, data } => write!(f, "Data of {} bytes for {id}", data.len()),
            PostRequest::Stop => f.write_str("Stop"),
        }
    }
}

/// Most bytes in what is sent.
pub const MAX_POST: usize = 128 << 10;

/// The same for a question to a model that comes with a photo.
pub const MAX_POST_WITH_PHOTO: usize = 640 << 10;

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum PostEvent {
    /// The server proved who it is and answers with this status of HTTP,
    /// whatever it means.
    Answer {
        id: u32,
        status: u16,
    },
    Data {
        id: u32,
        data: Vec<u8>,
    },
    /// The answer is complete.
    Done {
        id: u32,
    },
    Failed {
        id: u32,
        problem: FetchProblem,
    },
}
