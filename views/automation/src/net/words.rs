//! Everything that the net says. All texts are here, whole and in one place. What stands in
//! braces is filled in, or can be tapped: see [`super::sentence`].

use alloc::{format, string::String, vec::Vec};
use core::time::Duration;
use evolos_protocol::{ControlProblem, EVERY_DAY, PlanDoes, PlanState, Tells, WEEKEND, WORKDAYS};

use super::{kind::Kind, model::State};
use crate::words::{explain, long_ago};

pub(crate) const THINGS: &str = "Things";
pub(crate) const TO_NET: &str = "Back to the net";
pub(super) const DEVICES: &str = "Devices in this net";
pub(super) const EVERYTHING: &str = "Everything";
pub(super) const SEVERAL: &str = "Several rooms";
pub(super) const NO_ROOM: &str = "Without a room";
/// At a place in the net of what a person has not chosen yet.
pub(super) const NOT_CHOSEN: &str = "...";
pub(super) const YOU: &str = "You";
/// In a sentence for a model.
pub(super) const TELLS: &str = "tells you";
/// Among what an automation can do.
pub(super) const TELL_ME: &str = "Tell me";
pub(super) const TELL_ME_WHERE: &str = "EvolOS shows it above every view";
pub(super) const YOUR_WORDS: &str = "What should EvolOS say?";
/// What it says if somebody only wants to be reminded.
pub(super) const REMINDER: &str = "This is your reminder";

pub(super) const NEW: &str = "New automation";
pub(super) const CHANGE: &str = "Change";
pub(super) const TRY: &str = "Try it now";
pub(super) const STOP: &str = "Stop";
pub(super) const RUN: &str = "Let it run";
pub(super) const REMOVE: &str = "Remove";
pub(super) const KEEP: &str = "Keep it";
pub(super) const REMOVE_IT: &str = "Remove this automation?";
pub(super) const SHOW_DEVICE: &str = "Show devices";
pub(super) const SHOW_THING: &str = "Show it in Things";
pub(super) const SHOW: &str = "Show";

pub(super) const NOTHING: &str = "Nothing happens by itself yet. Make your first automation, or \
                                  select a room and begin with something in it.";
pub(super) const NOTHING_IN_NET: &str = "Nothing in this net can be switched or measured yet. Select \
                                         \"Devices in this net\" to see what is in it.";
pub(super) const NOTHING_HERE: &str = "Nothing happens by itself here.";
pub(super) const FULL: &str =
    "There are 200 automations, and there is no room for another one. Remove one first.";
pub(super) const NOT_NOW: &str = "Automations cannot be saved now.";

pub(super) const SAVE: &str = "Save";
pub(super) const CANCEL: &str = "Cancel";
pub(super) const SAVING: &str = "Saving";
pub(super) const TRYING: &str = "EvolOS tries it now.";
pub(super) const NOT_SAVED: &str = "EvolOS could not save this. Select \"Save\" once more.";
pub(super) const NOT_CHANGED: &str = "EvolOS could not save this. Select it once more.";
pub(super) const NOT_REMOVED: &str = "EvolOS could not remove this. Select \"Remove\" once more.";
pub(super) const CHANGED_ELSEWHERE: &str = "Somebody else has just changed this automation. \
                                            Select \"Save\" to put yours in its place.";
pub(super) const REMOVED_ELSEWHERE: &str =
    "Somebody else has just removed this automation. Select \"Save\" to make it again.";
pub(super) const NOT_SAVED_YET: &str =
    "You have not saved this one yet. Save or cancel it before you begin another one.";
/// What is true for each automation, said once near the button that saves it.
pub(super) const WHILE_ON: &str = "It works while EvolOS runs.";
/// The same for a single time, also below the one that is saved.
pub(super) const ONCE_ON: &str = "EvolOS has to be running then. Afterwards, this goes by itself.";
/// The same for a single time that tells something.
pub(super) const TELLS_ONCE: &str =
    "If EvolOS is off then, it tells you later. Once you have seen it, this goes by itself.";
pub(super) const WHILE_ON_SLOW: &str =
    "It works while EvolOS runs. After a contact or a value changes, it can take a minute.";
pub(super) const TOO_LONG: &str = "Write a time of at most 24 hours.";
pub(super) const NO_NUMBER: &str = "Write a number.";

pub(super) const NOT_WHOLE: &str = "Something is still missing in this sentence.";
pub(super) const NO_WORDS: &str = "Write what EvolOS should say.";
pub(super) const NO_DAY: &str = "Choose at least one day.";
pub(super) const IS_OVER: &str = "This time is over. Choose another one.";
pub(super) const SAME_TIME: &str = "Both times are the same. Choose another one.";
pub(super) const SENSELESS: &str = "This does not fit together. Choose something else.";

