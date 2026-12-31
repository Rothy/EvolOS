//! What a person wants to happen by itself, as a model writes it down. The names are the
//! words of the person. Whoever knows the things finds out which ones are meant, and the
//! person sees the whole plan before it counts.

mod later;
mod parts;
mod plain;
mod single;
mod sun;
mod tells;
mod when;

use alloc::{
    format,
    string::{String, ToString},
};
use evolos_protocol::{EVERY_DAY, PlanDoes, Side};
use serde_json::Value;

use crate::{Action, Arguments, Choice, Kind, Parameter, written};
pub use later::{is_only_once, may_be_later};
use parts::{days, is_about_the_sun, limit, minute, minute_of_end, opening, seconds, state};
pub use plain::{asks_for_answer, is_about_plans, may_be_plan, names_state, wanted_plan};
use sun::{by_sun, sun_does};

pub(crate) const MAKE_AUTOMATION: &str = "make_automation";
pub(crate) const CHANGE_AUTOMATION: &str = "change_automation";
pub(crate) const REMOVE_AUTOMATION: &str = "remove_automation";

/// Bytes in the name of a thing, also with the device that it belongs to.
const LONGEST_NAME: usize = 100;

/// The day of a single time, as people say it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum OneDay {
    /// So many days after today.
    Ahead(u8),
    /// The next one with this name. Monday is 0.
    Next(u8),
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum StartWish {
    /// As in [`evolos_protocol::PlanStart::At`].
    At {
        minute: u16,
        days: u8,
    },
    /// A single time.
    Once {
        minute: u16,
        day: OneDay,
    },
    /// Minutes from now, also a single time.
    Soon(u32),
    /// As in [`evolos_protocol::PlanStart::Sun`].
    Sun {
        sets: bool,
        after: i16,
        days: u8,
    },
    /// The same a single time.
    SunOnce {
        sets: bool,
        after: i16,
        day: OneDay,
    },
    Contact {
        name: String,
        on: bool,
    },
    /// Whether that is on or off depends on how the contact is connected.
    Opening {
        name: String,
        opens: bool,
    },
    /// In thousandths of the unit. Without a unit, nobody said which one is meant.
    Value {
        name: String,
        side: Side,
        at: i32,
        unit: &'static str,
    },
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PlanWish {
    pub start: StartWish,
    pub between: Option<(u16, u16)>,
    /// An output or a group. With [`PlanDoes::Tells`], the words that the person wants to
    /// read, or nothing.
    pub target: String,
    pub does: PlanDoes,
}

/// What is missing in a wish, or cannot be read.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum NoWish {
    /// What starts it.
    Start,
    /// Something about the sun, but not when it rises or sets.
    Sun,
    /// How the contact or the value has to be.
    State,
    Days,
    /// Days without a time of day.
    DaysWithoutTime,
    /// Something that goes only with a contact or a value.
    OnlyWithoutTime,
    /// From when to when it counts.
    Between,
    Target,
    Does,
    /// How long it stays on.
    Long,
    /// Only what goes on can go back after a while.
    OnlyOnForAWhile,
    /// A time of day is over at once.
    WhileATime,
    /// What EvolOS should tell is too long, or nobody can read it.
    Words,
}

const DOES: &[Choice] = &[
    Choice {
        value: "on",
        words: &["on", "turn on", "turns on", "an", "ein"],
    },
    Choice {
        value: "off",
        words: &["off", "turn off", "turns off", "aus"],
    },
    Choice {
        value: "change",
        words: &["change", "changes", "toggle"],
    },
    Choice {
        value: "on_for",
        words: &["on for", "turn on for"],
    },
    Choice {
        value: "while",
        words: &["while", "on while"],
    },
    Choice {
        value: "tell",
        words: &["tell", "tells", "tell me", "remind", "remind me", "notify"],
    },
];

