//! What cells say to each other. Every message is one of the enums below.
//!
//! New variants go to the end, because their position is their number on the
//! wire. Any other change raises [`VERSION`].
#![cfg_attr(not(test), no_std)]

extern crate alloc;

mod driver;
pub mod keys;
mod link;

use alloc::string::String;
use serde::{Deserialize, Serialize};

pub use driver::InputDriver;
pub use link::{Link, ROUND};

pub const VERSION: u32 = 1;

/// Handle of the channel to the manager in every cell. All other rights arrive
/// through it, each with a message that says what it is.
pub const MANAGER: u32 = 1;

/// Longest text in one message. Leaves room for everything around it.
pub const MAX_TEXT: usize = 800;

/// What two connected cells talk about.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Service {
    /// Drivers send [`InputEvent`] to the display.
    Input,
    /// The display sends [`WindowEvent`], the program answers with [`WindowRequest`].
    Window,
    /// The program sends [`ModelRequest`], the model answers with [`ModelEvent`].
    Model,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum FromManager {
    /// Comes with a channel. A new one replaces a broken one.
    Connect {
        service: Service,
        version: u32,
    },
    /// Comes with the memory of the screen.
    Screen(Screen),
    /// Comes with the port 0x60.
    KeyboardData,
    /// Comes with the port 0x64.
    KeyboardCommand,
    /// Comes with the registers of an xHCI controller.
    UsbController,
    /// Comes with the authority to create memory for devices.
    Dma,
    /// Comes with the memory of the model file. The cores are what the PC has.
    ModelFile {
        bytes: u64,
        cores: u32,
    },
    /// There will be no model file, for this reason.
    NoModelFile(String),
    Computer(Computer),
    Cell {
        index: u8,
        cell: CellInfo,
    },
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum ToManager {
    ShutDown,
    Restart,
    /// Ends a cell. The manager starts it again.
    EndCell(u8),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Screen {
    pub width: u32,
    pub height: u32,
    /// Pixels from one line to the next.
    pub stride: u32,
    pub blue_first: bool,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Computer {
    pub version: String,
    pub processor: String,
    pub cores: u32,
    pub memory_mib: u32,
    pub firmware: String,
    pub secure_boot: String,
    pub screen: String,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum CellState {
    Running,
    /// Ended and about to start again.
    Restarting,
    /// Ended too often, so the next try takes longer, or its program is missing.
    Failed,
    /// It found nothing to do on this PC.
    NotNeeded,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct CellInfo {
    pub name: String,
    pub state: CellState,
    pub restarts: u32,
    /// What the manager gave to the cell, in words.
    pub rights: String,
    /// Cells it can talk to.
    pub talks_to: String,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum InputEvent {
    /// Which devices the driver currently serves.
    Devices { keyboard: bool, mouse: bool },
    /// Number of the key as in the USB HID tables, for every kind of keyboard.
    Key { usage: u8, pressed: bool },
    /// Positive numbers go right and down.
    Move { x: i16, y: i16 },
    /// From 0 to [`POSITION_MAX`] on both axes.
    Position { x: u16, y: u16 },
    /// 0 is the left button.
    Button { button: u8, pressed: bool },
    /// Positive numbers scroll up.
    Wheel(i8),
}

pub const POSITION_MAX: u16 = 0x7FFF;

/// A key that went down or repeats, with what is held or switched on.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Key {
    pub usage: u8,
    pub shift: bool,
    pub control: bool,
    pub alt: bool,
    /// The right Alt key, which chooses a third character on many layouts.
    pub alt_graph: bool,
    pub caps_lock: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum WindowEvent {
    /// Comes with memory to draw in: 0x00RRGGBB for each pixel, without gaps.
    Surface {
        width: u32,
        height: u32,
    },
    Key(Key),
    Pointer {
        x: u32,
        y: u32,
        pressed: bool,
    },
    /// Positive numbers scroll up.
    Wheel(i32),
    /// The last damage is on the screen.
    Shown,
    Devices {
        keyboard: bool,
        mouse: bool,
    },
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum WindowRequest {
    /// This part of the surface has new content. The next one has to wait for
    /// [`WindowEvent::Shown`].
    Damage(Area),
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Area {
    pub x: u32,
    pub y: u32,
    pub width: u32,
    pub height: u32,
}

impl Area {
    pub fn is_empty(self) -> bool {
        self.width == 0 || self.height == 0
    }

    pub fn right(self) -> u32 {
        self.x.saturating_add(self.width)
    }

    pub fn bottom(self) -> u32 {
        self.y.saturating_add(self.height)
    }

    /// The smallest area around both.
    pub fn union(self, other: Area) -> Area {
        if self.is_empty() {
            return other;
        }
        if other.is_empty() {
            return self;
        }
        let x = self.x.min(other.x);
        let y = self.y.min(other.y);
        Area {
            x,
            y,
            width: self.right().max(other.right()) - x,
            height: self.bottom().max(other.bottom()) - y,
        }
    }

    pub fn intersection(self, other: Area) -> Area {
        let x = self.x.max(other.x);
        let y = self.y.max(other.y);
        Area {
            x,
            y,
            width: self.right().min(other.right()).saturating_sub(x),
            height: self.bottom().min(other.bottom()).saturating_sub(y),
        }
    }
}

/// The program numbers its conversations, so that late answers to an old one
/// can be recognized.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum ModelRequest {
    /// Part of a message of the user. The last part starts the answer.
    Say {
        chat: u32,
        text: String,
        last: bool,
    },
    Stop,
    NewChat {
        chat: u32,
    },
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum ModelEvent {
    /// Getting ready, in percent.
    Loading(u8),
    /// Waits for a message in this conversation.
    Ready {
        name: String,
        chat: u32,
        /// Like in [`ModelEvent::Done`].
        left: u8,
    },
    /// There will be no answers, for this reason.
    Unavailable(String),
    /// Part of what was said before the program connected.
    History {
        user: bool,
        text: String,
        last: bool,
        /// How the answer ended. Means nothing for a question.
        end: End,
    },
    /// Reading the message before the answer, in tokens.
    Reading {
        chat: u32,
        done: u32,
        total: u32,
    },
    Text {
        chat: u32,
        text: String,
    },
    Done {
        chat: u32,
        end: End,
        /// Room for this conversation that is still free, in percent. Nothing
        /// means that no question fits any more.
        left: u8,
        speed: Speed,
    },
}

/// Why an answer is over.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum End {
    Finished,
    Stopped,
    /// The model did not find an end by itself.
    TooLong,
    /// The conversation no longer fits into the memory of the model.
    Full,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Speed {
    pub tokens: u32,
    pub milliseconds: u32,
}

/// Splits text into parts that fit into a message. Empty text has one part.
pub fn parts(text: &str) -> impl Iterator<Item = &str> {
    let mut rest = Some(text);
    core::iter::from_fn(move || {
        let text = rest?;
        let (part, after) = text.split_at(text.floor_char_boundary(MAX_TEXT));
        rest = (!after.is_empty()).then_some(after);
        Some(part)
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use evolos_cell::api::MAX_MESSAGE;

    #[test]
    fn text_is_split_between_letters() {
        let text = "ä€😀x".repeat(500);
        let all: Vec<&str> = parts(&text).collect();
        assert!(all.len() > 1 && all.iter().all(|part| part.len() <= MAX_TEXT));
        assert_eq!(all.concat(), text);
        assert_eq!(parts("").collect::<Vec<_>>(), [""]);
    }

    #[test]
    fn the_longest_text_fits_into_a_message() {
        let event = ModelEvent::Text {
            chat: u32::MAX,
            text: "x".repeat(MAX_TEXT),
        };
        assert!(link::encode(&event).len() <= MAX_MESSAGE);
    }

    #[test]
    fn messages_survive_the_way() {
        let message = FromManager::Cell {
            index: 3,
            cell: CellInfo {
                name: "chat".into(),
                state: CellState::Restarting,
                restarts: 2,
                rights: "none".into(),
                talks_to: "display".into(),
            },
        };
        assert_eq!(link::decode(&link::encode(&message)), Some(message));
    }

    #[test]
    fn nonsense_is_ignored() {
        assert_eq!(link::decode::<ModelEvent>(&[]), None);
        assert_eq!(link::decode::<ModelEvent>(&[200, 1, 2]), None);
        let length_beyond_the_message = [0, 1, 255, 255, 255, 15];
        assert_eq!(
            link::decode::<ModelRequest>(&length_beyond_the_message),
            None
        );
        let mut long = link::encode(&ModelRequest::Stop);
        long.push(0);
        assert_eq!(link::decode::<ModelRequest>(&long), None);
    }

    #[test]
    fn areas_never_overflow() {
        let area = |x, y, width, height| Area {
            x,
            y,
            width,
            height,
        };
        let (a, b) = (area(2, 2, 4, 4), area(4, 0, 9, 3));
        assert_eq!(a.union(b), area(2, 0, 11, 6));
        assert_eq!(a.intersection(b), area(4, 2, 2, 1));
        assert!(a.intersection(area(6, 0, 9, 9)).is_empty());
        assert_eq!(a.union(Area::default()), a);
        let huge = area(u32::MAX, u32::MAX, u32::MAX, u32::MAX);
        assert!(a.intersection(huge).is_empty());
    }
}