/// The choices of a part.
pub(super) const WHAT_DOES: &str = "What should happen?";
pub(super) const HOW_LONG: &str = "For how many minutes?";
pub(super) const A_TIME: &str = "A time";
pub(super) const A_CONTACT: &str = "A contact";
pub(super) const A_VALUE: &str = "A value";
pub(super) const OTHER_START: &str = "Start it with something else";
pub(super) const DONE: &str = "Done";
pub(super) const ANY_TIME: &str = "At any time";
pub(super) const FROM: &str = "From";
pub(super) const TO: &str = "To";
pub(super) const ABOVE: &str = "Above";
pub(super) const BELOW: &str = "Below";
pub(super) const SEARCH: &str = "Search by name, room or device";
pub(super) const NO_CONTACTS: &str = "There is no contact in this net.";
pub(super) const NO_VALUES: &str = "Nothing in this net measures a value.";
pub(super) const NO_OUTPUTS: &str = "There is no output in this net.";
pub(super) const NOTHING_FITS: &str = "Nothing fits. Change the search.";
pub(super) const GROUPS: &str = "Groups";
/// Why an output cannot be chosen.
pub(super) const MAY_HARM: &str = "Nobody said that this can do no harm";
pub(super) const MAY_NOT: &str = "EvolOS may not switch this";
pub(super) const GROUP_MAY_HARM: &str = "Part of it may not switch by itself";
pub(super) const ONLY_HARMLESS: &str = "Only what can do no harm switches by itself. You say that \
                                        on the page of a device.";

pub(super) const DAYS: [&str; 7] = ["Mon", "Tue", "Wed", "Thu", "Fri", "Sat", "Sun"];
const LONG_DAYS: [&str; 7] = [
    "Monday",
    "Tuesday",
    "Wednesday",
    "Thursday",
    "Friday",
    "Saturday",
    "Sunday",
];
pub(super) const ALL_DAYS: &str = "Every day";
pub(super) const WORKING_DAYS: &str = "Monday to Friday";
pub(super) const ONLY_ONCE: &str = "Only once";
pub(super) const TIME_OF_DAY: &str = "Time of day";
pub(super) const SUNRISE: &str = "Sunrise";
pub(super) const SUNSET: &str = "Sunset";
pub(super) const NO_PLACE: &str =
    "EvolOS does not know where you are. Choose your time zone in Setup.";
const MONTHS: [&str; 12] = [
    "January",
    "February",
    "March",
    "April",
    "May",
    "June",
    "July",
    "August",
    "September",
    "October",
    "November",
    "December",
];

pub(super) const LENGTHS: [(u32, &str); 8] = [
    (60, "1 minute"),
    (2 * 60, "2 minutes"),
    (5 * 60, "5 minutes"),
    (10 * 60, "10 minutes"),
    (15 * 60, "15 minutes"),
    (30 * 60, "30 minutes"),
    (3600, "1 hour"),
    (2 * 3600, "2 hours"),
];

/// The first part of a sentence that a person has not chosen yet.
pub(super) const CHOOSE_START: &str = "Choose what starts it";
pub(super) const CHOOSE_TARGET: &str = "choose something";
pub(super) const CHOOSE_WORDS: &str = "your words";

/// How the sentence of an automation begins.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Begins {
    Nothing,
    Time,
    /// A single time.
    Once,
    /// Sunrise or sunset, or some time before or after it.
    Sun,
    GoesOn,
    GoesOff,
    /// A contact at a window or a door.
    Opens,
    Closes,
    Above,
    Below,
}

