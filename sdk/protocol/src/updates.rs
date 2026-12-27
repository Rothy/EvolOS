//! A new version of EvolOS: a person decides, the cell `updates` loads it, and
//! the manager checks and starts it.

use alloc::string::String;
use serde::{Deserialize, Serialize};

use crate::DriverProblem;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum UpdateMode {
    /// Asks nobody.
    Off,
    /// Asks GitHub when the person wants it.
    #[default]
    Manual,
    /// Looks once a day and loads what is new.
    Automatic,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum UpdateRequest {
    /// Before the first one, the cell does nothing.
    Mode(UpdateMode),
    Check,
    Install,
    Stop,
}

/// All there is to say about updates now. A new one replaces the old one.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum UpdateState {
    /// Nobody asked yet.
    #[default]
    Unknown,
    /// This build trusts nobody, so it accepts no version.
    NoKey,
    /// The stick has no place for a second version.
    NoRoom,
    Checking,
    /// There is nothing newer.
    Newest,
    Available {
        version: String,
        /// What has to be loaded.
        bytes: u64,
    },
    Loading {
        version: String,
        done: u64,
        bytes: u64,
        /// The way to the server is broken, and it goes on by itself.
        is_waiting: bool,
    },
    /// It is on the stick and starts the next time.
    NextStart {
        version: String,
    },
    /// It takes over without a restart as soon as nobody would lose anything.
    TakesOver {
        version: String,
    },
    /// It runs for the first time and has to show that it works.
    OnTrial {
        version: String,
    },
    Failed(UpdateProblem),
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum UpdateProblem {
    /// This PC has no way into the internet.
    Offline,
    Unreachable,
    /// The time is wrong, so nobody can check who the server is.
    Clock,
    /// The list is not signed by somebody this version trusts.
    Signature,
    /// This version cannot install the new one.
    Unusable,
    /// A file is not what the list says.
    WrongFile,
    /// The stick does not take it.
    Stick,
    /// It did not work here, and the version before it is back.
    DidNotWork {
        version: String,
    },
}

/// To the cell `updates`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum UpdateOrder {
    /// Comes at the start with memory of [`PIECE`](crate::PIECE) bytes that both
    /// sides can write, unless nobody may sign anything for this build.
    Running(RunningVersion),
    /// The answer to [`UpdateAnswer::List`]. `None` if it is not newer.
    Checked(Option<NewVersion>),
    /// Load this file of the version that was checked.
    Load {
        name: String,
        bytes: u32,
    },
    /// The last piece is taken, and there is room for the next one.
    Next,
    /// It is on the stick.
    Stored {
        takes_over: bool,
    },
    /// The new version runs, on trial.
    Runs {
        version: String,
    },
    /// The version that runs is there to stay.
    Works,
    Failed(UpdateProblem),
    /// Load the list of drivers. The answer is [`UpdateAnswer::Fetched`].
    Drivers,
    /// Load this program from beside the list, with the same answer.
    Driver {
        file: String,
        bytes: u32,
    },
    /// The memory with the answer is free again.
    DriverTaken,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct RunningVersion {
    /// What it can say without asking anybody.
    pub state: UpdateState,
    /// The number of a version that did not work here.
    pub failed: Option<u32>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct NewVersion {
    pub number: u32,
    pub version: String,
    /// Only of the files that changed.
    pub bytes: u64,
}

/// From the cell `updates`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum UpdateAnswer {
    /// The memory begins with a list and its signature.
    List { bytes: u32 },
    /// Install the version that was checked last.
    Install,
    /// The memory begins with the next piece of the file. All but the last one
    /// are full.
    Piece { bytes: u32 },
    /// Forget it.
    Stop,
    /// The memory begins with so many bytes of what the manager wanted for a
    /// driver, and keeps them until [`UpdateOrder::DriverTaken`].
    Fetched(Result<u32, DriverProblem>),
}
