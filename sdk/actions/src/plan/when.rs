//! Reads what starts something, such as "when the front door opens", "wenn das Fenster
//! aufgeht" or "while the bedroom is above 25 °C". What is not clear is for a model.

use alloc::{string::String, vec::Vec};

use super::{
    StartWish, name,
    parts::limit,
    plain::{ARTICLES, Word, has, is_plain_name, joined},
    sun::{BySun, sun_does},
};

const EVENT: &str = "when whenever if wenn sobald falls";
const LASTING: &str = "while solange während";
/// The first word can stand for all of them.
const LONG: &[(&str, &str)] = &[
    ("as soon as", "when"),
    ("every time when", "when"),
    ("every time", "when"),
    ("jedes mal wenn", "wenn"),
    ("immer wenn", "wenn"),
    ("as long as", "while"),
];
/// "When I open the door": who does it does not matter.
const PEOPLE: &str = "i we you someone somebody anyone anybody ich wir du jemand man";

#[derive(Clone, Copy)]
enum Turn {
    Opens(bool),
    Goes(bool),
}

/// At the end of the clause, behind the name. An alarm that "goes off" begins to ring, so
/// that can mean both.
const TURNS: &[(&str, Turn)] = &[
    (
        "opens|open|opened|is open|is opened|gets opened|are open|öffnet|sich öffnet|aufgeht|\
         auf geht|auf ist|offen ist|offen steht|geöffnet ist|geöffnet wird|aufgemacht wird",
        Turn::Opens(true),
    ),
    (
        "closes|close|closed|is closed|is shut|gets closed|are closed|schließt|sich schließt|\
         zugeht|zu geht|zu ist|geschlossen ist|geschlossen wird|zugemacht wird",
        Turn::Opens(false),
    ),
    (
        "goes on|turns on|is on|is turned on|is switched on|is pressed|is pushed|gets pressed|angeht|\
         an geht|an ist|eingeschaltet wird|gedrückt wird",
        Turn::Goes(true),
    ),
    (
        "turns off|is off|is turned off|is switched off|is released|ausgeht|aus geht|\
         aus ist|ausgeschaltet wird|losgelassen wird",
        Turn::Goes(false),
    ),
];

/// What a person does, before the name in English and behind it in German.
const DEEDS: &[(&str, Turn)] = &[
    (
        "open|opens|öffne|öffnet|öffnest|öffnen|aufmache|aufmacht|aufmachst|aufmachen",
        Turn::Opens(true),
    ),
    (
        "close|closes|shut|shuts|schließe|schließt|schließen|zumache|zumacht|zumachst|zumachen",
        Turn::Opens(false),
    ),
    (
        "press|presses|drücke|drückt|drückst|drücken",
        Turn::Goes(true),
    ),
];

const SIDES: &str = "above over below under more less fewer higher lower greater warmer hotter \
    colder cooler über unter mehr weniger höher niedriger wärmer kälter kühler";
/// Between a name and "above 25".
const RISES: &str = "is are goes gets becomes rises climbs falls drops";
/// Behind "über 25 Grad".
const STEIGT: &str = "ist geht steigt klettert fällt sinkt liegt hat wird";

/// What a thermometer in a room measures: "it is warmer in the bedroom".
const IT: &str = "it es";
const PLACES: &str = "in im";

pub(super) enum Start {
    Thing(StartWish),
    Sun(BySun),
}

pub(super) struct Clause {
    pub start: Start,
    pub lasts: bool,
}

/// Whether this word begins the clause, and whether what it says has to last.
fn begins(word: &Word) -> Option<bool> {
    let is_event = has(EVENT, &word.text);
    (is_event || has(LASTING, &word.text)).then_some(!is_event)
}

/// Takes the clause out of the sentence. It is at the start, up to a comma or a verb that
/// begins the order, or at the end. The words of the order are left.
pub(super) fn take_clause(text: &str, words: &mut [Word], verbs: &str) -> Option<Clause> {
    shorten(words);
    let is_lead = |at: usize| {
        // "If" in German, and what a temperature does in English.
        let is_verb = words[at].text == "falls"
            && words.get(at + 1).is_some_and(|word| has(SIDES, &word.text));
        !words[at].is_used && begins(&words[at]).is_some() && !is_verb
    };
    let mut leads = (0..words.len()).filter(|&at| is_lead(at));
    let (first, None) = (leads.next()?, leads.next()) else {
        return None;
    };
    let lasts = begins(&words[first])?;
    let is_front = words[..first].iter().all(|word| word.is_used);
    let inside = first + 1..words.len();
    let (start, end) = if !is_front {
        (read(text, &words[inside])?, words.len())
    } else {
        let comma = inside.clone().find(|&at| words[at].has_comma);
        let comma = comma.map(|at| at + 1);
        // "Switch" can also be a part of the name, such as in "press the light switch turn".
        let is_verb = |at: usize| words.get(at).is_some_and(|word| has(verbs, &word.text));
        let orders = inside.filter(|&at| is_verb(at) && !is_verb(at + 1));
        let mut ends = comma.into_iter().chain(orders);
        ends.find_map(|end| Some((read(text, &words[first + 1..end])?, end)))?
    };
    // "Wenn die Tür aufgeht, dann schalte ...".
    let next = words.get(end).filter(|_| is_front);
    let has_then = next.is_some_and(|word| has("then dann", &word.text));
    let end = end + usize::from(has_then);
    words[first..end]
        .iter_mut()
        .for_each(|word| word.is_used = true);
    Some(Clause { start, lasts })
}