/// A whole sentence for each combination, so that each can be translated. EvolOS is the one
/// who acts, so that each name fits, also "Garden lights".
pub(super) const fn sentence(begins: Begins, does: PlanDoes) -> &'static str {
    use PlanDoes::{OnFor, Tells, Turns, TurnsOff, TurnsOn, While};
    match (begins, does) {
        (Begins::Nothing, TurnsOn) => "{start}, then EvolOS turns {target} {does|on}.",
        (Begins::Nothing, TurnsOff) => "{start}, then EvolOS turns {target} {does|off}.",
        (Begins::Nothing, Turns) => "{start}, then EvolOS turns {target} {does|on or off}.",
        (Begins::Nothing, OnFor(_)) => "{start}, then EvolOS turns {target} {does|on} for {for}.",
        (Begins::Nothing, While) => {
            "{start}, and EvolOS keeps {target} {does|on as long as it lasts}."
        }
        (Begins::Time, TurnsOn) => "{days} at {time}, EvolOS turns {target} {does|on}.",
        (Begins::Time, TurnsOff) => "{days} at {time}, EvolOS turns {target} {does|off}.",
        (Begins::Time, Turns) => "{days} at {time}, EvolOS turns {target} {does|on or off}.",
        (Begins::Time, OnFor(_)) => "{days} at {time}, EvolOS turns {target} {does|on} for {for}.",
        (Begins::Time, While) => {
            "{days} at {time}, EvolOS keeps {target} {does|on as long as it lasts}."
        }
        (Begins::Once, TurnsOn) => "{day} at {time}, EvolOS turns {target} {does|on}.",
        (Begins::Once, TurnsOff) => "{day} at {time}, EvolOS turns {target} {does|off}.",
        (Begins::Once, Turns) => "{day} at {time}, EvolOS turns {target} {does|on or off}.",
        (Begins::Once, OnFor(_)) => "{day} at {time}, EvolOS turns {target} {does|on} for {for}.",
        (Begins::Once, While) => {
            "{day} at {time}, EvolOS keeps {target} {does|on as long as it lasts}."
        }
        (Begins::Sun, TurnsOn) => "{days} {sun}, EvolOS turns {target} {does|on}.",
        (Begins::Sun, TurnsOff) => "{days} {sun}, EvolOS turns {target} {does|off}.",
        (Begins::Sun, Turns) => "{days} {sun}, EvolOS turns {target} {does|on or off}.",
        (Begins::Sun, OnFor(_)) => "{days} {sun}, EvolOS turns {target} {does|on} for {for}.",
        (Begins::Sun, While) => {
            "{days} {sun}, EvolOS keeps {target} {does|on as long as it lasts}."
        }
        (Begins::GoesOn, TurnsOn) => "When {start} {on|goes on}, EvolOS turns {target} {does|on}.",
        (Begins::GoesOn, TurnsOff) => {
            "When {start} {on|goes on}, EvolOS turns {target} {does|off}."
        }
        (Begins::GoesOn, Turns) => {
            "When {start} {on|goes on}, EvolOS turns {target} {does|on or off}."
        }
        (Begins::GoesOn, OnFor(_)) => {
            "When {start} {on|goes on}, EvolOS turns {target} {does|on} for {for}."
        }
        (Begins::GoesOn, While) => "While {start} {on|is on}, EvolOS keeps {target} {does|on}.",
        (Begins::GoesOff, TurnsOn) => {
            "When {start} {on|goes off}, EvolOS turns {target} {does|on}."
        }
        (Begins::GoesOff, TurnsOff) => {
            "When {start} {on|goes off}, EvolOS turns {target} {does|off}."
        }
        (Begins::GoesOff, Turns) => {
            "When {start} {on|goes off}, EvolOS turns {target} {does|on or off}."
        }
        (Begins::GoesOff, OnFor(_)) => {
            "When {start} {on|goes off}, EvolOS turns {target} {does|on} for {for}."
        }
        (Begins::GoesOff, While) => "While {start} {on|is off}, EvolOS keeps {target} {does|on}.",
        (Begins::Opens, TurnsOn) => "When {start} {on|opens}, EvolOS turns {target} {does|on}.",
        (Begins::Opens, TurnsOff) => "When {start} {on|opens}, EvolOS turns {target} {does|off}.",
        (Begins::Opens, Turns) => {
            "When {start} {on|opens}, EvolOS turns {target} {does|on or off}."
        }
        (Begins::Opens, OnFor(_)) => {
            "When {start} {on|opens}, EvolOS turns {target} {does|on} for {for}."
        }
        (Begins::Opens, While) => "While {start} {on|is open}, EvolOS keeps {target} {does|on}.",
        (Begins::Closes, TurnsOn) => "When {start} {on|closes}, EvolOS turns {target} {does|on}.",
        (Begins::Closes, TurnsOff) => "When {start} {on|closes}, EvolOS turns {target} {does|off}.",
        (Begins::Closes, Turns) => {
            "When {start} {on|closes}, EvolOS turns {target} {does|on or off}."
        }
        (Begins::Closes, OnFor(_)) => {
            "When {start} {on|closes}, EvolOS turns {target} {does|on} for {for}."
        }
        (Begins::Closes, While) => "While {start} {on|is closed}, EvolOS keeps {target} {does|on}.",
        (Begins::Above, TurnsOn) => {
            "When {start} {limit|rises above} {value}, EvolOS turns {target} {does|on}."
        }
        (Begins::Above, TurnsOff) => {
            "When {start} {limit|rises above} {value}, EvolOS turns {target} {does|off}."
        }
        (Begins::Above, Turns) => {
            "When {start} {limit|rises above} {value}, EvolOS turns {target} {does|on or off}."
        }
        (Begins::Above, OnFor(_)) => {
            "When {start} {limit|rises above} {value}, EvolOS turns {target} {does|on} for {for}."
        }
        (Begins::Above, While) => {
            "While {start} {limit|is above} {value}, EvolOS keeps {target} {does|on}."
        }
        (Begins::Below, TurnsOn) => {
            "When {start} {limit|falls below} {value}, EvolOS turns {target} {does|on}."
        }
        (Begins::Below, TurnsOff) => {
            "When {start} {limit|falls below} {value}, EvolOS turns {target} {does|off}."
        }
        (Begins::Below, Turns) => {
            "When {start} {limit|falls below} {value}, EvolOS turns {target} {does|on or off}."
        }
        (Begins::Below, OnFor(_)) => {
            "When {start} {limit|falls below} {value}, EvolOS turns {target} {does|on} for {for}."
        }
        (Begins::Below, While) => {
            "While {start} {limit|is below} {value}, EvolOS keeps {target} {does|on}."
        }
        (Begins::Nothing, Tells) => "{start}, then EvolOS tells {you|you}.",
        (Begins::Time, Tells) => "{days} at {time}, EvolOS tells {you|you} \"{words}\".",
        (Begins::Once, Tells) => "{day} at {time}, EvolOS tells {you|you} \"{words}\".",
        (Begins::Sun, Tells) => "{days} {sun}, EvolOS tells {you|you} \"{words}\".",
        (Begins::GoesOn, Tells) => "When {start} {on|goes on}, EvolOS tells {you|you}.",
        (Begins::GoesOff, Tells) => "When {start} {on|goes off}, EvolOS tells {you|you}.",
        (Begins::Opens, Tells) => "When {start} {on|opens}, EvolOS tells {you|you}.",
        (Begins::Closes, Tells) => "When {start} {on|closes}, EvolOS tells {you|you}.",
        (Begins::Above, Tells) => {
            "When {start} {limit|rises above} {value}, EvolOS tells {you|you}."
        }
        (Begins::Below, Tells) => {
            "When {start} {limit|falls below} {value}, EvolOS tells {you|you}."
        }
    }
}

