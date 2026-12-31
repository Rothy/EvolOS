//! Reads what a person wants to be told, such as "Tell me when the front door opens",
//! "Remind me tomorrow at 7:00 to take the bins out" or "Erinnere mich in 10 Minuten an die
//! Pizza".

use alloc::{string::String, vec::Vec};

use super::{
    later::may_be_later,
    plain::{ARTICLES, Word, has, joined},
};

/// In letters. Nobody reads more at a glance.
pub(super) const MOST: usize = 80;
/// The first word of each lead. A clause such as "wenn die Tür aufgeht" ends there.
pub(super) const VERBS: &str = "tell let notify alert remind sag sage gib melde benachrichtige \
    informiere erinnere erinner";
const TELL: [&str; 14] = [
    "tell me",
    "let me know",
    "notify me",
    "alert me",
    "sag mir bescheid",
    "sage mir bescheid",
    "sag bescheid",
    "gib mir bescheid",
    "gib bescheid",
    "sag mir",
    "sage mir",
    "melde dich",
    "benachrichtige mich",
    "informiere mich",
];
const REMIND: [&str; 3] = ["remind me", "erinnere mich", "erinner mich"];
/// Left over from a day and from "sag mir morgen Bescheid".
const LEFT: &str = "on am bescheid";
/// What a person wants to be told follows one of these, word by word.
const THAT: &str = "to that dass daran";
/// And behind these, a thing.
const ABOUT: &str = "about of an ans";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Lead {
    Tell,
    Remind,
}

/// Whether the sentence asks to be told something, and with how many words.
fn lead_of(words: &[Word]) -> Option<(Lead, usize)> {
    let is_it = |lead: &&str| {
        let count = lead.split(' ').count();
        words
            .get(..count)
            .is_some_and(|some| joined(some) == **lead)
    };
    let find = |all: &[&'static str]| all.iter().copied().find(|lead| is_it(&lead));
    let tell = find(&TELL).map(|lead| (Lead::Tell, lead));
    let lead = tell.or_else(|| find(&REMIND).map(|lead| (Lead::Remind, lead)));
    lead.map(|(kind, lead)| (kind, lead.split(' ').count()))
}

/// Whether somebody asks for that anywhere in the sentence. A "please" can stand in it.
pub(super) fn asks_to_tell(words: &[Word]) -> Option<Lead> {
    let words = words.iter().filter(|word| !word.is_used).cloned();
    let words: Vec<Word> = words.collect();
    let mut found = (0..words.len()).filter_map(|at| lead_of(&words[at..]));
    found.next().map(|(lead, _)| lead)
}

/// What the person wants to read. It is empty if they said nothing about it, and `None` if
/// something in the sentence is not understood. Its start is used up already.
pub(super) fn words_to_tell(text: &str, words: &[Word]) -> Option<(Lead, String)> {
    let rest: Vec<usize> = (0..words.len()).filter(|&at| !words[at].is_used).collect();
    let free: Vec<Word> = rest.iter().map(|&at| words[at].clone()).collect();
    let (lead, count) = lead_of(&free)?;
    let left = free[count..].iter();
    let left = left.take_while(|word| has(LEFT, &word.text)).count();
    let rest = &rest[count + left..];
    let Some((&mark, mut said)) = rest.split_first() else {
        return Some((lead, String::new()));
    };
    let mark = &words[mark].text;
    if has(ABOUT, mark) && lead == Lead::Remind {
        let articles = said
            .iter()
            .take_while(|&&at| has(ARTICLES, &words[at].text));
        said = &said[articles.count()..];
    } else if !has(THAT, mark) {
        return None;
    }
    // "Daran, dass ...".
    if said.first().is_some_and(|&at| words[at].text == "dass") {
        said = &said[1..];
    }
    let (&first, &last) = (said.first()?, said.last()?);
    // Something else stood between its words otherwise.
    let is_in_a_row = last - first + 1 == said.len();
    let said = &text[words[first].place.start..words[last].place.end];
    // Another time in it could be the one that the person means.
    let is_clear = is_in_a_row && !may_be_later(said) && said.chars().count() <= MOST;
    is_clear.then(|| (lead, capital(said)))
}

fn capital(text: &str) -> String {
    let mut letters = text.chars();
    let first = letters.next().into_iter().flat_map(char::to_uppercase);
    first.chain(letters).collect()
}

#[cfg(test)]
mod tests;
