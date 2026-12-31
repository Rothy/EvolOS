//! Reads the plainest sentences without a model, such as "Turn the pump on for 10
//! minutes every day at 6:30", "Turn the lamp off in 10 minutes" or "When the door opens,
//! turn the light on". If one word is not understood, all of it is for a model.

use alloc::{format, string::String, vec::Vec};
use core::ops::Range;
use evolos_protocol::{EVERY_DAY, PlanDoes};

use super::{
    PlanWish, StartWish,
    later::may_be_later,
    name,
    parts::{days, minute, minute_of_end, seconds},
    single::{from_now, minute_in, take_day},
    sun::{BySun, take_sun},
    tells::{self, Lead, asks_to_tell, words_to_tell},
    when::{Start, take_clause},
};
use crate::{QUESTIONS, starts_with_one_of};

/// In letters. Whoever writes more says more than this.
const LONGEST: usize = 200;

const VERBS: &str = "turn switch schalte schalt mach mache";
/// Together with "while" and "solange".
const KEEPS: &str = "keep leave lass lasse";
const STATES: [(&str, bool); 5] = [
    ("on", true),
    ("an", true),
    ("ein", true),
    ("off", false),
    ("aus", false),
];
const POLITE: &str = "please bitte";
pub(super) const ARTICLES: &str =
    "the my our den die das der mein meine meinen unser unsere unseren";

/// With one of these, the sentence says more than what happens at a time.
const MORE: &str = "not never no nicht nie niemals kein keine and und or oder but aber if when whenever \
    while unless until till before after then only except once wenn sobald falls solange bis vor \
    nach dann nur außer einmal today tomorrow tonight heute morgen for für every each daily jeden \
    jede täglich";

/// No name has one of these, so the sentence says something that is not understood.
const NO_NAME: &str = "it them they this that these those everything anything something es sie ihn \
    alles etwas is are was were be has isnt arent wasnt hasnt dont doesnt ist sind war hat wird \
    nobody noone niemand keiner keinen again wieder later soon später bald abends nachts morgens \
    vormittags mittags nachmittags hour hours minute minutes seconds stunde stunden minuten \
    sekunden uhr to auf turn schalte schalt mach mache";
/// These can be a part of a name, such as "night light", but not behind one of [`LEADS`].
const PART_OF_DAY: &str = "morning noon afternoon evening night dark morgen mittag nachmittag \
    abend nacht dunkeln";
const LEADS: &str = "the in at am der im";

/// What a sentence calls a day that comes again.
const AGAIN: &str = "every each daily everyday jeden jede täglich to through bis mondays tuesdays \
    wednesdays thursdays fridays saturdays sundays montags dienstags mittwochs donnerstags \
    freitags samstags sonnabends sonntags workdays weekdays werktags wochentags weekends";

const BETWEEN_DAYS: &str = "and und from von";
/// Such as "every monday, tuesday, wednesday, thursday and saturday".
const MOST_WORDS: usize = 8;

#[derive(Clone)]
pub(super) struct Word {
    /// In small letters.
    pub text: String,
    pub place: Range<usize>,
    pub is_used: bool,
    pub has_comma: bool,
}

pub(super) fn has(all: &str, word: &str) -> bool {
    all.split_whitespace().any(|one| one == word)
}

fn words(text: &str) -> Vec<Word> {
    let mut words = Vec::new();
    let mut place = 0;
    for part in text.split(char::is_whitespace) {
        let word = part.trim_end_matches(',');
        if !word.is_empty() {
            words.push(Word {
                text: word.to_lowercase(),
                place: place..place + word.len(),
                is_used: false,
                has_comma: part.ends_with(','),
            });
        }
        // Whitespace can be longer than one byte.
        place += part.len();
        place += text[place..].chars().next().map_or(0, char::len_utf8);
    }
    words
}

pub(super) fn joined(words: &[Word]) -> String {
    let words: Vec<&str> = words.iter().map(|word| word.text.as_str()).collect();
    words.join(" ")
}

fn use_up(words: &mut [Word]) {
    words.iter_mut().for_each(|word| word.is_used = true);
}

