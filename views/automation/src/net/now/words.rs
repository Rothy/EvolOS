//! What the view says. Names come from people and can be a plural, such as "Garden lights",
//! so no word of a sentence depends on them.

use alloc::{borrow::Cow, format, string::String};

use evolos_protocol::RoomPart;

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

/// Whether there are more of them elsewhere, which the sentence does not count. Then it says
/// "here", so that nobody takes it for the whole home.
pub(super) fn lamps_on(count: usize, first: &str, is_here: bool) -> String {
    match (count, is_here) {
        (1, false) => format!("One lamp is on: {first}."),
        (1, true) => format!("One lamp is on here: {first}."),
        (_, false) => format!("{} lamps are on.", number(count)),
        (_, true) => format!("{} lamps are on here.", number(count)),
    }
}

/// How many there are, and whether nothing is known about some others.
pub(super) const fn lamps_off(count: usize, is_all: bool, is_here: bool) -> &'static str {
    match (is_all, count, is_here) {
        (false, _, false) => "No other lamp is on.",
        (false, _, true) => "No other lamp is on here.",
        (_, 1, false) => "The lamp is off.",
        (_, 1, true) => "The lamp is off here.",
        (_, _, false) => "All lamps are off.",
        (_, _, true) => "All lamps are off here.",
    }
}

/// Something that is no lamp, and whether a lamp is on as well.
pub(super) fn others_on(count: usize, first: &str, has_lamps: bool, is_here: bool) -> String {
    match (count, has_lamps, is_here) {
        (1, true, false) => format!("One other thing is on: {first}."),
        (1, true, true) => format!("One other thing is on here: {first}."),
        (1, false, false) => format!("One thing is on: {first}."),
        (1, false, true) => format!("One thing is on here: {first}."),
        (_, true, false) => format!("{} other things are on.", number(count)),
        (_, true, true) => format!("{} other things are on here.", number(count)),
        (_, false, false) => format!("{} things are on.", number(count)),
        (_, false, true) => format!("{} things are on here.", number(count)),
    }
}

pub(super) const fn nothing_on(is_here: bool) -> &'static str {
    if is_here {
        "Nothing is on here."
    } else {
        "Nothing is on."
    }
}

pub(super) fn open(sort: Sort, count: usize, first: &str, is_here: bool) -> String {
    match (sort, count, is_here) {
        (Sort::Windows, 1, false) => format!("One window is open: {first}."),
        (Sort::Windows, 1, true) => format!("One window is open here: {first}."),
        (Sort::Windows, _, false) => format!("{} windows are open.", number(count)),
        (Sort::Windows, _, true) => format!("{} windows are open here.", number(count)),
        (Sort::Doors, 1, false) => format!("One door is open: {first}."),
        (Sort::Doors, 1, true) => format!("One door is open here: {first}."),
        (Sort::Doors, _, false) => format!("{} doors are open.", number(count)),
        (Sort::Doors, _, true) => format!("{} doors are open here.", number(count)),
        (_, 1, false) => format!("Open: {first}."),
        (_, 1, true) => format!("Open here: {first}."),
        (_, _, false) => format!("{} windows and doors are open.", number(count)),
        (_, _, true) => format!("{} windows and doors are open here.", number(count)),
    }
}

pub(super) const fn closed(sort: Sort, count: usize, is_all: bool, is_here: bool) -> &'static str {
    match (is_all, sort, count, is_here) {
        (false, .., false) => "Nothing else is open.",
        (false, .., true) => "Nothing else is open here.",
        (_, Sort::Windows, 1, false) => "The window is closed.",
        (_, Sort::Windows, 1, true) => "The window is closed here.",
        (_, Sort::Windows, _, false) => "All windows are closed.",
        (_, Sort::Windows, _, true) => "All windows are closed here.",
        (_, Sort::Doors, 1, false) => "The door is closed.",
        (_, Sort::Doors, 1, true) => "The door is closed here.",
        (_, Sort::Doors, _, false) => "All doors are closed.",
        (_, Sort::Doors, _, true) => "All doors are closed here.",
        (.., false) => "All windows and doors are closed.",
        (.., true) => "All windows and doors are closed here.",
    }
}

/// There are things, but no state of them.
pub(super) const NOBODY_KNOWS: &str = "EvolOS does not know yet how it is now.";
/// There are only values.
pub(super) const MEASURED: &str = "This is measured now.";
pub(super) const NOTHING: &str = "Nothing in this net can be switched or measured yet.";
/// The person said what they want to see.
pub(super) const NOTHING_IN_SIGHT: &str = "Nothing of this is there now.";

/// In kiosk mode, before the view is there.
pub(super) const WAITS: &str = "One moment. This view comes as soon as Automation is ready.";

pub(super) const HINT: &str = "Select a thing to switch it, and a room to see only that one.";
pub(super) const HINT_ALONE: &str = "Select a thing to switch it.";
pub(super) const HINT_IN_ROOM: &str = "Select the room again to see all rooms.";

/// What a view is called if it shows all there is, and the way back to that.
pub(super) const EVERYTHING: &str = "Everything";
pub(super) const LARGER: &str = "Larger";
pub(super) const SMALLER: &str = "Smaller";
pub(super) const KEEP: &str = "Keep this view";
/// The name of a view with everything, if nobody gave it another one.
pub(super) const OVERVIEW: &str = "Overview";
pub(super) const WHERE: &str = "Where it is shown";
pub(super) const DROP: &str = "Remove this view";
pub(super) const SHOW_EVERYTHING: &str = "Show everything";
pub(super) const KEEPING: &str = "Saving the view...";
pub(super) const NOT_KEPT: &str = "The view was not saved";
pub(super) const TRY_AGAIN: &str = "It is still here. Try it again.";

/// Everything of one kind, in a list and as a name.
pub(super) const fn kind(part: &RoomPart) -> &'static str {
    match part {
        RoomPart::Lamps => "Lamps",
        RoomPart::Windows => "Windows",
        RoomPart::Doors => "Doors",
        RoomPart::Others => "Other things",
        RoomPart::Values => "Values",
        RoomPart::Temperatures => "Temperatures",
        RoomPart::Room(_) | RoomPart::Group(_) | RoomPart::Thing(_) => "",
    }
}

/// A device or a group that a view still names.
pub(super) const GONE: &str = "something that was removed";

/// The name of a view.
pub(super) fn without(names: &str) -> String {
    format!("Without {names}")
}

pub(super) fn shows_only(names: &str) -> String {
    format!("You see only: {names}.")
}

pub(super) fn shows_without(names: &str) -> String {
    format!("Left out: {names}.")
}

pub(super) fn shows_only_without(only: &str, without: &str) -> String {
    format!("You see only: {only}. Left out: {without}.")
}
