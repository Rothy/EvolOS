//! What the program with the window and a view in its own cell say to each
//! other. The view can be a web page or one that EvolOS made. Nothing in here
//! depends on what draws it.

use alloc::{string::String, vec::Vec};
use serde::{Deserialize, Serialize};

use crate::{Area, Hands, Key};

/// Most points of a picture on each side.
pub const MAX_VIEW: u32 = 16_384;
/// How many views are open at the same time.
pub const MOST_VIEWS: usize = 4;
/// Most bytes of the text of a link.
pub const MAX_LINK_TEXT: usize = 160;

/// What runs in the cell of a view.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum ViewKind {
    Page,
    Made,
    /// The live picture of a camera, which the view hears of by itself.
    Camera,
    /// The screen of another computer of the unit. The view gets
    /// [`crate::Service::PassedLine`] and [`crate::Service::Session`] as well. What it
    /// shows comes from a stranger, so of [`FromView`] only `Engine`, `Alive`, `Drawn`,
    /// `RealSize` and `Hands` count, and nothing of it is for a model. If the person
    /// operates that computer, every key belongs to it, also Tab and Escape. Only
    /// Control + Escape never comes here, because it closes the view. The letter of a key
    /// does not count: the layout has travelled before.
    Remote,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum ToView {
    /// Shows this. The view asks for its content with [`FromView::Load`], like
    /// for every other file. A view that EvolOS made has an empty address.
    Open {
        address: String,
        /// Whether programs in the page may run.
        scripts: bool,
    },
    /// Comes with memory for the picture, unless that of the last one is large
    /// enough: 0x00RRGGBB for each point, line after line without gaps.
    Size {
        width: u32,
        height: u32,
    },
    /// The picture is on the screen. The view may write into its memory again.
    Shown,
    /// Whether anybody sees it. A view that nobody sees does not draw.
    Visible(bool),
    Key {
        key: Key,
        /// What the key writes on the keyboard of the person.
        letter: Option<char>,
    },
    /// Points from the upper left corner, outside if the pointer has left.
    Pointer {
        x: i32,
        y: i32,
        pressed: bool,
    },
    /// Positive numbers scroll up.
    Wheel(i32),
    /// The keys go somewhere else. For the screen of another computer, a button that was
    /// held in it is up as well, and it was no click: something here covers the view now.
    Leave,
    /// When this PC started, in milliseconds since 1970 on the clock on the wall.
    Started(u64),
    /// The view has to answer with [`FromView::Alive`].
    Check(u32),
    /// The file is there, at this address in the end. Its data follows.
    Found {
        id: u32,
        address: String,
    },
    /// At most [`crate::MAX_TEXT`] bytes.
    Data {
        id: u32,
        data: Vec<u8>,
    },
    Done {
        id: u32,
    },
    /// There is no such file, or the view may not have it.
    Failed {
        id: u32,
    },
    /// Asks for the text and the links, for the AI.
    Read,
    /// The person comes to the view, so the keys go there.
    Begin,
    /// Uses an element by the name it has in the text, as the person would. The
    /// answer is [`FromView::Used`].
    Use {
        name: String,
        /// The value is what came with [`ToView::Value`] since the last time.
        has_value: bool,
    },
    /// Shows only these own elements, one below the other and each at most this
    /// high, on this color. Without names, the whole view comes back.
    Parts {
        names: Vec<String>,
        height: u32,
        ground: u32,
    },
    /// Part of the value for the next [`ToView::Use`].
    Value(String),
    /// Part of the cookies that scripts in the page can read, like `a=1; b=2`.
    /// Without this message, the page has none and cannot keep any.
    Cookies {
        text: String,
        is_last: bool,
    },
    /// For the screen of another computer. With `true`, each point of it is one point
    /// here, and the view shows the part around the pointer. With `false`, it shows
    /// all of it, smaller if needed and never larger. Until this comes, the view
    /// chooses.
    RealSize(bool),
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum FromView {
    /// What draws it, with its version. Comes first.
    Engine(String),
    Alive(u32),
    Title(String),
    /// A symbol for the menu.
    Icon(String),
    /// What went wrong inside of it. Empty if nothing is wrong any more.
    Problem(String),
    /// This part of the picture is new. It belongs to the last size with these
    /// numbers, and does not change until [`ToView::Shown`].
    Drawn {
        width: u32,
        height: u32,
        area: Area,
    },
    /// Needs a file. The answers carry the same number.
    Load {
        id: u32,
        address: String,
    },
    /// The person chose a link that leads to another page.
    Open {
        address: String,
    },
    /// The view had no use for this key.
    Unused(Key),
    /// Part of the text, after [`ToView::Read`].
    Text(String),
    Link {
        text: String,
        address: String,
    },
    /// Text and links are complete.
    WasRead,
    /// What came out of [`ToView::Use`], or why it did not work.
    Used {
        is_done: bool,
        text: String,
    },
    /// Where one of the [`ToView::Parts`] is in the picture that comes next.
    Part {
        name: String,
        y: u32,
        height: u32,
    },
    /// Part of the description, with the values as they are now.
    Values {
        text: String,
        is_last: bool,
    },
    /// Part of what the person entered, for the next [`FromView::Send`]. All
    /// together at most [`crate::MAX_CONTENT`] bytes.
    Content(Vec<u8>),
    /// The person sends a form. The answer is the next page.
    Send {
        address: String,
        /// At most [`crate::MAX_CONTENT_KIND`] letters.
        kind: String,
    },
    /// A script in the page sets this cookie.
    Cookie(String),
    /// How the screen of another computer is shown now, see [`ToView::RealSize`].
    /// Before its first picture, and after each change. `None`: all of it fits in real
    /// size, so there is nothing to choose.
    RealSize(Option<bool>),
    /// For a person who operates another computer. Comes with each change, and never if
    /// the person only sees its screen.
    Hands(Hands),
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{MAX_CONTENT_KIND, MAX_TEXT, link::encode};
    use evolos_cell::api::MAX_MESSAGE;

    #[test]
    fn the_longest_messages_fit() {
        let (id, text) = (u32::MAX, "x".repeat(MAX_TEXT));
        let to = [
            ToView::Open {
                address: text.clone(),
                scripts: true,
            },
            ToView::Found {
                id,
                address: text.clone(),
            },
            ToView::Data {
                id,
                data: vec![0xFF; MAX_TEXT],
            },
            ToView::Use {
                name: "x".repeat(MAX_TEXT),
                has_value: true,
            },
            ToView::Value("x".repeat(MAX_TEXT)),
            ToView::Parts {
                names: vec!["x".repeat(MAX_TEXT / 8); 8],
                height: u32::MAX,
                ground: u32::MAX,
            },
        ];
        assert!(to.iter().all(|event| encode(event).len() <= MAX_MESSAGE));
        let from = [
            FromView::Load {
                id,
                address: text.clone(),
            },
            FromView::Text(text.clone()),
            FromView::Send {
                address: text.clone(),
                kind: "x".repeat(MAX_CONTENT_KIND),
            },
            FromView::Used {
                is_done: true,
                text: text.clone(),
            },
            FromView::Part {
                name: text.clone(),
                y: u32::MAX,
                height: u32::MAX,
            },
            FromView::Values {
                text: text.clone(),
                is_last: true,
            },
            FromView::Link {
                text: "x".repeat(MAX_LINK_TEXT),
                address: text,
            },
        ];
        assert!(from.iter().all(|event| encode(event).len() <= MAX_MESSAGE));
    }
}
