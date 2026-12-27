//! How a driver comes to be: the cell `workshop` leads through the steps, the
//! program shows them and carries the questions to a model.

use alloc::string::String;
use serde::{Deserialize, Serialize};

use crate::{End, UsbDevice};

/// Longest document about a device, all of its files together.
pub const MAX_SOURCE: usize = 64 << 10;
/// Most corrections that a person can allow at once.
pub const MAX_CORRECTIONS: u8 = 9;

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum WorkshopRequest {
    /// Begins with this device. What was there before is gone.
    Begin(UsbDevice),
    /// Asks a model which files of FreeBSD fit to the device.
    Find,
    /// The person agreed to load the files that the model named.
    Load,
    /// Takes the file that the person put on the stick.
    UseFile,
    /// The person wants a description of the device.
    Describe,
    /// The person read the description and wants the program.
    Write {
        corrections: u8,
    },
    /// The person read the program and agreed. The manager starts it.
    Try,
    /// Only a person can say it.
    Works,
    DoesNotWork,
    /// More corrections after the last ones did not help.
    More {
        corrections: u8,
    },
    /// Ends what is going on and keeps what is there.
    Stop,
    /// Part of the answer to [`WorkshopEvent::Ask`].
    Answer(String),
    Answered(End),
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum WorkshopEvent {
    /// After every change.
    State(WorkshopState),
    /// A paper that changed, in parts. The first part replaces the old one.
    Paper {
        paper: Paper,
        text: String,
        first: bool,
    },
    /// Part of a question that only a strong model can answer.
    Ask { text: String, last: bool },
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
pub enum Paper {
    /// Names of the files, one on each line.
    Files,
    Description,
    Program,
    /// What the driver wrote in the last try.
    Log,
    /// What went wrong last, in whole sentences.
    Problem,
    /// Numbers in the program that no document knows, with a comma between.
    Guesses,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct WorkshopState {
    pub step: Step,
    pub device: UsbDevice,
    /// Size of the documents in bytes, 0 before there are any.
    pub source: u32,
    /// How often the model may still correct the program.
    pub corrections: u8,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum Step {
    /// There is no device.
    #[default]
    Empty,
    /// The device needs a document.
    Source,
    /// The model names files.
    Finding,
    /// The person decides about the files.
    Found,
    Loading,
    /// The document is there.
    Ready,
    /// The model writes the description.
    Describing,
    Description,
    /// The model writes or corrects the program.
    Writing,
    /// The person decides about the program.
    Program,
    Trying,
    /// The corrections are used up.
    Stuck,
    /// The person confirmed it.
    Works,
}

impl Step {
    /// A model writes.
    pub fn is_asking(self) -> bool {
        matches!(self, Step::Finding | Step::Describing | Step::Writing)
    }
}

/// What a driver on trial tells the workshop.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum TrialEvent {
    Log(String),
    /// The function `start` came to its end.
    Started,
    /// The program says that this is not its device.
    NoDevice,
    /// The program broke a rule or has a mistake.
    Failed(String),
    /// The device was unplugged or never answered, whatever the program does.
    Gone,
}

/// The workshop asks the storage for the file that the person added.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum SourceRequest {
    Read,
}

/// The name of that file in the folder of EvolOS.
pub const SOURCE_FILE: &str = "SOURCE.TXT";

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum SourceEvent {
    Part {
        text: String,
        last: bool,
    },
    Missing,
    /// Longer than [`MAX_SOURCE`].
    TooLong,
    /// It is no text or the stick did not answer.
    Unreadable,
}