/// Takes one of these words together with what follows it, if that can be read.
fn take<T>(
    words: &mut [Word],
    leads: &str,
    most: usize,
    read: impl Fn(&str) -> Option<T>,
) -> Option<T> {
    for start in 0..words.len() {
        if !has(leads, &words[start].text) {
            continue;
        }
        let last = (start + most).min(words.len() - 1);
        for end in (start + 1..=last).rev() {
            if let Some(value) = read(&joined(&words[start + 1..=end])) {
                use_up(&mut words[start..=end]);
                return Some(value);
            }
        }
    }
    None
}

fn state(word: &Word) -> Option<bool> {
    let mut all = STATES.iter();
    all.find(|(state, _)| *state == word.text)
        .map(|(_, on)| *on)
}

pub(super) fn is_state(word: &Word) -> bool {
    state(word).is_some()
}

/// Whether these words only call something, and say nothing about when or what.
pub(super) fn is_plain_name(words: &[Word]) -> bool {
    let says_more = |word: &Word| {
        let text = word.text.as_str();
        let is_day = text.chars().count() > 4 && days(text).is_some();
        let is_not = text.ends_with("n't") || text.ends_with("n’t");
        is_day || is_not || has(MORE, text) || has(NO_NAME, text) || text.contains(':')
    };
    let is_time = |two: &[Word]| has(LEADS, &two[0].text) && has(PART_OF_DAY, &two[1].text);
    let says_nothing_else =
        |word: &Word| !word.is_used && state(word).is_none() && !says_more(word);
    words.iter().all(says_nothing_else) && !words.windows(2).any(is_time)
}

/// "On Monday" can be only the next one, so that is for a model.
fn take_days(words: &mut [Word]) -> Option<u8> {
    let is_day = |word: &Word| {
        let text = word.text.as_str();
        let is_long = text.chars().count() > 4 || ["day", "tag"].contains(&text);
        has(BETWEEN_DAYS, text) || has(AGAIN, text) || is_long && days(text).is_some()
    };
    let is_again = |word: &Word| has(AGAIN, &word.text) || word.text.contains(['-', '–']);
    for start in 0..words.len() {
        let rest = words[start..].iter().take(MOST_WORDS);
        let count = rest
            .take_while(|word| !word.is_used && is_day(word))
            .count();
        for end in (start + 1..=start + count).rev() {
            let part = &words[start..end];
            let is_whole = !has("and und", &part[0].text)
                && !has(BETWEEN_DAYS, &part[part.len() - 1].text)
                && part.iter().any(is_again);
            let Some(days) = days(&joined(part)).filter(|_| is_whole) else {
                continue;
            };
            use_up(&mut words[start..end]);
            // "Turn it off on weekdays": this "on" is not the state.
            let free = words.iter().filter(|word| !word.is_used);
            let has_several = free.filter(|word| state(word).is_some()).count() > 1;
            let before = start.checked_sub(1).map(|before| &mut words[before]);
            if let Some(before) = before.filter(|word| has_several && word.text == "on") {
                before.is_used = true;
            }
            return Some(days);
        }
    }
    None
}