/// After a sentence that tells what happened. A person can add their own words.
pub(super) const SAYS: &str = "EvolOS says \"{words}\".";
pub(super) const SAYS_WHAT: &str = "{words|EvolOS says what happened.}";
/// The last sentence.
pub(super) const ONLY_FROM: &str = "EvolOS does this only from {from} to {to}.";
pub(super) const ALWAYS: &str = "{between|EvolOS does this at any time of day.}";

/// What can happen, in the order of the choices.
pub(super) const fn choice_of(does: PlanDoes) -> &'static str {
    match does {
        PlanDoes::TurnsOn => "Turn it on",
        PlanDoes::TurnsOff => "Turn it off",
        PlanDoes::Turns => "Turn it on if it was off, and off if it was on",
        PlanDoes::OnFor(_) => "Turn it on for some time, then off again",
        PlanDoes::While => "Keep it on as long as the start lasts",
        PlanDoes::Tells => TELL_ME,
    }
}

pub(super) const fn begins(begins: Begins) -> &'static str {
    match begins {
        Begins::GoesOn => "goes on",
        Begins::GoesOff => "goes off",
        Begins::Opens => "opens",
        Begins::Closes => "closes",
        _ => "",
    }
}

pub(super) fn does(does: PlanDoes) -> String {
    match does {
        PlanDoes::TurnsOn => "turns on".into(),
        PlanDoes::TurnsOff => "turns off".into(),
        PlanDoes::Turns => "turns on or off".into(),
        PlanDoes::OnFor(seconds) => format!("on for {}", span(seconds)),
        PlanDoes::While => "on as long as it lasts".into(),
        PlanDoes::Tells => TELLS.into(),
    }
}

/// What has started something, once it was so. `None` with a time.
pub(super) fn happened(begins: Begins, name: Option<&str>, value: &str) -> Option<String> {
    let name = name?;
    Some(match begins {
        Begins::Nothing | Begins::Time | Begins::Once | Begins::Sun => return None,
        Begins::GoesOn => format!("{name} went on"),
        Begins::GoesOff => format!("{name} went off"),
        Begins::Opens => format!("{name} opened"),
        Begins::Closes => format!("{name} closed"),
        Begins::Above => capital(&format!("{name} rose above {value}")),
        Begins::Below => capital(&format!("{name} fell below {value}")),
    })
}

/// Below the own words of a person: why they read them, and since when.
pub(super) fn because(happened: &str, when: &str) -> String {
    format!("{happened}. {when}")
}