const PLAN: &[Parameter] = &[
    Parameter {
        name: "when",
        description: "What starts it: a time such as 22:00, in 10 minutes, sunset, 30 minutes before sunrise, or the name of a contact or value",
        kind: Kind::Text,
        required: true,
    },
    Parameter {
        name: "is",
        description: "Not with a time. open, closed, on or off for a contact, above 25 or below 18.5 for a value",
        kind: Kind::Loose,
        required: false,
    },
    Parameter {
        name: "days",
        description: "Only with a time: every day, workdays, weekends, or such as Mon, Wed. For a single time today or tomorrow",
        kind: Kind::Loose,
        required: false,
    },
    Parameter {
        name: "only_from",
        description: "Not with a time. It counts only from this time of day",
        kind: Kind::Text,
        required: false,
    },
    Parameter {
        name: "only_to",
        description: "Until this time of day",
        kind: Kind::Text,
        required: false,
    },
    Parameter {
        name: "what",
        description: "The name of the output or group. With tell: the words that the user wants to read, or empty",
        kind: Kind::Text,
        required: true,
    },
    Parameter {
        name: "does",
        description: "on_for needs minutes. while: on as long as the contact or value is so. tell: only tells or reminds the user",
        kind: Kind::Choice(DOES),
        required: true,
    },
    Parameter {
        name: "minutes",
        description: "How long it stays on",
        kind: Kind::Loose,
        required: false,
    },
];

pub const AUTOMATION_ACTIONS: [Action; 3] = [
    Action {
        name: MAKE_AUTOMATION,
        description: "Proposes an automation or a reminder: something happens by itself at a \
                      time, or when something else happens. The user sees it and saves it",
        parameters: PLAN,
    },
    Action {
        name: CHANGE_AUTOMATION,
        description: "Proposes another version of the selected automation, or of the one that is \
                      not saved yet",
        parameters: PLAN,
    },
    Action {
        name: REMOVE_AUTOMATION,
        description: "Asks the user whether the selected automation should go",
        parameters: &[],
    },
];

/// What a model has to know before a question about automations. The one that changes
/// takes the same arguments, so that a small model does not read them twice.
pub fn about_automation() -> String {
    let [make, _, remove] = &AUTOMATION_ACTIONS;
    format!(
        "For automations you have these functions as well:\n{}\n{}\n{CHANGE_AUTOMATION} takes the \
         same arguments as {MAKE_AUTOMATION} and proposes another version of the selected \
         automation, or of the one that is not saved yet. Give all of them, also what stays as it is.\nUse only names that are there. \
         If something is missing, ask one short question.\n",
        make.describe(),
        remove.describe(),
    )
}

/// What a model wants to happen by itself. `None` if the answer is about something else.
pub fn plan_wish(answer: &str) -> Option<Result<PlanWish, NoWish>> {
    let written = written(answer)??;
    let is_plan = [MAKE_AUTOMATION, CHANGE_AUTOMATION].contains(&written.name.as_str());
    is_plan.then(|| read(&written.arguments))
}