/// What a sentence wants at a time of day, or when something else happens, if it says
/// nothing else. A time of day without days is every day. Whether there is something with
/// this name is for others to find out.
pub fn wanted_plan(text: &str) -> Option<PlanWish> {
    let text = text.trim().trim_end_matches(['.', '!']);
    let is_one = !text.contains(['?', '!', ';', '"', '\n', '\r']) && !text.contains(". ");
    if !is_one || text.chars().count() > LONGEST {
        return None;
    }
    let mut words = words(text);
    let polite = words.iter_mut().filter(|word| has(POLITE, &word.text));
    polite.for_each(|word| word.is_used = true);
    let between = take(&mut words, "between zwischen", 7, |text| {
        let (from, to) = text.split_once(" and ").or(text.split_once(" und "))?;
        // "Zwischen 8 und 22 Uhr".
        let is_hour = to.contains("uhr") && from.bytes().all(|one| one.is_ascii_digit());
        let first = if is_hour {
            minute(&format!("{from} uhr"))
        } else {
            minute(from)
        };
        let both = first.zip(minute_of_end(to));
        both.filter(|(from, to)| from != to)
    });
    let soon = take(&mut words, "in", 5, from_now);
    let days = take_days(&mut words);
    let tells = asks_to_tell(&words);
    // "Remind me tomorrow to call": this "to" is not the one of "Monday to Friday".
    let is_again = |word: &Word| has(AGAIN, &word.text) && (tells.is_none() || word.text != "to");
    let is_again = days.is_some() || words.iter().any(is_again);
    let one = match is_again {
        true => None,
        false => take_day(&mut words, tells.is_some()),
    };
    let part = one.and_then(|(_, part)| part);
    let time = take(&mut words, "at um", 3, |text| minute_in(text, part));
    let mut sun = take_sun(&mut words);
    let mut lasts = false;
    let mut happens = None;
    if soon.is_none() && time.is_none() && sun.is_none() {
        let verbs = match tells {
            Some(_) => tells::VERBS,
            None => VERBS,
        };
        let clause = take_clause(text, &mut words, verbs)?;
        match clause.start {
            // It rises and sets at a moment.
            Start::Sun(_) if clause.lasts => return None,
            Start::Sun(found) => sun = Some(found),
            Start::Thing(start) => (happens, lasts) = (Some(start), clause.lasts),
        }
    }
    let is_time = soon.is_some() || time.is_some() || sun.is_some();
    if let Some(sun) = sun {
        let is_other = soon.is_some() || time.is_some();
        if is_other || part.is_some_and(|part| !sun.fits(part)) {
            return None;
        }
    }
    let start = match (soon, time) {
        _ if is_time && between.is_some() => return None,
        (Some(_), Some(_)) => return None,
        (Some(_), _) if days.is_some() || one.is_some() => return None,
        (Some(minutes), None) => StartWish::Soon(minutes),
        (None, Some(minute)) => match one {
            Some((day, _)) => StartWish::Once { minute, day },
            None => {
                let days = days.unwrap_or(EVERY_DAY);
                StartWish::At { minute, days }
            }
        },
        (None, None) => match (sun, one) {
            (Some(BySun { sets, after }), Some((day, _))) => {
                StartWish::SunOnce { sets, after, day }
            }
            (Some(BySun { sets, after }), None) => {
                let days = days.unwrap_or(EVERY_DAY);
                StartWish::Sun { sets, after, days }
            }
            // Days without a time say too little.
            _ if days.is_some() || one.is_some() => return None,
            (None, _) => happens?,
        },
    };
    if tells.is_some() {
        let (lead, said) = words_to_tell(text, &words)?;
        // "Tell me when the sun sets" is a question.
        let is_question = is_time && said.is_empty() && lead == Lead::Tell;
        return (!is_question && !lasts).then_some(PlanWish {
            start,
            between,
            target: said,
            does: PlanDoes::Tells,
        });
    }
    // After the clause, because "when the window is open for 10 minutes" is something else.
    let long = take(&mut words, "for für", 5, |text| {
        let has_unit = text.ends_with(|letter: char| !letter.is_ascii_digit());
        has_unit.then(|| seconds(text)).flatten()
    });

    let rest: Vec<usize> = (0..words.len()).filter(|&at| !words[at].is_used).collect();
    let (&verb, rest) = rest.split_first()?;
    let verb = words[verb].text.as_str();
    // "Dann soll das Licht angehen".
    let is_told = soon.is_none() && time.is_none() && has("soll sollen", verb);
    if !is_told && !has(VERBS, verb) && !(lasts && has(KEEPS, verb)) {
        return None;
    }
    let state = |word: &Word| match word.text.as_str() {
        "angehen" if is_told => Some(true),
        "ausgehen" if is_told => Some(false),
        _ if is_told => None,
        _ => state(word),
    };
    let (&first, &last) = (rest.first()?, rest.last()?);
    let (on, rest) = match (state(&words[first]), state(&words[last])) {
        (Some(on), _) => (on, &rest[1..]),
        (None, Some(on)) => (on, &rest[..rest.len() - 1]),
        (None, None) => return None,
    };
    let articles = rest
        .iter()
        .take_while(|&&at| has(ARTICLES, &words[at].text));
    let called = &rest[articles.count()..];
    let (&first, &last) = (called.first()?, called.last()?);
    // Something else stood between its words otherwise.
    let is_in_a_row = last - first + 1 == called.len();
    if !is_in_a_row || !is_plain_name(&words[first..=last]) {
        return None;
    }
    let target = &text[words[first].place.start..words[last].place.end];
    if target.contains(',') {
        return None;
    }
    let does = match (on, long) {
        (true, None) if lasts => PlanDoes::While,
        _ if lasts => return None,
        (true, Some(seconds)) => PlanDoes::OnFor(seconds),
        (true, None) => PlanDoes::TurnsOn,
        (false, None) => PlanDoes::TurnsOff,
        (false, Some(_)) => return None,
    };
    Some(PlanWish {
        start,
        between,
        target: name(target)?,
        does,
    })
}