pub(super) const WAS_TRIED: &str = "You tried it. This is how EvolOS tells you.";

/// In an alert.
pub(super) fn told_at(at: Duration, clock: &Clock) -> String {
    match clock.at(at) {
        Moment::Today(time) => format!("Today at {time}."),
        Moment::Yesterday(time) => format!("Yesterday at {time}."),
        Moment::Ago(span) => format!("{span} ago."),
        Moment::JustNow => "Just now.".into(),
    }
}

/// The same for a time at which EvolOS was off.
pub(super) fn was_for(day: u32, minute: u16, today: Option<u32>) -> String {
    let (day, time) = (self::day(day, today), time(minute));
    format!("This was for {day} at {time}.")
}

/// On a line to a type of effects, where nobody sees which one is meant.
pub(super) fn does_there(target: &str, does: &str) -> String {
    format!("{}: {does}", capital(target))
}

pub(super) const fn watches(tells: Tells) -> &'static str {
    match tells {
        Tells::AfterAWhile => "open for 15 minutes",
        Tells::AtOnce => "open",
        Tells::Never => "",
    }
}

pub(super) const fn kind(kind: Kind) -> &'static str {
    match kind {
        Kind::Times => "Times",
        Kind::Contacts => "Contacts",
        Kind::Values => "Values",
        Kind::Light => "Light",
        Kind::Heat => "Heat",
        Kind::Blinds => "Blinds",
        Kind::Water => "Water",
        Kind::Other => "Other",
        Kind::You => "Tells you",
    }
}

pub(super) fn time(minute: u16) -> String {
    format!("{:02}:{:02}", minute / 60 % 24, minute % 60)
}

fn on_days(days: u8) -> Vec<usize> {
    (0..7).filter(|day| days >> day & 1 == 1).collect()
}

/// Below a time.
pub(super) fn days(days: u8) -> String {
    match days {
        EVERY_DAY => return "every day".into(),
        WORKDAYS => return WORKING_DAYS.into(),
        WEEKEND => return "Saturday and Sunday".into(),
        _ => {}
    }
    match on_days(days)[..] {
        [] => "on no day".into(),
        [one] => LONG_DAYS[one].into(),
        ref more => {
            let names: Vec<&str> = more.iter().map(|&day| DAYS[day]).collect();
            names.join(", ")
        }
    }
}

/// At the beginning of a sentence.
pub(super) fn days_in_sentence(days: u8) -> String {
    match days {
        EVERY_DAY => return "Every day".into(),
        WORKDAYS => return "From Monday to Friday".into(),
        _ => {}
    }
    let names: Vec<&str> = on_days(days).iter().map(|&day| LONG_DAYS[day]).collect();
    match names[..] {
        [] => "Choose a day, and".into(),
        [one] => format!("On {one}"),
        [ref more @ .., last] => format!("On {} and {last}", more.join(", ")),
    }
}

/// Such as "Monday, 4 January". A single time is never far away, so nobody needs the year.
fn date(day: u32) -> String {
    let (month, day_of_month) = month_and_day(day);
    let name = LONG_DAYS[weekday(day.into())];
    format!("{name}, {day_of_month} {}", MONTHS[month])
}

/// January is 0. Counted in years from 1 March on, so the day that some years have more is
/// the last one.
fn month_and_day(day: u32) -> (usize, u32) {
    // 1 March of the year 0 was so many days before 1970.
    let day = day + 719_468;
    let of_era = day % 146_097;
    let year = (of_era - of_era / 1460 + of_era / 36_524 - of_era / 146_096) / 365;
    let of_year = of_era - (365 * year + year / 4 - year / 100);
    let month = (5 * of_year + 2) / 153;
    let day_of_month = of_year - (153 * month + 2) / 5 + 1;
    (((month + 2) % 12) as usize, day_of_month)
}

/// Below a single time.
pub(super) fn day(day: u32, today: Option<u32>) -> String {
    match today.map(|today| i64::from(day) - i64::from(today)) {
        Some(0) => "today".into(),
        Some(1) => "tomorrow".into(),
        Some(-1) => "yesterday".into(),
        _ => date(day),
    }
}

/// At the beginning of a sentence. "On Monday" could also be each Monday.
pub(super) fn day_in_sentence(day: u32, today: Option<u32>) -> String {
    match today.map(|today| i64::from(day) - i64::from(today)) {
        Some(0) => "Only today".into(),
        Some(1) => "Only tomorrow".into(),
        Some(-1) => "Only yesterday".into(),
        _ => format!("Only on {}", date(day)),
    }
}

