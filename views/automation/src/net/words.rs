//! Everything that the net says. All texts are here, whole and in one place.

use alloc::{borrow::Cow, format, string::String, vec::Vec};
use core::time::Duration;

use super::model::{Addition, Away, Days, Does, Link, Net, Node, Pause, Start, State, What};
use crate::words::long_ago;

pub(crate) const SHOW: &str = "Show the net";
pub(super) const TITLE: &str = "The net";
pub(super) const TO_LIST: &str = "Back to the list";
pub(super) const TO_WHOLE: &str = "Show the whole net";
pub(super) const SHOW_ALL: &str = "Show all";
pub(super) const CLOSER: &str = "Closer";
pub(super) const FARTHER: &str = "Farther";

pub(super) const HOW_TO_MOVE: &str = "Select something to see what starts it and what follows. Drag \
                                      the picture to move it, and turn the wheel to come closer. \
                                      On the keyboard, use the arrow keys, plus and minus.";
pub(super) const HOW_TO_WALK: &str =
    "Select something beside it to go there, or a word on a line to read more about it.";
pub(super) const NOTHING: (&str, &str) = (
    "No automations yet",
    "Go back to the list and say what a sensor is for, or make a group of your windows. What \
     EvolOS then does for you appears here.",
);
pub(super) const NO_START: &str = "Nothing starts this.";
pub(super) const NO_END: &str = "Nothing follows.";
pub(super) const NO_ROOM: &str = "Without a room";
/// How a contact of a group should be, and how it is.
pub(super) const CLOSED: &str = "closed";
pub(super) const OPEN: &str = "open";
pub(super) const YOU: &str = "You";
pub(super) const YOUR_SCREEN: &str = "On the screen of this EvolOS";
pub(super) const ITSELF: &str = "↻ The same thing again";
pub(super) const LEADS_BACK: &str = "↻ Leads back here";

const DAYS: [&str; 7] = ["Mon", "Tue", "Wed", "Thu", "Fri", "Sat", "Sun"];
const DAY: Duration = Duration::from_secs(86_400);

/// What a person sees above the starts of something.
pub(super) fn before(what: &What) -> &'static str {
    match what {
        What::Start(_) => "",
        What::Thing(_) | What::Member(_) => "What starts it",
        What::Group(_) => "What starts it, and what is in it",
        What::Task(_) | What::Person(_) => "What leads here",
    }
}

pub(super) fn after(what: &What) -> &'static str {
    match what {
        What::Start(_) | What::Thing(_) | What::Group(_) | What::Member(_) => "What follows",
        What::Task(_) | What::Person(_) => "",
    }
}

pub(super) fn name<'a>(net: &Net, node: &'a Node) -> Cow<'a, str> {
    let What::Start(start) = &node.what else {
        return (&node.name).into();
    };
    match start {
        Start::Clock { minute, .. } => time(*minute).into(),
        Start::Sunrise => match net.sunrise {
            Some(minute) => format!("Sunrise, {}", time(minute)).into(),
            None => "Sunrise".into(),
        },
        Start::Sunset => match net.sunset {
            Some(minute) => format!("Sunset, {}", time(minute)).into(),
            None => "Sunset".into(),
        },
        Start::Value { limit, .. } => limit.into(),
        Start::Event { what, .. } | Start::OfGroup { what, .. } => what.into(),
    }
}

/// The days of a clock time, or what a node belongs to.
pub(super) fn about(node: &Node) -> Cow<'_, str> {
    match &node.what {
        What::Start(Start::Clock { days, .. }) => self::days(*days).into(),
        _ => (&node.about).into(),
    }
}

pub(super) fn time(minute: u16) -> String {
    format!("{:02}:{:02}", minute / 60 % 24, minute % 60)
}

/// Such as "Mon to Fri".
fn days(days: Days) -> String {
    let on: Vec<usize> = (0..7).filter(|&day| days.0[day]).collect();
    match on[..] {
        [] => "On no day".into(),
        [_, .., _] if on.len() == 7 => "Every day".into(),
        [one] => DAYS[one].into(),
        [one, two] => format!("{} and {}", DAYS[one], DAYS[two]),
        [first, .., last] if last - first + 1 == on.len() => {
            format!("{} to {}", DAYS[first], DAYS[last])
        }
        _ => on
            .iter()
            .map(|&day| DAYS[day])
            .collect::<Vec<_>>()
            .join(", "),
    }
}

pub(super) fn does(does: &Does) -> Cow<'static, str> {
    match does {
        Does::TurnsOn => "turns on".into(),
        Does::TurnsOff => "turns off".into(),
        Does::SetsTo(value) => format!("sets to {value}").into(),
        Does::Opens => "opens".into(),
        Does::Closes => "closes".into(),
        Does::Starts => "starts".into(),
        Does::Tells => "tells".into(),
        Does::AsksFor => "asks for".into(),
        Does::TooWarm => "is too warm for".into(),
        Does::TooCold => "is too cold for".into(),
        Does::In => "in".into(),
        Does::BelongsTo => "belongs to".into(),
    }
}

