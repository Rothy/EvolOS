//! How an old device gets a second life: the cell `analysis` leads, the program
//! shows it and carries the questions to a model that can see.

use alloc::{string::String, vec::Vec};
use evolos_device::Voltage;
use serde::{Deserialize, Serialize};

use crate::End;

/// Longest photo that goes to a model, in bytes.
pub const MAX_PHOTO: usize = 360 << 10;
/// Longest photo on the stick, in bytes.
pub const MAX_PHOTO_FILE: usize = 12 << 20;
/// Most photos at once.
pub const MAX_PHOTOS: usize = 24;
/// Longest text of a person, and longest text that a person gets to read.
pub const MAX_REMARK: usize = 400;
/// Longest text of a serial port that goes to a model.
pub const MAX_HEARD: usize = 2400;
/// The folder for photos in the folder of EvolOS.
pub const PHOTO_FOLDER: &str = "PHOTOS";

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum AnalysisRequest {
    /// Begins with a device that the person calls like this. The person agreed
    /// that a model looks for it on the web. What was there before is gone.
    Begin(String),
    /// Looks for photos on the stick.
    Look,
    /// The person agreed that a model sees this photo.
    Show(u8),
    /// The person has something to say, or an answer.
    Say(String),
    /// Goes this way.
    Choose(u8),
    /// The step is done.
    Done,
    /// Asks again what had no answer.
    Again,
    /// Forgets everything.
    Clear,
    /// Part of the answer to [`AnalysisEvent::Ask`].
    Answer(String),
    Answered(End),
    /// Part of what [`AnalysisEvent::Keep`] once said. Goes on from there if
    /// there is no device yet.
    Restore {
        text: String,
        last: bool,
    },
    /// The helper measured this at the contact, and the person took the value.
    Measured(Voltage),
    /// Part of what the helper heard. The person has read it and agreed that a
    /// model reads it too. At most [`MAX_HEARD`] in all.
    Heard {
        speed: u32,
        text: String,
        last: bool,
    },
    /// What appeared at USB after the person was asked to connect the device,
    /// one line for each. The person has seen it. At most [`MAX_TEXT`] bytes.
    Seen(String),
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum AnalysisEvent {
    /// After every change, and after everything that belongs to it.
    State(AnalysisState),
    /// What the model says. It begins a new answer, so the findings, the ways
    /// and the notes of the last one are gone.
    Said(String),
    /// What the person can do now. Replaces the task before.
    Task(String),
    /// One of the things that the model knows or expects.
    Finding { index: u8, finding: Finding },
    /// One of the ways to go.
    Way { index: u8, way: Way },
    /// Part of what the model noted, for those who want to know more.
    Notes { text: String, first: bool },
    /// Why something did not work, in whole sentences. Empty if it did.
    Problem(String),
    /// A photo from the stick. The first replaces all.
    Photo {
        index: u8,
        name: String,
        width: u16,
        height: u16,
    },
    /// Part of its small picture: red, green and blue of each pixel.
    Pixels { index: u8, data: Vec<u8> },
    /// No more photos come. How many there are.
    AllPhotos(u8),
    /// Part of the photo that goes with the next question.
    See(Vec<u8>),
    /// Part of a question that only a model can answer that sees and searches.
    Ask { text: String, last: bool },
    /// Part of what the program keeps until the next start. Replaces what it
    /// kept before. Without any text, there is nothing to keep.
    Keep { text: String, last: bool },
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct AnalysisState {
    pub step: AnalysisStep,
    /// What the device is called.
    pub name: String,
    /// It has mains voltage or a dangerous battery inside.
    pub stays_closed: bool,
    /// The photos on the stick are being read.
    pub is_looking: bool,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum AnalysisStep {
    /// There is no device.
    #[default]
    Empty,
    /// The model looks for the device on the web, or thinks.
    Thinking,
    /// The person shows a photo.
    Photo,
    /// The person chooses a way.
    Choice,
    /// The person does one thing.
    Task,
    /// It is done, or nothing more can be done.
    End,
    /// The model did not answer.
    Failed,
    /// The person answers a question in words.
    Question,
    /// The helper measures the voltage at a contact.
    Measure,
    /// The helper listens at a contact that was measured before.
    Listen,
    /// The person connects the device to this PC with a USB cable.
    Usb,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Finding {
    pub text: String,
    /// A photo or the person confirmed it.
    pub is_confirmed: bool,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Way {
    pub title: String,
    pub text: String,
    pub effort: Effort,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Effort {
    Hour,
    Evening,
    Weekend,
    /// Nobody has done it yet.
    Project,
}

/// The analysis asks the storage for the photos.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum PhotosRequest {
    /// Begins again and sends the first one.
    First,
    Next,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum PhotosEvent {
    /// Part of a photo. The last one is the answer to one request.
    Part {
        name: String,
        data: Vec<u8>,
        last: bool,
    },
    /// This one is too long or cannot be read.
    Skipped { name: String },
    /// There are no more.
    End,
    /// There is no stick, or it does not answer.
    NoStick,
}