/// In a sentence, `after` is in minutes and can be negative.
pub(super) fn by_sun(sets: bool, after: i16) -> String {
    let long = span(u32::from(after.unsigned_abs()) * 60);
    match (sets, after) {
        (true, 0) => "at sunset".into(),
        (false, 0) => "at sunrise".into(),
        (true, ..0) => format!("{long} before sunset"),
        (false, ..0) => format!("{long} before sunrise"),
        (true, _) => format!("{long} after sunset"),
        (false, _) => format!("{long} after sunrise"),
    }
}

/// In the net, with the time of today if somebody knows it.
pub(super) fn sun_today(sets: bool, after: i16, minute: Option<u16>) -> String {
    let what = match (sets, after) {
        (true, 0) => SUNSET,
        (false, 0) => SUNRISE,
        (true, ..0) => "Before sunset",
        (false, ..0) => "Before sunrise",
        (true, _) => "After sunset",
        (false, _) => "After sunrise",
    };
    match minute {
        Some(minute) => format!("{what}, {}", time(minute)),
        None => what.into(),
    }
}

/// Below the choice of it.
pub(super) fn today_at(minute: u16) -> String {
    format!("Today, that is at {}.", time(minute))
}

pub(super) fn span(seconds: u32) -> String {
    match seconds {
        1 => "1 second".into(),
        60 => "1 minute".into(),
        3600 => "1 hour".into(),
        _ if seconds.is_multiple_of(3600) => format!("{} hours", seconds / 3600),
        _ if seconds.is_multiple_of(60) => format!("{} minutes", seconds / 60),
        _ => format!("{seconds} seconds"),
    }
}

pub(super) fn above(value: &str) -> String {
    format!("Above {value}")
}

pub(super) fn below(value: &str) -> String {
    format!("Below {value}")
}

/// A measured value in the middle of a sentence.
pub(super) fn the_value(what: &str, from: &str) -> String {
    match from {
        "" => format!("the {what}"),
        _ => format!("the {what} of {from}"),
    }
}

/// How it goes with something that EvolOS only watches.
pub(super) fn it(state: &str) -> String {
    format!("How it is now: {state}.")
}

/// The name of a node stands alone. "eBike" and "iPad" stay as somebody wrote them.
pub(super) fn capital(name: &str) -> String {
    let first = name.split(' ').next().unwrap_or_default();
    let mut letters = name.chars();
    match letters.next() {
        Some(letter) if !first.chars().any(char::is_uppercase) => {
            letter.to_uppercase().chain(letters).collect()
        }
        _ => name.into(),
    }
}

/// Below the field for a limit.
pub(super) fn now(value: &str) -> String {
    format!("Now it is {value}.")
}

/// Something that has no automation yet.
pub(super) fn unused(name: &str) -> String {
    format!(
        "Nothing happens by itself with this yet: {}.",
        capital(name)
    )
}

pub(super) const UNUSED: &str = "nothing yet";

/// A type or a room with several entries.
pub(super) fn more_rooms(count: usize) -> String {
    match count {
        1 => "1 more room".into(),
        _ => format!("{count} more rooms"),
    }
}

/// The state of a room. A name can also be a plural, such as "Garden lights".
pub(super) const NOTHING_ON: &str = "Nothing is on";
pub(super) const ALL_CLOSED: &str = "All is closed";

pub(super) fn is_on(name: &str) -> String {
    format!("On: {}", capital(name))
}

pub(super) fn are_on(count: usize) -> String {
    format!("{count} things are on")
}

pub(super) fn is_open(name: &str) -> String {
    format!("Open: {}", capital(name))
}

pub(super) fn are_open(count: usize) -> String {
    format!("{count} are open")
}

pub(super) fn not_known(count: usize) -> String {
    format!("{count} not reached")
}

/// A sentence that waits below several others.
pub(super) fn several(count: usize, name: &str) -> String {
    format!("{count} automations with this: {}", capital(name))
}

pub(super) fn stopped(sentence: &str) -> String {
    format!("Stopped: {sentence}")
}

/// Everything about nets.
pub(super) const NEW_NET: &str = "New net";
pub(super) const NAME: &str = "Name";
pub(super) const WHAT_COMES_IN: &str = "What comes in by itself?";
pub(super) const ALL_JOINS: &str = "Everything";
pub(super) const TAGGED_JOINS: &str = "What has a tag";
pub(super) const NONE_JOINS: &str = "Only what I choose";
pub(super) const NO_TAGS: &str = "Your devices have no tags yet. Give them some in the list of your devices, such as \"Room: \
     Kitchen\".";
