//! Everything that the view says about groups. All texts are here, whole and in one
//! place.

use alloc::{format, string::String};
use evolos_protocol::{ControlProblem, Tells};

use super::name::Sort;

pub(crate) const HEADING: &str = "Groups";
pub(crate) const NEW: &str = "New group";
/// In its place, if a person went somewhere else before they saved or cancelled.
pub(crate) const GO_ON: &str = "Go on with the group";
pub(super) const CHANGE_TITLE: &str = "Change the group";
pub(super) const CHANGE: &str = "Change";
pub(super) const SAVE: &str = "Save";
pub(super) const CANCEL: &str = "Cancel";
pub(super) const REMOVE: &str = "Remove group";
pub(super) const KEEP: &str = "Keep it";
pub(super) const SHOW_EACH: &str = "Show each";
pub(super) const HIDE: &str = "Hide";
pub(super) const ALL_ON: &str = "All on";
pub(super) const ALL_OFF: &str = "All off";

pub(super) const SEARCH: &str = "Search";
pub(super) const SEARCH_HINT: &str = "Name, room or device";
pub(super) const NAME: &str = "Name of the group";

/// Why a selection cannot be saved.
pub(super) const SELECT: &str = "Select what belongs to the group.";
pub(super) const NOT_NOW: &str = "Groups cannot be saved now. Your selection stays here.";
pub(super) const NO_MORE_GROUPS: &str =
    "There are 50 groups, and there is no room for another one. Remove one first.";

pub(super) const SAVING: &str = "Saving";
pub(super) const NOT_SAVED: &str = "EvolOS could not save this. Select \"Save\" once more.";
pub(super) const NOT_REMOVED: &str =
    "EvolOS could not remove the group. Select \"Remove group\" once more.";
pub(super) const ANSWER_NOT_SAVED: &str = "EvolOS could not save this. Select it once more.";
pub(super) const CHANGED_ELSEWHERE: &str =
    "Somebody else has just changed this group. This is how it is now.";
pub(super) const REMOVED_ELSEWHERE: &str =
    "Somebody else has just removed the group that you wanted to change.";
/// While the person is somewhere else.
pub(super) const ASIDE_NOT_SAVED: &str =
    "What you did with the group is not saved. Select \"Go on with the group\".";
/// It did not come back after Automation started again.
pub(super) const NOT_THERE: &str =
    "This group is not there any more. Select \"Save\" to make it again.";
pub(super) const IGNORED: &str =
    "There are more groups than this list can show. Some are missing here.";

pub(super) const QUESTION: &str = "When should EvolOS tell you?";
pub(super) const QUESTION_NOTE: &str =
    "This is for windows and doors. If these contacts are something else, select \"Never\".";
/// The answers, in the order of the buttons.
pub(super) const ANSWERS: [(Tells, &str); 3] = [
    (Tells::AfterAWhile, "After 15 minutes open"),
    (Tells::AtOnce, "At once"),
    (Tells::Never, "Never"),
];
pub(super) const TURN: &str = "It is the other way round";
pub(super) const TURN_NOTE: &str = "Open a window and look here. If EvolOS says that it is closed, \
                                    select \"It is the other way round\".";

pub(super) const MISSING_TITLE: &str = "Not there any more";
pub(super) const MISSING: &str = "Missing";
pub(super) const MISSING_DEVICE: &str = "A device that is not there any more";
pub(super) const A_DEVICE: &str = "a device";
pub(super) const NO_ROOM: &str = "Without a room";
pub(super) const WITH_LATER: &str = "Also what you connect to it later";
pub(super) const EMPTY: &str = "There is nothing in it.";
pub(super) const NOT_TOLD: &str = "EvolOS does not know yet how it goes here.";
pub(super) const NOT_WATCHED: &str = "EvolOS does not tell you about it.";
pub(crate) const OPEN: &str = "Open";
pub(crate) const CLOSED: &str = "Closed";
pub(super) const NOT_REACHED: &str = "Not reached";
pub(super) const NOT_KNOWN: &str = "Not known";
/// What a device calls this value.
pub(super) const TEMPERATURE: &str = "temperature";

pub(super) const GONE: &str =
    "Something in this group does not exist any more. Select \"Change\" to take it out.";
pub(super) const AWAY: &str = "EvolOS does not reach your devices now, so it cannot watch this.";

pub(super) fn too_many(count: usize) -> String {
    match count {
        1 => "This is 1 more than all groups together have room for. A whole device counts as one."
            .into(),
        _ => format!(
            "These are {count} more than all groups together have room for. A whole device counts \
             as one."
        ),
    }
}

