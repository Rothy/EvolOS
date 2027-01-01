//! What the view says. Names come from people and can be a plural, such as "Garden lights",
//! so no word of a sentence depends on them.

use alloc::{borrow::Cow, format, string::String};

use crate::groups::Sort;

pub(super) const ON: &str = "on";
pub(super) const OFF: &str = "off";
pub(super) const OPEN: &str = "open";
pub(super) const CLOSED: &str = "closed";
pub(super) const SHOULD_BE_ON: &str = "off, should be on";
pub(super) const SHOULD_BE_OFF: &str = "on, should be off";
pub(super) const NOT_REACHED: &str = "not reached";
pub(super) const NOT_KNOWN: &str = "not known";
pub(super) const SHOW_ALL: &str = "show all";

/// With this, there is room for any state.
pub(super) const LONGEST: &str = SHOULD_BE_ON;

/// The title of a button to this view.
pub(in crate::net) const NOW: &str = "Now";

/// Below the name of something that a person has just switched.
pub(super) const fn waits(is_asked: bool, on: bool) -> &'static str {
    match (is_asked, on) {
        (true, _) => "waits for you",
        (_, true) => "switching on",
        (_, false) => "switching off",
    }
}

pub(super) fn more(count: usize) -> String {
    format!("{count} more")
}

/// A number at the beginning of a sentence.
fn number(count: usize) -> Cow<'static, str> {
    const WORDS: [&str; 13] = [
        "No", "One", "Two", "Three", "Four", "Five", "Six", "Seven", "Eight", "Nine", "Ten",
        "Eleven", "Twelve",
    ];
    match WORDS.get(count) {
        Some(&word) => word.into(),
        None => format!("{count}").into(),
    }
}

pub(super) fn not_reached(count: usize, first: &str) -> String {
    match count {
        1 => format!("One device is not reached: {first}."),
        _ => format!("{} devices are not reached.", number(count)),
    }
}

/// A lamp, a window or something else that was never measured, or too long ago.
pub(super) fn not_known(count: usize, first: &str) -> String {
    match count {
        1 => format!("One state is not known: {first}."),
        _ => format!("{} states are not known.", number(count)),
    }
}

pub(super) fn lamps_on(count: usize, first: &str) -> String {
    match count {
        1 => format!("One lamp is on: {first}."),
        _ => format!("{} lamps are on.", number(count)),
    }
}

/// How many there are, and whether nothing is known about some others.
pub(super) const fn lamps_off(count: usize, is_all: bool) -> &'static str {
    match (is_all, count) {
        (false, _) => "No other lamp is on.",
        (_, 1) => "The lamp is off.",
        _ => "All lamps are off.",
    }
}

/// Something that is no lamp, and whether a lamp is on as well.
pub(super) fn others_on(count: usize, first: &str, has_lamps: bool) -> String {
    match (count, has_lamps) {
        (1, true) => format!("One other thing is on: {first}."),
        (1, false) => format!("One thing is on: {first}."),
        (_, true) => format!("{} other things are on.", number(count)),
        (_, false) => format!("{} things are on.", number(count)),
    }
}

pub(super) const NOTHING_ON: &str = "Nothing is on.";

pub(super) fn open(sort: Sort, count: usize, first: &str) -> String {
    match (sort, count) {
        (Sort::Windows, 1) => format!("One window is open: {first}."),
        (Sort::Windows, _) => format!("{} windows are open.", number(count)),
        (Sort::Doors, 1) => format!("One door is open: {first}."),
        (Sort::Doors, _) => format!("{} doors are open.", number(count)),
        (_, 1) => format!("Open: {first}."),
        (_, _) => format!("{} windows and doors are open.", number(count)),
    }
}

pub(super) const fn closed(sort: Sort, count: usize, is_all: bool) -> &'static str {
    match (is_all, sort, count) {
        (false, ..) => "Nothing else is open.",
        (_, Sort::Windows, 1) => "The window is closed.",
        (_, Sort::Windows, _) => "All windows are closed.",
        (_, Sort::Doors, 1) => "The door is closed.",
        (_, Sort::Doors, _) => "All doors are closed.",
        _ => "All windows and doors are closed.",
    }
}

/// There are things, but no state of them.
pub(super) const NOBODY_KNOWS: &str = "EvolOS does not know yet how it is now.";
/// There are only values.
pub(super) const MEASURED: &str = "This is measured now.";
pub(super) const NOTHING: &str = "Nothing in this net can be switched or measured yet.";

pub(super) const HINT: &str = "Select a thing to switch it, and a room to see only that one.";
pub(super) const HINT_ALONE: &str = "Select a thing to switch it.";
pub(super) const HINT_IN_ROOM: &str = "Select the room again to see all rooms.";