pub(super) const CHOOSE_TAG: &str = "Choose a tag, or something else.";
pub(super) const TOO_MANY_TAGS: &str = "A net has room for 16 tags.";
pub(super) const THE_DEVICES: &str = "Your devices";
pub(super) const NO_DEVICES: &str = "There are no devices yet.";
pub(super) const BY_ITSELF: &str = "Comes in by itself";
pub(super) const BY_HAND: &str = "You put it in";
pub(super) const NOT_IN: &str = "Not in this net";
pub(super) const LEFT_OUT: &str = "You left it out";
pub(super) const LATER: &str = "A device that you connect later comes in by itself, too.";
pub(super) const REMOVE_NET: &str = "Remove net";
pub(super) const NET_NOT_SAVED: &str = "EvolOS could not save the net. Select \"Save\" once more.";
pub(super) const NET_NOT_REMOVED: &str =
    "EvolOS could not remove the net. Select \"Remove net\" once more.";
pub(super) const NET_CHANGED_ELSEWHERE: &str =
    "Somebody else has just changed this net. Select \"Save\" to put yours in its place.";
pub(super) const NET_REMOVED_ELSEWHERE: &str =
    "Somebody else has just removed this net. Select \"Save\" to make it again.";
pub(super) const NO_MORE_NETS: &str = "There are 16 nets, and there is no room for another one.";
pub(super) const NETS_NOT_NOW: &str = "Nets cannot be saved now.";

pub(super) fn remove_net(name: &str) -> String {
    format!("Remove the net \"{name}\"?")
}

/// How much goes with a net. Its devices stay.
pub(super) fn goes_with_net(plans: usize) -> String {
    match plans {
        0 => "It has no automations. Your devices stay as they are.".into(),
        1 => "Its automation goes with it. Your devices stay as they are.".into(),
        _ => format!("Its {plans} automations go with it. Your devices stay as they are."),
    }
}

pub(super) fn net_with_number(number: usize) -> String {
    format!("Net {number}")
}

/// What needs a person, on one line.
pub(super) const ASKS: &str = "EvolOS wants to know what a sensor is for.";
pub(super) const ASKS_GROUP: &str = "EvolOS wants to know when to tell you about a group.";
pub(super) const GROUP_NOT_SAVED: &str = "What you did with a group is not saved.";
pub(super) const UNREADABLE: &str = "This version cannot read what Automation has saved.";
pub(super) const MISSING: &str =
    "Your devices have not answered yet, so nothing can be switched now.";
pub(super) const PASSIVE: &str =
    "This EvolOS only keeps a copy. Your automations run on the active manager.";
pub(super) const APART: &str = "Automation and your devices are not on the same EvolOS.";
pub(super) const UNANSWERED: &str = "Automation started again before it had answered you.";
pub(super) const IGNORED: &str = "There is more in this net than EvolOS can show.";

pub(super) fn and_more(text: &str, more: usize) -> String {
    match more {
        0 => text.into(),
        1 => format!("{text} There is 1 more message."),
        _ => format!("{text} There are {more} more messages."),
    }
}

pub(super) fn alert(title: &str) -> String {
    format!("{title}.")
}

/// The time on the wall, if somebody said it.
#[derive(Clone, Copy, Default)]
pub(super) struct Clock {
    /// The steady clock of all cells.
    pub now: Duration,
    /// Since 1970, as a clock on the wall counts at the same moment.
    pub wall: Option<Duration>,
}

/// In red below something, so short. `None` if there is nothing to say.
pub(super) fn state(state: &State, clock: &Clock) -> Option<String> {
    Some(match state {
        State::Works | State::Plan(PlanState::Ready | PlanState::Running | PlanState::OnDevice) => {
            return None;
        }
        State::Plan(PlanState::Stopped) => "stopped".into(),
        State::Plan(PlanState::NotTaken) => "its device has not changed yet".into(),
        State::Plan(PlanState::NoTime) => "the time is not known".into(),
        State::Plan(PlanState::StartGone | PlanState::TargetGone) | State::Gone => {
            "does not exist any more".into()
        }
        State::Plan(PlanState::StartAway | PlanState::TargetAway) => "not reached".into(),
        State::Plan(PlanState::NotInNet) => "not in this net any more".into(),
        State::Plan(PlanState::MayHarm) => "may do harm".into(),
        State::Plan(PlanState::NotAllowed) => "EvolOS may not switch this".into(),
        State::Plan(PlanState::Missed) => "its time is over".into(),
        State::Failed(_) => "did not work last time".into(),
        State::NotReached { since } => match clock.at(*since) {
            Moment::Today(time) => format!("not reached since {time}"),
            Moment::Yesterday(time) => format!("not reached since {time} yesterday"),
            Moment::Ago(span) => format!("not reached for {span}"),
            Moment::JustNow => "not reached".into(),
        },
        State::Incomplete => "something in it is missing".into(),
        State::Wrong { should, is } => format!("should be {should}, is {is}"),
        State::Unsure => "nobody knows how old this is".into(),
        State::Quiet => "alerts are off".into(),
        State::NotBegun => "does not watch yet".into(),
    })
}