fn addition(addition: &Addition) -> String {
    match addition {
        Addition::For(minutes) => format!("for {minutes} min"),
        Addition::After(minutes) => format!("after {minutes} min"),
        Addition::OnlyIf(what) => format!("only if {what}"),
        Addition::When(what) => format!("when {what}"),
    }
}

/// What is below the line. What is wrong with a connection says more than when it
/// works.
pub(super) fn below(link: &Link, clock: &Clock) -> String {
    if let Some(state) = state(&link.state, clock) {
        return state;
    }
    match (&link.addition, &link.system) {
        (Some(one), _) => addition(one),
        (None, Some(system)) => format!("in {system}"),
        (None, None) => String::new(),
    }
}

/// The time on the wall, if somebody said it.
#[derive(Clone, Copy, Default)]
pub(super) struct Clock {
    /// The steady clock of all cells.
    pub now: Duration,
    /// Since 1970, as a clock on the wall counts at the same moment.
    pub wall: Option<Duration>,
}

/// `None` if it works, because then there is nothing to say.
pub(super) fn state(state: &State, clock: &Clock) -> Option<String> {
    Some(match state {
        State::Works => return None,
        State::NotReached { since: None } => "Not reached".into(),
        State::NotReached { since: Some(since) } => match clock.at(*since) {
            Moment::Today(time) => format!("Not reached since {time}"),
            Moment::Yesterday(time) => format!("Not reached since {time} yesterday"),
            Moment::Ago(span) => format!("Not reached for {span}"),
            Moment::JustNow => "Not reached".into(),
        },
        State::Gone => "Its device was removed".into(),
        State::Incomplete => "Something in it does not exist any more".into(),
        State::Differs { should, is } | State::Wrong { should, is } => {
            format!("Should be {should}, is {is}")
        }
        State::Unsure => "Nobody knows how old this is".into(),
        State::Paused(Pause::Until(day)) => format!("Paused until {day}"),
        State::Paused(Pause::Quiet) => "Alerts are off".into(),
        State::Paused(Pause::NotBegun) => "Does not watch yet".into(),
    })
}

/// One cause, said once for all things of a system.
pub(super) fn away(away: &Away, clock: &Clock) -> String {
    let since = away.since.map_or(Moment::JustNow, |since| clock.at(since));
    match (&away.system, since) {
        (None, Moment::Today(time)) => {
            format!("EvolOS has not reached your devices since {time}.")
        }
        (None, Moment::Yesterday(time)) => {
            format!("EvolOS has not reached your devices since {time} yesterday.")
        }
        (None, Moment::Ago(span)) => format!("EvolOS has not reached your devices for {span}."),
        (None, Moment::JustNow) => "EvolOS does not reach your devices.".into(),
        (Some(name), Moment::Today(time)) => {
            format!("EvolOS has not reached {name} since {time}.")
        }
        (Some(name), Moment::Yesterday(time)) => {
            format!("EvolOS has not reached {name} since {time} yesterday.")
        }
        (Some(name), Moment::Ago(span)) => format!("EvolOS has not reached {name} for {span}."),
        (Some(name), Moment::JustNow) => format!("EvolOS does not reach {name}."),
    }
}

/// A person cannot change it in EvolOS.
pub(super) fn of_system(system: &str) -> String {
    format!("This rule is in {system}. EvolOS only shows it.")
}

/// An old value is not what is measured now.
pub(super) fn last_value(value: &str) -> String {
    format!("Last value: {value}")
}

pub(super) fn things(count: usize) -> String {
    match count {
        1 => "1 thing".into(),
        _ => format!("{count} things"),
    }
}

pub(super) fn not_reached(count: usize) -> String {
    format!("{count} not reached")
}

pub(super) fn to_check(count: usize) -> String {
    format!("{count} to check")
}

/// How many other things a start leads to.
pub(super) fn more(count: usize) -> String {
    format!("and {count} more")
}

enum Moment {
    Today(String),
    Yesterday(String),
    Ago(String),
    JustNow,
}

impl Clock {
    fn at(&self, then: Duration) -> Moment {
        let ago = self.now.saturating_sub(then);
        let Some((wall, then_there)) = self
            .wall
            .and_then(|wall| Some((wall, wall.checked_sub(ago)?)))
        else {
            return long_ago(then, self.now).map_or(Moment::JustNow, Moment::Ago);
        };
        let day = |time: Duration| time.as_secs() / DAY.as_secs();
        let minute = (then_there.as_secs() / 60 % (24 * 60)) as u16;
        match day(wall) - day(then_there) {
            0 => Moment::Today(time(minute)),
            1 => Moment::Yesterday(time(minute)),
            _ => long_ago(then, self.now).map_or(Moment::JustNow, Moment::Ago),
        }
    }
}