pub(super) fn selected(count: usize, names: &str) -> String {
    format!("{count} selected: {names}")
}

/// A few names, and how many there are besides.
pub(crate) fn list(names: &[String], more: usize) -> String {
    let names = names.join(", ");
    match more {
        0 => names,
        _ => format!("{names} and {more} more"),
    }
}

pub(super) fn all_of(device: &str) -> String {
    format!("All of {device}")
}

pub(super) fn remove(name: &str) -> String {
    format!("Remove \"{name}\"?")
}

pub(super) const REMOVED: &str = "Only the group goes. Its things stay in the list.";
/// If EvolOS tells about the group.
pub(super) const REMOVED_WATCHED: &str = "Only the group goes, and its things stay in the list. \
                                          EvolOS does not tell you any more if one is open.";

/// A name for things of one sort.
pub(super) const fn name_of(sort: Sort) -> &'static str {
    match sort {
        Sort::Windows => "Windows",
        Sort::Doors => "Doors",
        Sort::WindowsAndDoors => "Windows and doors",
        Sort::Lights => "Lights",
        Sort::Outputs => "Outputs",
        Sort::Temperatures => "Temperatures",
        Sort::Other => "Group",
    }
}

pub(super) fn name_in_room(sort: Sort, room: &str) -> String {
    format!("{}, {room}", name_of(sort))
}

pub(super) fn name_with_number(name: &str, number: usize) -> String {
    format!("{name} {number}")
}

/// Contacts of which EvolOS knows that they are windows or doors. Nobody says "all" if
/// something in the group does not exist any more, here and below.
pub(super) fn open(
    open: usize,
    closed: usize,
    all: usize,
    is_complete: bool,
    names: &str,
) -> Option<String> {
    Some(match (open, closed) {
        (0, 0) => return None,
        (1, _) if all == 1 && !is_complete => "The one that is there is open.".into(),
        (0, _) if all == 1 && !is_complete => "The one that is there is closed.".into(),
        _ if closed == all && !is_complete => format!("The {all} that are there are closed."),
        _ if open == all && !is_complete => format!("The {all} that are there are open."),
        (1, _) if all == 1 => "It is open.".into(),
        (0, _) if all == 1 => "It is closed.".into(),
        (0, _) if closed == all => format!("All {all} are closed."),
        (0, 1) => format!("1 of {all} is closed."),
        (0, _) => format!("{closed} of {all} are closed."),
        _ if open == all => format!("All {all} are open."),
        (1, _) if names.is_empty() => format!("1 of {all} is open."),
        _ if names.is_empty() => format!("{open} of {all} are open."),
        (1, _) => format!("1 of {all} is open: {names}."),
        _ => format!("{open} of {all} are open: {names}."),
    })
}

pub(super) fn in_room(name: &str, room: &str) -> String {
    format!("{name} ({room})")
}

/// Contacts that can be anything.
pub(super) fn contacts(
    on: usize,
    off: usize,
    all: usize,
    is_complete: bool,
    names: &str,
) -> Option<String> {
    Some(match (on, off) {
        (0, 0) => return None,
        (1, _) if all == 1 && !is_complete => "The contact that is there is on.".into(),
        (0, _) if all == 1 && !is_complete => "The contact that is there is off.".into(),
        _ if off == all && !is_complete => format!("The {all} contacts that are there are off."),
        _ if on == all && !is_complete => format!("The {all} contacts that are there are on."),
        (1, _) if all == 1 => "The contact is on.".into(),
        (0, _) if all == 1 => "The contact is off.".into(),
        (0, _) if off == all => format!("All {all} contacts are off."),
        (0, 1) => format!("1 of {all} contacts is off."),
        (0, _) => format!("{off} of {all} contacts are off."),
        _ if on == all => format!("All {all} contacts are on."),
        (1, _) => format!("1 of {all} contacts is on: {names}."),
        _ => format!("{on} of {all} contacts are on: {names}."),
    })
}