/// Why an automation does not run, and what a person can do about it.
pub(super) fn why_not(state: PlanState) -> Option<&'static str> {
    Some(match state {
        PlanState::Ready => return None,
        PlanState::Running => "EvolOS has turned this on, and turns it off again.",
        PlanState::OnDevice => "The device does this by itself, also while EvolOS is off.",
        PlanState::NotTaken => {
            "The device has not taken this change yet. Until then, it goes on as before."
        }
        PlanState::Stopped => "It is stopped. Select \"Let it run\", and it works again.",
        PlanState::NoTime => {
            "EvolOS does not know what time it is. Connect it to the internet, and choose your \
             time zone in Setup."
        }
        PlanState::StartGone => {
            "What starts it does not exist any more. Select \"Change\" and choose something else."
        }
        PlanState::TargetGone => {
            "What it switches does not exist any more. Select \"Change\" and choose something \
             else."
        }
        PlanState::StartAway => {
            "EvolOS does not reach the device that starts it. Is it switched on?"
        }
        PlanState::TargetAway => {
            "EvolOS does not reach the device that it switches. Is it switched on?"
        }
        PlanState::NotInNet => {
            "One of its devices is not in this net any more. Put it back with \"Devices in this \
             net\"."
        }
        PlanState::MayHarm => {
            "Nobody said that this can do no harm, so it does not switch by itself. You say that \
             on the page of the device."
        }
        PlanState::NotAllowed => "EvolOS may not switch this. The page of the device says why.",
        PlanState::Missed => {
            "Its time is over, and EvolOS was probably off then. Select \"Change\" and choose \
             another time, or remove it."
        }
    })
}

/// When it starts next, within a week from today on.
pub(super) fn next((day, minute): (u32, u16), today: u32) -> String {
    let time = time(minute);
    match day.saturating_sub(today) {
        0 => format!("It starts next today at {time}."),
        1 => format!("It starts next tomorrow at {time}."),
        _ => {
            let day = LONG_DAYS[weekday(day.into())];
            format!("It starts next on {day} at {time}.")
        }
    }
}

/// Monday is 0. The first day of 1970 was a Thursday.
pub(super) fn weekday(day: u64) -> usize {
    ((day + 3) % 7) as usize
}

/// What became of it the last time.
pub(super) fn last(
    at: Duration,
    result: Option<Result<(), ControlProblem>>,
    clock: &Clock,
) -> String {
    let moment = clock.at(at);
    match (result, moment) {
        (None, _) => "It has started, and there is no answer yet.".into(),
        (Some(Ok(())), Moment::Today(time)) => format!("It last worked today at {time}."),
        (Some(Ok(())), Moment::Yesterday(time)) => format!("It last worked yesterday at {time}."),
        (Some(Ok(())), Moment::Ago(span)) => format!("It last worked {span} ago."),
        (Some(Ok(())), Moment::JustNow) => "It has just worked.".into(),
        (Some(Err(problem)), moment) => {
            let what = explain(problem);
            match moment {
                Moment::Today(time) => format!("Today at {time}, it did not work. {what}"),
                Moment::Yesterday(time) => {
                    format!("Yesterday at {time}, it did not work. {what}")
                }
                Moment::Ago(span) => format!("It did not work {span} ago. {what}"),
                Moment::JustNow => format!("It has just not worked. {what}"),
            }
        }
    }
}

/// One cause, said once for all things.
pub(super) fn away(since: Duration, clock: &Clock) -> String {
    match clock.at(since) {
        Moment::Today(time) => format!("EvolOS has not reached your devices since {time}."),
        Moment::Yesterday(time) => {
            format!("EvolOS has not reached your devices since {time} yesterday.")
        }
        Moment::Ago(span) => format!("EvolOS has not reached your devices for {span}."),
        Moment::JustNow => "EvolOS does not reach your devices.".into(),
    }
}

const DAY: Duration = Duration::from_secs(86_400);

enum Moment {
    Today(String),
    Yesterday(String),
    Ago(String),
    JustNow,
}

impl Clock {
    fn at(&self, then: Duration) -> Moment {
        let ago = self.now.saturating_sub(then);
        let there = self
            .wall
            .and_then(|wall| Some((wall, wall.checked_sub(ago)?)));
        let Some((wall, then_there)) = there.filter(|_| ago >= Duration::from_secs(60)) else {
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