/// Puts one word in place of several.
fn shorten(words: &mut [Word]) {
    for (long, short) in LONG {
        let count = long.split(' ').count();
        let found = words.windows(count).position(|some| joined(some) == *long);
        if let Some(at) = found {
            words[at].text = String::from(*short);
            words[at + 1..at + count]
                .iter_mut()
                .for_each(|word| word.is_used = true);
        }
    }
}

fn read(text: &str, words: &[Word]) -> Option<Start> {
    // "Between 22:00 and 6:00" can stand anywhere in it and is read already.
    let words = words.iter().filter(|word| !word.is_used).cloned();
    let words = &words.collect::<Vec<Word>>()[..];
    if let Some(sun) = sun_does(&joined(words)) {
        return Some(Start::Sun(sun));
    }
    let turned = || {
        let longest = 3.min(words.len().checked_sub(1)?);
        (1..=longest).rev().find_map(|count| {
            let (called, turn) = words.split_at(words.len() - count);
            started(text, called, turn_in(TURNS, &joined(turn))?)
        })
    };
    value(text, words)
        .or_else(|| deed(text, words))
        .or_else(turned)
        .map(Start::Thing)
}

fn turn_in(all: &[(&str, Turn)], text: &str) -> Option<Turn> {
    let mut all = all.iter();
    all.find(|(names, _)| names.split('|').any(|name| name == text))
        .map(|(_, turn)| *turn)
}

fn started(text: &str, called: &[Word], turn: Turn) -> Option<StartWish> {
    let name = called_in(text, called)?;
    Some(match turn {
        Turn::Opens(opens) => StartWish::Opening { name, opens },
        Turn::Goes(on) => StartWish::Contact { name, on },
    })
}

/// "I open the door" and "ich die Tür öffne".
fn deed(text: &str, words: &[Word]) -> Option<StartWish> {
    let (who, rest) = words.split_first()?;
    if !has(PEOPLE, &who.text) {
        return None;
    }
    let (first, behind) = rest.split_first()?;
    if let Some(turn) = turn_in(DEEDS, &first.text) {
        return started(text, behind, turn);
    }
    let (last, before) = rest.split_last()?;
    // "Wenn ich auf den Knopf drücke".
    let before = match before.split_first() {
        Some((first, name)) if first.text == "auf" => name,
        _ => before,
    };
    started(text, before, turn_in(DEEDS, &last.text)?)
}

/// "The bedroom goes above 25 °C", "das Schlafzimmer über 25 Grad steigt" and "it is
/// warmer than 25 degrees in the bedroom".
fn value(text: &str, words: &[Word]) -> Option<StartWish> {
    let side = words.iter().position(|word| has(SIDES, &word.text))?;
    let (called, says) = words.split_at(side);
    let called = match called.split_last() {
        Some((last, before)) if has(RISES, &last.text) => before,
        _ => called,
    };
    let says = match says.split_last() {
        Some((last, before)) if has(STEIGT, &last.text) => before,
        _ => says,
    };
    let place = says.iter().position(|word| has(PLACES, &word.text));
    let (says, place) = says.split_at(place.unwrap_or(says.len()));
    let (called, is_place) = match called.split_first() {
        Some((it, rest)) if has(IT, &it.text) => match (rest, place) {
            (rest, []) => (rest, true),
            ([], place) => (place, true),
            _ => return None,
        },
        _ if place.is_empty() => (called, false),
        _ => return None,
    };
    let called = match called.split_first() {
        Some((first, name)) if is_place && has(PLACES, &first.text) => name,
        _ if is_place => return None,
        _ => called,
    };
    let (side, at, unit) = limit(&joined(says))?;
    let name = called_in(text, called)?;
    Some(StartWish::Value {
        name,
        side,
        at,
        unit,
    })
}

/// The name as the person wrote it, without "the".
fn called_in(text: &str, words: &[Word]) -> Option<String> {
    let articles = words.iter().take_while(|word| has(ARTICLES, &word.text));
    let words = &words[articles.count()..];
    let (first, last) = (words.first()?, words.last()?);
    // The sun rises in German with the word for a door that opens.
    let is_other = has(PEOPLE, &first.text) || has("sun sonne moon mond", &first.text);
    let called = &text[first.place.start..last.place.end];
    let is_in_a_row = called.split_whitespace().count() == words.len();
    let is_name = !is_other && is_in_a_row && is_plain_name(words) && !called.contains(',');
    is_name.then(|| name(called)).flatten()
}

#[cfg(test)]
mod tests;