/// If there are contacts too, the sentence says what it is about.
pub(super) fn outputs(
    on: usize,
    off: usize,
    all: usize,
    is_complete: bool,
    is_alone: bool,
) -> Option<String> {
    if !is_complete && on.max(off) == all {
        return Some(match (on, all, is_alone) {
            (_, 0, _) => return None,
            (1, 1, true) => "The one that is there is on.".into(),
            (0, 1, true) => "The one that is there is off.".into(),
            (1, 1, false) => "The output that is there is on.".into(),
            (0, 1, false) => "The output that is there is off.".into(),
            (0, _, true) => format!("The {all} that are there are off."),
            (0, _, false) => format!("The {all} outputs that are there are off."),
            (_, _, true) => format!("The {all} that are there are on."),
            (_, _, false) => format!("The {all} outputs that are there are on."),
        });
    }
    Some(match (on, off, is_alone) {
        (0, 0, _) => return None,
        (1, _, true) if all == 1 => "It is on.".into(),
        (0, _, true) if all == 1 => "It is off.".into(),
        (1, _, false) if all == 1 => "The output is on.".into(),
        (0, _, false) if all == 1 => "The output is off.".into(),
        (0, _, true) if off == all => format!("All {all} are off."),
        (0, _, false) if off == all => format!("All {all} outputs are off."),
        (0, 1, true) => format!("1 of {all} is off."),
        (0, 1, false) => format!("1 of {all} outputs is off."),
        (0, _, true) => format!("{off} of {all} are off."),
        (0, _, false) => format!("{off} of {all} outputs are off."),
        (_, _, true) if on == all => format!("All {all} are on."),
        (_, _, false) if on == all => format!("All {all} outputs are on."),
        (1, _, true) => format!("1 of {all} is on."),
        (1, _, false) => format!("1 of {all} outputs is on."),
        (_, _, true) => format!("{on} of {all} are on."),
        (_, _, false) => format!("{on} of {all} outputs are on."),
    })
}

/// Both ends of what was measured.
pub(super) fn range(least: &str, most: &str, unit: &str) -> String {
    if least == most {
        format!("{least} {unit}")
    } else {
        format!("{least} to {most} {unit}")
    }
}

pub(super) fn value(what: &str, range: &str) -> String {
    format!("{what} {range}")
}

pub(super) fn values(list: &str) -> String {
    format!("Measured: {list}.")
}

/// Without names if there is no room for them, here and below.
pub(super) fn not_reached(count: usize, names: &str) -> String {
    match count {
        1 if names.is_empty() => "1 is not reached.".into(),
        _ if names.is_empty() => format!("{count} are not reached."),
        1 => format!("1 is not reached: {names}."),
        _ => format!("{count} are not reached: {names}."),
    }
}

pub(super) fn not_measured(count: usize, names: &str) -> String {
    match count {
        1 if names.is_empty() => "1 has no measurement now.".into(),
        _ if names.is_empty() => format!("{count} have no measurement now."),
        1 => format!("1 has no measurement now: {names}."),
        _ => format!("{count} have no measurement now: {names}."),
    }
}

pub(super) fn no_value(count: usize, names: &str) -> String {
    match count {
        1 if names.is_empty() => "1 sends no new values.".into(),
        _ if names.is_empty() => format!("{count} send no new values."),
        1 => format!("1 sends no new values: {names}."),
        _ => format!("{count} send no new values: {names}."),
    }
}

pub(super) fn missing(count: usize) -> String {
    match count {
        1 => "1 is missing.".into(),
        _ => format!("{count} are missing."),
    }
}

/// Only while it is true.
pub(crate) const fn promise(tells: Tells) -> Option<&'static str> {
    match tells {
        Tells::Never => None,
        Tells::AfterAWhile => Some(
            "EvolOS tells you once one is open for 15 minutes. You see it on the screen of this \
             EvolOS, and only while it is on.",
        ),
        Tells::AtOnce => Some(
            "EvolOS tells you as soon as one is open. You see it on the screen of this EvolOS, and \
             only while it is on.",
        ),
    }
}

/// Since when something is open.
#[derive(Clone, Copy)]
pub(crate) enum Since<'a> {
    For(&'a str),
    Now,
    /// It could be another one that was open first, and that nobody reaches now.
    NotKnown,
}

pub(super) fn open_for(time: Since) -> String {
    match time {
        Since::For(time) => {
            format!("One has been open for {time}. Close what should not be open.")
        }
        Since::Now => "One has just opened. Close what should not be open.".into(),
        Since::NotKnown => "Close what should not be open.".into(),
    }
}

pub(super) fn silent(time: Option<&str>) -> String {
    match time {
        Some(time) => format!(
            "EvolOS has not heard of at least one contact for {time}, so nobody knows whether it \
             is open. Does its device have power, and does the Wi-Fi reach it?"
        ),
        None => {
            "EvolOS does not hear of at least one contact, so nobody knows whether it is open. \
                 Does its device have power, and does the Wi-Fi reach it?"
                .into()
        }
    }
}

pub(super) fn switching(on: bool, done: usize, all: usize) -> String {
    if on {
        format!("Switching on, {done} of {all} are done")
    } else {
        format!("Switching off, {done} of {all} are done")
    }
}

