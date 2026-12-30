//! What the view says, in plain words.

use alloc::{format, string::String};
use core::{cmp::Ordering, time::Duration};
use evolos_protocol::{ControlProblem, ThingKind};

use crate::things::{Answer, Kept};

pub(crate) const UNREADABLE: &str = "This version cannot read what Automation has saved";
pub(crate) const UPDATE: &str = "It is probably from a newer EvolOS. An update brings it back. \
                                 Until then, nothing new is saved.";
pub(crate) const UPDATE_OR_RUN_THERE: &str = "It is probably from a newer EvolOS. An update brings it back. Until then, nothing new is \
     saved. To start over, let Automation run on the active manager.";
pub(crate) const FORGET: &str = "Forget what was saved?";
pub(crate) const FORGOTTEN: &str = "Then EvolOS does not know any more what your sensors are for, and what you switched last. \
     Your devices and their own rules stay as they are.";

/// Letters of a text that others wrote.
const MOST: usize = 120;

/// Others can write characters that change the text around them.
pub(crate) fn plain(text: &str) -> impl Iterator<Item = char> {
    let letters = text.chars().filter(|letter| !letter.is_control());
    letters.take(MOST)
}

pub(crate) const fn kind_name(kind: ThingKind) -> &'static str {
    match kind {
        ThingKind::Output => "Output",
        ThingKind::Contact => "Contact",
    }
}

/// On a narrow screen, one sentence has to say both.
pub(crate) fn origin(kind: ThingKind, from: &str) -> String {
    match kind {
        ThingKind::Output => format!("Output of {from}"),
        ThingKind::Contact => format!("Contact of {from}"),
    }
}

pub(crate) const fn state_name(on: bool) -> &'static str {
    if on { "On" } else { "Off" }
}

/// Why something was not switched, and what helps.
pub(crate) const fn explain(problem: ControlProblem) -> &'static str {
    match problem {
        ControlProblem::Unknown => "This does not exist any more.",
        ControlProblem::NotAnOutput => "This can only be read, not switched.",
        ControlProblem::NotAllowed => {
            "EvolOS may not switch this. The page of the device says why."
        }
        ControlProblem::Declined => "Nobody agreed, so nothing happened.",
        ControlProblem::Unreachable => {
            "The device was not reached, so nothing happened. Is it switched on?"
        }
        ControlProblem::Unconfirmed => {
            "There was no answer, so nobody knows whether this was switched."
        }
        ControlProblem::Busy => {
            "EvolOS has too much to do, or another question is open. Try again in a moment."
        }
        ControlProblem::Passive => {
            "This EvolOS keeps a copy for its unit. Do this on the active manager."
        }
        ControlProblem::Refused => "The device refused this, or its answer made no sense.",
    }
}

/// The cell with the things ended before it could answer.
pub(crate) fn explain_lost(problem: ControlProblem, names: &str) -> String {
    match problem {
        ControlProblem::Declined => format!(
            "Automation started again. Nobody agreed to switch this, so nothing happened: {names}."
        ),
        _ => format!(
            "Automation started again before it had an answer. Nobody knows whether this was \
             switched: {names}."
        ),
    }
}

/// How long ago this was, if it is worth a word.
pub(crate) fn long_ago(then: Duration, now: Duration) -> Option<String> {
    let seconds = now.saturating_sub(then).as_secs();
    (seconds >= 60).then(|| span(seconds))
}

/// Which measurement does not fit to what is desired. Without either, `None`.
pub(crate) fn fault(one: &Kept, now: Duration) -> Option<String> {
    let old = one.measured.and_then(|then| long_ago(then, now));
    let is_on = one.reported.filter(|&on| one.desired == Some(!on))?;
    Some(match (is_on, old) {
        (false, None) => "It should be on, but it is measured off".into(),
        (true, None) => "It should be off, but it is measured on".into(),
        (false, Some(old)) => format!("It should be on. Measured off {old} ago"),
        (true, Some(old)) => format!("It should be off. Measured on {old} ago"),
    })
}

