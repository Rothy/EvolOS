//! What the view says, in plain words.

use alloc::{format, string::String};
use core::time::Duration;
use evolos_protocol::{ControlProblem, ThingKind};

/// Letters of a text that others wrote.
const MOST: usize = 120;

/// Others can write characters that change the text around them.
pub(crate) fn plain(text: &str) -> String {
    let letters = text.chars().filter(|letter| !letter.is_control());
    letters.take(MOST).collect()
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

/// Nobody knows when it happened, or why.
pub(crate) fn changed(noticed: Duration, now: Duration) -> String {
    match now.saturating_sub(noticed).as_secs() {
        0..60 => "Changed, but not from here. Noticed just now".into(),
        seconds => format!("Changed, but not from here. Noticed {} ago", span(seconds)),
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

/// Sorts "Sensor 2" before "Sensor 10": each number begins with its length.
pub(crate) fn in_order(name: &str) -> String {
    let name = name.to_lowercase();
    let mut key = String::new();
    let mut rest = name.as_str();
    while let Some(start) = rest.find(|letter: char| letter.is_ascii_digit()) {
        key.push_str(&rest[..start]);
        rest = rest[start..].trim_start_matches('0');
        let end = rest.find(|letter: char| !letter.is_ascii_digit());
        let (number, after) = rest.split_at(end.unwrap_or(rest.len()));
        key.push(char::from(b'0' + number.len().min(9) as u8));
        key.push_str(number);
        rest = after;
    }
    key + rest
}