/// The person stopped it, or it could not be switched any more.
pub(super) fn dropped(count: usize, names: &str) -> String {
    match count {
        1 => format!("1 was not switched: {names}."),
        _ => format!("{count} were not switched: {names}."),
    }
}

/// The list below says for each of them why.
pub(super) fn not_switched(why: Option<ControlProblem>, count: usize, names: &str) -> String {
    match (why, count) {
        (Some(ControlProblem::Unconfirmed), 1) => {
            format!("1 did not answer, so nobody knows whether it was switched: {names}.")
        }
        (Some(ControlProblem::Unconfirmed), _) => {
            format!("{count} did not answer, so nobody knows whether they were switched: {names}.")
        }
        (Some(ControlProblem::Unreachable), 1) => {
            format!("1 was not reached, so it was not switched: {names}.")
        }
        (Some(ControlProblem::Unreachable), _) => {
            format!("{count} were not reached, so they were not switched: {names}.")
        }
        (Some(ControlProblem::Declined), _) => {
            format!("Nobody agreed to switch these, so nothing happened to them: {names}.")
        }
        (_, 1) => format!("It did not work for 1 of them: {names}. The list below says why."),
        _ => format!("It did not work for {count} of them: {names}. The list below says why."),
    }
}

/// The title of an alert.
pub(crate) fn some_are_open(sort: Sort, count: usize, name: &str) -> String {
    match (sort, count) {
        (Sort::Windows, 0 | 1) => format!("A window is open: {name}"),
        (Sort::Windows, _) => format!("{count} windows are open: {name}"),
        (Sort::Doors, 0 | 1) => format!("A door is open: {name}"),
        (Sort::Doors, _) => format!("{count} doors are open: {name}"),
        (_, 0 | 1) => format!("One is open: {name}"),
        _ => format!("{count} are open: {name}"),
    }
}

/// The title if nobody reaches what was open.
pub(crate) fn was_open(name: &str) -> String {
    format!("One was open, and nobody knows whether it still is: {name}")
}

/// Its text: which ones, since when, and what to do.
pub(crate) fn open_where(count: usize, names: &str, time: Since) -> String {
    match (count, time) {
        // It was closed or not reached in this moment.
        (0, _) => "Close what should not be open.".into(),
        (1, Since::For(time)) => {
            format!("Open for {time}: {names}. Close it if it should not be open.")
        }
        (1, Since::Now) => {
            format!("It has just opened: {names}. Close it if it should not be open.")
        }
        (1, Since::NotKnown) => format!("Open now: {names}. Close it if it should not be open."),
        (_, Since::For(time)) => format!(
            "Open now: {names}. The first one has been open for {time}. Close what should not be \
             open."
        ),
        _ => format!("Open now: {names}. Close what should not be open."),
    }
}

pub(crate) fn silent_title(name: &str) -> String {
    format!("Nobody knows whether all is closed: {name}")
}

pub(crate) fn silent_text(names: &str) -> String {
    match names {
        "" => silent(None),
        _ => format!(
            "EvolOS does not hear of these: {names}. Do they have power, and does the Wi-Fi reach \
             them?"
        ),
    }
}

pub(crate) fn many_silent(count: usize) -> String {
    format!("{count} groups have contacts that are not reached")
}

pub(crate) const MANY_SILENT_TEXT: &str = "Nobody knows whether these are open. Do they have power, \
                                           and does the Wi-Fi reach them?";

pub(crate) fn gone_title(name: &str) -> String {
    format!("Something is missing: {name}")
}

pub(crate) const GONE_TEXT: &str = "It does not exist any more, so nobody watches it. Select \
                                    \"Change\" at the group to take it out.";

/// The start of the automation of a group in the net.
pub(crate) const fn start(tells: Tells) -> Option<&'static str> {
    match tells {
        Tells::Never => None,
        Tells::AfterAWhile => Some("One is open for 15 minutes"),
        Tells::AtOnce => Some("One is open"),
    }
}

/// The whole automation in one sentence.
pub(crate) fn plan(tells: Tells, name: &str) -> String {
    match tells {
        Tells::Never => String::new(),
        Tells::AfterAWhile => {
            format!("EvolOS tells you once one contact of \"{name}\" is open for 15 minutes.")
        }
        Tells::AtOnce => {
            format!("EvolOS tells you as soon as one contact of \"{name}\" is open.")
        }
    }
}

/// Whoever opens a group in the net reads this about each of its members.
pub(crate) fn belongs(member: &str, name: &str) -> String {
    format!("{member} belongs to the group \"{name}\".")
}