fn read(all: &Arguments) -> Result<PlanWish, NoWish> {
    let when = text(all, "when", NoWish::Start)?.ok_or(NoWish::Start)?;
    let mut is = text(all, "is", NoWish::State)?;
    let on_days = text(all, "days", NoWish::Days)?;
    let from = text(all, "only_from", NoWish::Between)?;
    let to = text(all, "only_to", NoWish::Between)?;

    let soon = when.strip_prefix("in ").and_then(single::from_now);
    let time = minute(&when);
    let does = |is: &String| sun_does(&format!("{when} {is}").to_lowercase());
    let sun = match is.as_ref().and_then(does) {
        Some(sun) => {
            is = None;
            Some(sun)
        }
        None => by_sun(&when).or_else(|| sun_does(&when.to_lowercase())),
    };
    let is_time = soon.is_some() || time.is_some() || sun.is_some();
    if is_time && (is.is_some() || from.is_some() || to.is_some()) {
        return Err(NoWish::OnlyWithoutTime);
    }
    let one_day = on_days.as_deref().and_then(single::day_of_model);
    let start = if let Some(minutes) = soon {
        StartWish::Soon(minutes)
    } else if let Some((minute, day)) = time.zip(one_day) {
        StartWish::Once { minute, day }
    } else if let Some((sun, day)) = sun.zip(one_day) {
        let (sets, after) = (sun.sets, sun.after);
        StartWish::SunOnce { sets, after, day }
    } else if let Some(sun) = sun {
        let days = on_days.map_or(Some(EVERY_DAY), |text| days(&text));
        StartWish::Sun {
            sets: sun.sets,
            after: sun.after,
            days: days.ok_or(NoWish::Days)?,
        }
    } else if let Some(minute) = time {
        let days = on_days.map_or(Some(EVERY_DAY), |text| days(&text));
        StartWish::At {
            minute,
            days: days.ok_or(NoWish::Days)?,
        }
    } else if let Some(is) = is {
        // Some models fill in every argument, and this one changes nothing.
        if on_days.is_some_and(|text| days(&text) != Some(EVERY_DAY)) {
            return Err(NoWish::DaysWithoutTime);
        }
        let name = name(&when).ok_or(NoWish::Start)?;
        if let Some(on) = state(&is) {
            StartWish::Contact { name, on }
        } else if let Some(opens) = opening(&is) {
            StartWish::Opening { name, opens }
        } else {
            let (side, at, unit) = limit(&is).ok_or(NoWish::State)?;
            StartWish::Value {
                name,
                side,
                at,
                unit,
            }
        }
    } else if is_about_the_sun(&when) {
        return Err(NoWish::Sun);
    } else if when.starts_with(|letter: char| letter.is_ascii_digit()) {
        return Err(NoWish::Start);
    } else {
        return Err(NoWish::State);
    };

    let between = match (from, to) {
        (None, None) => None,
        (Some(from), Some(to)) => {
            let both = minute(&from).zip(minute_of_end(&to));
            let both = both.filter(|(from, to)| from != to);
            Some(both.ok_or(NoWish::Between)?)
        }
        _ => return Err(NoWish::Between),
    };

    let target = text(all, "what", NoWish::Target)?;
    let does = text(all, "does", NoWish::Does)?;
    let does = does.map(|does| does.to_lowercase().replace(['_', '-'], " "));
    let is_it = |one: &&Choice| {
        does.as_deref()
            .is_some_and(|does| one.words.contains(&does))
    };
    let does = DOES.iter().find(is_it);
    if does.is_some_and(|does| does.value == "tell") {
        let target = words_of_model(&target.unwrap_or_default()).ok_or(NoWish::Words)?;
        return Ok(PlanWish {
            start,
            between,
            target,
            does: PlanDoes::Tells,
        });
    }
    let target = target.and_then(|text| name(&text)).ok_or(NoWish::Target)?;
    let long = text(all, "minutes", NoWish::Long)?.filter(|text| text != "0");
    let does = match (does.ok_or(NoWish::Does)?.value, long) {
        ("on" | "on_for", Some(long)) => PlanDoes::OnFor(seconds(&long).ok_or(NoWish::Long)?),
        ("on_for", None) => return Err(NoWish::Long),
        (_, Some(_)) => return Err(NoWish::OnlyOnForAWhile),
        ("while", None) if is_time => return Err(NoWish::WhileATime),
        ("on", None) => PlanDoes::TurnsOn,
        ("off", None) => PlanDoes::TurnsOff,
        ("change", None) => PlanDoes::Turns,
        (_, None) => PlanDoes::While,
    };
    Ok(PlanWish {
        start,
        between,
        target,
        does,
    })
}

/// Models leave out an argument, or write an empty one or `null`.
fn text(all: &Arguments, name: &str, problem: NoWish) -> Result<Option<String>, NoWish> {
    let text = match all.get(name) {
        None | Some(Value::Null) => return Ok(None),
        Some(Value::String(text)) => text.trim().to_string(),
        Some(Value::Number(number)) => number.to_string(),
        Some(Value::Bool(is_on)) => if *is_on { "on" } else { "off" }.into(),
        Some(Value::Array(all)) => {
            let mut whole = String::new();
            for one in all {
                whole += one.as_str().ok_or(problem)?;
                whole.push(' ');
            }
            whole.trim().to_string()
        }
        Some(Value::Object(_)) => return Err(problem),
    };
    Ok((!text.is_empty()).then_some(text))
}

/// Can be empty. `None` if it is too long.
fn words_of_model(text: &str) -> Option<String> {
    let words = text.trim_matches(|letter: char| letter == '"' || letter.is_whitespace());
    let is_good = words.chars().count() <= tells::MOST && !words.contains(char::is_control);
    is_good.then(|| words.into())
}

fn name(text: &str) -> Option<String> {
    let name = text.trim_matches(|letter: char| letter == '"' || letter.is_whitespace());
    let is_good = !name.is_empty() && name.len() <= LONGEST_NAME;
    (is_good && !name.contains(char::is_control)).then(|| name.into())
}

#[cfg(test)]
mod tests;
