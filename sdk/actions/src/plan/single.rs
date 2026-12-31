//! Reads single times, such as "in 10 minutes", "tomorrow at 7:00" or "heute Abend um 8".
//! What can mean two times is not read at all.

use alloc::{string::String, vec::Vec};
use core::ops::RangeInclusive;

use super::{
    OneDay,
    parts::{day, minute, number, seconds},
    plain::{Word, has, is_state, joined},
};

/// Numbers that people write as a word, from 1 on.
const NUMBERS: [&str; 12] = [
    "one a an eine einer einem",
    "two zwei",
    "three drei",
    "four vier",
    "five fünf",
    "six sechs",
    "seven sieben",
    "eight acht",
    "nine neun",
    "ten zehn",
    "eleven elf",
    "twelve zwölf",
];
const MORE_NUMBERS: [(&str, &str); 4] = [
    ("fifteen fünfzehn", "15"),
    ("twenty zwanzig", "20"),
    ("thirty dreißig", "30"),
    ("fortyfive fünfundvierzig", "45"),
];
/// Parts of an hour, in minutes.
const PARTS: [(&str, u32); 4] = [
    (
        "half an hour|half a hour|a half hour|einer halben stunde|eine halbe stunde",
        30,
    ),
    (
        "a quarter of an hour|einer viertelstunde|eine viertelstunde",
        15,
    ),
    (
        "three quarters of an hour|einer dreiviertelstunde|eine dreiviertelstunde",
        45,
    ),
    (
        "an hour and a half|one and a half hours|anderthalb stunden",
        90,
    ),
];

/// Minutes from now, such as "10 minutes" or "einer halben Stunde". Without a unit, it can
/// be anything, also a room.
pub(super) fn from_now(text: &str) -> Option<u32> {
    let text = text.to_lowercase();
    let text = text.trim();
    let is_it = |(names, _): &&(&str, u32)| names.split('|').any(|name| name == text);
    if let Some((_, minutes)) = PARTS.iter().find(is_it) {
        return Some(*minutes);
    }
    text.contains(char::is_alphabetic).then_some(())?;
    let words = text.split_whitespace().map(|word| {
        let place = NUMBERS.iter().position(|names| has(names, word));
        let more = MORE_NUMBERS.iter().find(|(names, _)| has(names, word));
        match (place, more) {
            (Some(place), _) => alloc::format!("{}", place + 1),
            (_, Some((_, number))) => (*number).into(),
            _ => word.into(),
        }
    });
    let words: Vec<String> = words.collect();
    let seconds = seconds(&words.join(" "))?;
    // A plan knows only whole minutes.
    (words.len() > 1 || text.starts_with(|one: char| one.is_ascii_digit()))
        .then_some(seconds)
        .filter(|seconds| seconds.is_multiple_of(60))
        .map(|seconds| seconds / 60)
}

/// "At 8" is clear once somebody said which part of the day they mean.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum DayPart {
    Morning,
    Afternoon,
    Evening,
}

impl DayPart {
    fn hours(self) -> RangeInclusive<u16> {
        match self {
            DayPart::Morning => 0..=11,
            DayPart::Afternoon => 12..=18,
            DayPart::Evening => 17..=23,
        }
    }
}

const DAY_PARTS: [(&str, DayPart); 3] = [
    ("morning früh vormittag", DayPart::Morning),
    ("afternoon nachmittag", DayPart::Afternoon),
    ("evening night abend", DayPart::Evening),
];

/// A time of day. With `part`, "8" can be in the evening.
pub(super) fn minute_in(text: &str, part: Option<DayPart>) -> Option<u16> {
    let Some(part) = part else {
        return minute(text);
    };
    let bare = number(text.trim()).filter(|hour| (1..=12).contains(hour));
    let at = match bare {
        Some(hour) => hour * 60,
        None => minute(text)?,
    };
    let is_said = text.trim_end_matches('.').ends_with('m');
    let is_late = part != DayPart::Morning && !is_said && at < 12 * 60;
    let at = if is_late { at + 12 * 60 } else { at };
    part.hours().contains(&(at / 60)).then_some(at)
}

const TODAY: &str = "today heute";
const TOMORROW: &str = "tomorrow morgen";
/// In front of "morgen", which is a part of the day then, and of the name of a day.
const LEADS: &str = "am on this diesen kommenden";
const NO_DAY: &str = "am jeden jede guten im der den";

/// Takes a single day out of the sentence, with the part of the day if somebody said it.
/// With `goes_on`, what somebody wants to be told can follow it, as in "tomorrow to call".
pub(super) fn take_day(words: &mut [Word], goes_on: bool) -> Option<(OneDay, Option<DayPart>)> {
    let longest = |start: usize| (start + 1..=(start + 4).min(words.len())).rev();
    let mut found = (0..words.len()).find_map(|start| {
        let is_free = |end: usize| words[start..end].iter().all(|word| !word.is_used);
        let mut ends = longest(start).filter(|&end| is_free(end));
        ends.find_map(|end| {
            let before = start
                .checked_sub(1)
                .map_or("", |at| words[at].text.as_str());
            let one = read_day(&joined(&words[start..end]), before)?;
            Some((start..end, one))
        })
    });
    let (place, one) = found.take()?;
    // Two days are not one, and "heute Nacht" can be today or tomorrow.
    let next = words.get(place.end).map_or("", |word| word.text.as_str());
    if has("and und or oder till until bis nacht mittag", next) || next == "to" && !goes_on {
        return None;
    }
    words[place.clone()]
        .iter_mut()
        .for_each(|word| word.is_used = true);
    if let (OneDay::Next(_), Some(before)) = (one.0, place.start.checked_sub(1)) {
        // "Turn it off on Monday": this "on" is not the state.
        let states = words.iter().filter(|word| !word.is_used && is_state(word));
        let has_several = states.count() > 1;
        let before = &mut words[before];
        before.is_used |= has(LEADS, &before.text) && (before.text != "on" || has_several);
    }
    Some(one)
}

fn read_day(text: &str, before: &str) -> Option<(OneDay, Option<DayPart>)> {
    match text {
        "tonight" => return Some((OneDay::Ahead(0), Some(DayPart::Evening))),
        "the day after tomorrow" | "day after tomorrow" => return Some((OneDay::Ahead(2), None)),
        _ => {}
    }
    let (called, part) = match text.split_once(' ') {
        None => (text, None),
        Some((called, rest)) => {
            let part = DAY_PARTS.iter().find(|(names, _)| has(names, rest))?;
            (called, Some(part.1))
        }
    };
    let one = if has(TODAY, called) || called == "this" && part.is_some() {
        OneDay::Ahead(0)
    } else if has(TOMORROW, called) {
        if called == "morgen" && has(NO_DAY, before) {
            return None;
        }
        OneDay::Ahead(1)
    } else if called == "übermorgen" {
        OneDay::Ahead(2)
    } else {
        // "Sun" and "so" are other words as well, and "Mondays" come again and again.
        let is_long = called.chars().count() > 4 && !called.ends_with("days");
        let is_one = is_long && !called.ends_with("tags") && !called.ends_with("abends");
        OneDay::Next(u8::try_from(day(called).filter(|_| is_one)?).ok()?)
    };
    Some((one, part))
}

/// How a model says it in place of the days that come again.
pub(super) fn day_of_model(text: &str) -> Option<OneDay> {
    let text = text.to_lowercase();
    let text = text.trim();
    let text = text.strip_prefix("only ").unwrap_or(text);
    let (day, _) = read_day(text, "")?;
    // "Monday" alone means each of them there.
    matches!(day, OneDay::Ahead(_)).then_some(day)
}