/// Nobody knows when it changed, or why. If the measurement is old, that says more
/// than when the change was noticed.
pub(crate) fn age(one: &Kept, now: Duration) -> Option<String> {
    let old = one.measured.and_then(|then| long_ago(then, now));
    let noticed = one.changed_elsewhere.map(|then| long_ago(then, now));
    Some(match (noticed, old) {
        (None, old) => format!("Measured {} ago", old?),
        (Some(_), Some(old)) => format!("Changed elsewhere. Measured {old} ago"),
        (Some(None), None) => "Changed, but not from here. Noticed just now".into(),
        (Some(Some(then)), None) => format!("Changed, but not from here. Noticed {then} ago"),
    })
}

/// What a wish did, without the right to see the state after that. Returns whether
/// it did what was wanted.
pub(crate) fn answered(answer: Answer, now: Duration) -> (String, bool) {
    let old = long_ago(answer.at, now);
    let text = match (answer.wanted, answer.measured, old) {
        (true, true, None) => "Measured on just now. \"Observe\" is off".into(),
        (false, false, None) => "Measured off just now. \"Observe\" is off".into(),
        (true, true, Some(old)) => format!("Measured on {old} ago. \"Observe\" is off"),
        (false, false, Some(old)) => format!("Measured off {old} ago. \"Observe\" is off"),
        (true, false, None) => "It should be on. Measured off just now".into(),
        (false, true, None) => "It should be off. Measured on just now".into(),
        (true, false, Some(old)) => format!("It should be on. Measured off {old} ago"),
        (false, true, Some(old)) => format!("It should be off. Measured on {old} ago"),
    };
    (text, answer.wanted == answer.measured)
}

/// Things with the same name can be of different devices.
pub(crate) fn full_name(one: &Kept) -> String {
    match (one.name(), one.from()) {
        (name, "") => name.into(),
        (name, from) => format!("{name} of {from}"),
    }
}

fn span(seconds: u64) -> String {
    let (number, unit) = match seconds {
        0..3600 => (seconds / 60, "minute"),
        3600..86_400 => (seconds / 3600, "hour"),
        _ => (seconds / 86_400, "day"),
    };
    let ending = if number == 1 { "" } else { "s" };
    format!("{number} {unit}{ending}")
}

pub(crate) fn small(text: &str) -> impl Iterator<Item = char> {
    text.chars().flat_map(char::to_lowercase)
}

/// Whether these small letters are in a text with letters of any size.
pub(crate) fn has_letters(text: &str, word: &str) -> bool {
    text.char_indices().any(|(place, _)| {
        let mut letters = small(&text[place..]);
        word.chars().all(|letter| letters.next() == Some(letter))
    })
}

/// Equal if only the size of the letters is different.
pub(crate) fn same_letters(one: &str, two: &str) -> Ordering {
    if one == two {
        Ordering::Equal
    } else {
        small(one).cmp(small(two))
    }
}

/// Sorts "Sensor 2" before "Sensor 10", without a text for each comparison.
pub(crate) fn in_order(one: &str, two: &str) -> Ordering {
    if one == two {
        return Ordering::Equal;
    }
    let (mut one, mut two) = (one, two);
    loop {
        let order = match (Piece::next(&mut one), Piece::next(&mut two)) {
            (Some(one), Some(two)) => one.compare(&two),
            (one, two) => return one.is_some().cmp(&two.is_some()),
        };
        if order.is_ne() {
            return order;
        }
    }
}

enum Piece<'a> {
    Letter(char),
    /// Without zeros in front.
    Number(&'a str),
}

impl<'a> Piece<'a> {
    fn next(rest: &mut &'a str) -> Option<Piece<'a>> {
        let first = rest.chars().next()?;
        if !first.is_ascii_digit() {
            *rest = &rest[first.len_utf8()..];
            return Some(Piece::Letter(first));
        }
        let end = rest.find(|letter: char| !letter.is_ascii_digit());
        let (number, after) = rest.split_at(end.unwrap_or(rest.len()));
        *rest = after;
        Some(Piece::Number(number.trim_start_matches('0')))
    }

    fn compare(&self, other: &Piece) -> Ordering {
        match (self, other) {
            (Piece::Letter(one), Piece::Letter(two)) => one.to_lowercase().cmp(two.to_lowercase()),
            (Piece::Number(one), Piece::Number(two)) => (one.len(), one).cmp(&(two.len(), two)),
            (Piece::Letter(one), Piece::Number(_)) => one.cmp(&'0'),
            (Piece::Number(_), Piece::Letter(two)) => '0'.cmp(two),
        }
    }
}