/// Whoever writes one of these means automations.
const BY_ITSELF: &str = "automation automations automate automatically automatisch automatisierung \
    automatisierungen automatisiere";
const BY_ITSELF_TOO: [&str; 4] = ["by itself", "by themselves", "von selbst", "von allein"];

const SWITCHES: &str = "turn turns switch switches go goes stay stays schalte schalt schaltet \
    schalten mach mache macht machen geht gehen soll sollen keep keeps lass lasse";
const SWITCHED: &str = "on off an aus ein anschalten einschalten ausschalten anmachen ausmachen \
    angehen ausgehen angeht ausgeht einschaltet ausschaltet anschaltet";
const TRIGGERS: &str = "when whenever if while wenn sobald falls solange every each daily täglich \
    jeden während workdays weekdays weekends werktags";

const EVENTS: &str = "when whenever if once wenn sobald falls";

/// These do something as well, but only while a person uses them.
const VIEWS: &str = "view app tool button timer ansicht werkzeug knopf";

/// Whether a text is clearly about something that shall happen by itself. In doubt it
/// says no.
pub fn is_about_plans(text: &str) -> bool {
    let text = text.trim();
    // "Tell me when the door opens" is no question, although most with "tell me" are.
    if wanted_plan(text).is_some() {
        return true;
    }
    if text.chars().count() > 2 * LONGEST || asks_for_answer(text) {
        return false;
    }
    let all = crate::words(text);
    let is_in = |some: &str| all.iter().any(|word| has(some, word));
    let whole = all.join(" ");
    if is_in(BY_ITSELF) || BY_ITSELF_TOO.iter().any(|part| whole.contains(part)) {
        return true;
    }
    let mut parts = words(text.trim_end_matches(['.', '!', '?']));
    let has_time = take(&mut parts, "at um", 3, minute).is_some()
        || take_sun(&mut parts).is_some()
        || ["as soon as", "as long as"]
            .iter()
            .any(|part| whole.contains(part));
    if asks_to_tell(&words(text)) == Some(Lead::Remind) {
        return true;
    }
    let acts = is_in(SWITCHES) && is_in(SWITCHED);
    acts && !is_in(VIEWS) && (has_time || is_in(TRIGGERS))
}

/// Whether a text names a state, such as "off". Without one, it can be the answer to a
/// question, such as "the lamp".
pub fn names_state(text: &str) -> bool {
    crate::words(text).iter().any(|word| has(SWITCHED, word))
}

/// Whether a text may be about something that shall happen by itself. In doubt it says
/// yes, unlike [`is_about_plans`].
pub fn may_be_plan(text: &str) -> bool {
    let is_view = crate::words(text).iter().any(|word| has(VIEWS, word));
    let is_order = names_state(text) && !is_view && !asks_for_answer(text);
    // "Tell me a joke tomorrow" is something else.
    let happens = |word: &String| has(EVENTS, word);
    let is_told = asks_to_tell(&words(text)).is_some() && crate::words(text).iter().any(happens);
    is_about_plans(text) || (is_order || is_told) && may_be_later(text)
}

/// Whether a text is a question, such as "Why is this on?".
pub fn asks_for_answer(text: &str) -> bool {
    const GERMAN: &str = "was wer wie wo warum wieso weshalb welche welcher welches ist sind";
    let words = crate::words(text);
    let first = words.first().map_or("", String::as_str);
    starts_with_one_of(&words, QUESTIONS) || has(GERMAN, first)
}
