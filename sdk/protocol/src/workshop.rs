//! How a driver comes to be: the cell `workshop` leads through the steps, the
//! program shows them and carries the questions to a model.

use alloc::string::String;
use serde::{Deserialize, Serialize};

use crate::{End, UsbDevice};

/// Longest document about a device, all of its files together.
pub const MAX_SOURCE: usize = 64 << 10;
/// Longest text of a person to the model, in bytes.
pub const MAX_WORDS: usize = 800;

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum WorkshopRequest {
    /// Begins with this device. What was there before is gone. A model says
    /// first what it takes the device for.
    Begin(UsbDevice),
    /// The person agreed that a model builds the driver and that it starts
    /// after a review. `words` says what is different from what the model
    /// thinks. Without any, it is right.
    Build {
        words: String,
    },
    /// The person agreed to go on where the work stopped.
    GoOn,
    /// Only a person can say it.
    Works,
    DoesNotWork {
        words: String,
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
    /// What the person should know, in whole sentences.
    Problem,
    /// Numbers in the program that no document knows, with a comma between.
    Guesses,
    /// What the reviewer says about the program.
    Review,
    /// What the model asks the person: first what the device is, later whether
    /// it works.
    Question,
    /// What the reviewer says about the description.
    Check,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct WorkshopState {
    pub step: Step,
    pub device: UsbDevice,
    /// Size of the documents in bytes, 0 before there are any.
    pub source: u32,
    /// How often the model may still correct something by itself.
    pub corrections: u8,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum Step {
    /// There is no device.
    #[default]
    Empty,
    /// The model finds out what the device is.
    Guessing,
    /// The person says whether that is right. It is the only question before
    /// the driver runs.
    Question,
    /// EvolOS cannot do yet what the device needs.
    Impossible,
    /// The model names files that can help.
    Finding,
    Loading,
    /// The model writes the description.
    Describing,
    /// A reviewer reads the description.
    Checking,
    /// The model writes or corrects the program.
    Writing,
    /// A reviewer looks for harm in the program.
    Reviewing,
    /// The reviewer agreed. The manager starts the driver.
    Trying,
    /// The driver runs. The person says whether the device works.
    Runs,
    /// The work stopped, and the person can let it go on.
    Stuck,
    /// The person confirmed it.
    Works,
}

impl Step {
    /// A model writes.
    pub fn is_asking(self) -> bool {
        matches!(
            self,
            Step::Guessing
                | Step::Finding
                | Step::Describing
                | Step::Checking
                | Step::Writing
                | Step::Reviewing
        )
    }

    /// It goes on without the person.
    pub fn is_working(self) -> bool {
        self.is_asking() || matches!(self, Step::Loading | Step::Trying)
    }

    /// A driver runs or is about to.
    pub fn is_trying(self) -> bool {
        matches!(self, Step::Trying | Step::Runs | Step::Works)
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
