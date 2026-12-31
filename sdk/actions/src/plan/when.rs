//! Reads what starts something, such as "when the front door opens", "wenn das Fenster
//! aufgeht" or "while the bedroom is above 25 °C". What is not clear is for a model.

use alloc::{string::String, vec::Vec};

use super::{
    StartWish, name,
    parts::limit,
    plain::{ARTICLES, Word, has, is_plain_name, joined},
};

const EVENT: &str = "when whenever if wenn sobald falls";
const LASTING: &str = "while solange";
/// "When I open the door": who does it does not matter.
const PEOPLE: &str = "i we you someone somebody anyone anybody ich wir du jemand man";

#[derive(Clone, Copy)]
enum Turn {
    Opens(bool),
    Goes(bool),
}

/// At the end of the clause, behind the name.
const TURNS: &[(&str, Turn)] = &[
    (
        "opens|open|opened|is open|is opened|gets opened|are open|öffnet|sich öffnet|aufgeht|\
         auf geht|auf ist|offen ist|geöffnet ist|geöffnet wird|aufgemacht wird",
        Turn::Opens(true),
    ),
    (
        "closes|close|closed|is closed|is shut|gets closed|are closed|schließt|sich schließt|\
         zugeht|zu geht|zu ist|geschlossen ist|geschlossen wird|zugemacht wird",
        Turn::Opens(false),
    ),
    (
        "goes on|turns on|is on|is turned on|is switched on|is pressed|gets pressed|angeht|\
         an geht|an ist|eingeschaltet wird|gedrückt wird",
        Turn::Goes(true),
    ),
    (
        "goes off|turns off|is off|is turned off|is switched off|is released|ausgeht|aus geht|\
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
        "press|presses|push|pushes|drücke|drückt|drückst|drücken",
        Turn::Goes(true),
    ),
];

const SIDES: &str = "above over below under more less higher lower greater über unter mehr";
/// Between a name and "above 25".
const RISES: &str = "is are goes gets rises climbs falls drops";
/// Behind "über 25 Grad".
const STEIGT: &str = "ist geht steigt klettert fällt sinkt liegt";

pub(super) struct Clause {
    pub start: StartWish,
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
    let mut leads = (0..words.len()).filter(|&at| begins(&words[at]).is_some());
    let (first, None) = (leads.next()?, leads.next()) else {
        return None;
    };
    let lasts = begins(&words[first])?;
    let is_front = words[..first].iter().all(|word| word.is_used);
    let inside = first + 1..words.len();
    let (start, end) = if !is_front {
        (read(text, &words[inside])?, words.len())
    } else if let Some(comma) = inside.clone().find(|&at| words[at].has_comma) {
        (read(text, &words[first + 1..=comma])?, comma + 1)
    } else {
        // "Switch" can also be a part of the name.
        let mut verbs = inside.filter(|&at| has(verbs, &words[at].text));
        verbs.find_map(|at| Some((read(text, &words[first + 1..at])?, at)))?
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

fn read(text: &str, words: &[Word]) -> Option<StartWish> {
    // "Between 22:00 and 6:00" can stand anywhere in it and is read already.
    let words = words.iter().filter(|word| !word.is_used).cloned();
    let words = &words.collect::<Vec<Word>>()[..];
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
    started(text, before, turn_in(DEEDS, &last.text)?)
}

/// "The bedroom goes above 25 °C" and "das Schlafzimmer über 25 Grad steigt".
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
    let (side, at) = limit(&joined(says))?;
    let name = called_in(text, called)?;
    Some(StartWish::Value { name, side, at })
}

/// The name as the person wrote it, without "the".
fn called_in(text: &str, words: &[Word]) -> Option<String> {
    let articles = words.iter().take_while(|word| has(ARTICLES, &word.text));
    let words = &words[articles.count()..];
    let (first, last) = (words.first()?, words.last()?);
    // Nobody knows what "it" is.
    let is_other = has(PEOPLE, &first.text) || has("it es", &first.text);
    let called = &text[first.place.start..last.place.end];
    let is_in_a_row = called.split_whitespace().count() == words.len();
    let is_name = !is_other && is_in_a_row && is_plain_name(words) && !called.contains(',');
    is_name.then(|| name(called)).flatten()
}

#[cfg(test)]
mod tests;
