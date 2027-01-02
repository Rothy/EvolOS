//! Which view somebody means who writes its name.

use crate::wish::words;
use alloc::{string::String, vec::Vec};

const VERBS: [&str; 14] = [
    "open", "show", "start", "run", "launch", "öffne", "öffnen", "oeffne", "zeig", "zeige",
    "zeigen", "starte", "starten", "mach",
];
const SMALL_WORDS: [&str; 19] = [
    "me", "the", "my", "please", "up", "view", "mir", "mal", "die", "den", "das", "der", "mein",
    "meine", "meinen", "bitte", "auf", "an", "ansicht",
];
/// Answers in a conversation, which open nothing alone.
const ANSWERS: [&str; 16] = [
    "yes", "no", "not", "okay", "thanks", "thank", "hello", "why", "what", "how", "who", "nein",
    "danke", "hallo", "warum", "was",
];
const LEAST: usize = 3;

pub(crate) fn is_part_of_an_order(word: &str) -> bool {
    VERBS.contains(&word) || SMALL_WORDS.contains(&word)
}

fn without_small_words(words: &[String]) -> Vec<&str> {
    let words = words.iter().map(String::as_str);
    words.filter(|word| !SMALL_WORDS.contains(word)).collect()
}

/// What shall be opened, if the text begins or ends with a word for that.
fn order(words: &[String]) -> Option<Vec<&str>> {
    let is_verb = |word: Option<&String>| word.is_some_and(|it| VERBS.contains(&it.as_str()));
    if !is_verb(words.first()) && !is_verb(words.last()) {
        return None;
    }
    let mut rest = without_small_words(words);
    rest.retain(|word| !VERBS.contains(word));
    (!rest.is_empty()).then_some(rest)
}

/// The only name that fits.
fn matching(names: &[&str], fits: impl Fn(&[String]) -> bool) -> Option<usize> {
    let mut found = (0..names.len()).filter(|&index| fits(&words(names[index])));
    let first = found.next();
    first.filter(|_| found.next().is_none())
}

/// The view with exactly this name, with or without "open".
pub(crate) fn named(text: &str, names: &[&str]) -> Option<usize> {
    let text = words(text);
    if text.is_empty() {
        return None;
    }
    matching(names, |name| name == text).or_else(|| {
        let order = order(&text)?;
        matching(names, |name| without_small_words(name) == order)
    })
}

/// The only view that a part of its name can mean.
pub(crate) fn meant(text: &str, names: &[&str]) -> Option<usize> {
    let text = words(text);
    if let Some(order) = order(&text) {
        return part(&order, names);
    }
    let length: usize = text.iter().map(|word| word.chars().count()).sum();
    if length < LEAST || text.iter().any(|word| ANSWERS.contains(&word.as_str())) {
        return None;
    }
    matching(names, |name| name.starts_with(&text))
}

/// What a model calls it.
pub(crate) fn called(name: &str, names: &[&str]) -> Option<usize> {
    let words = words(name);
    let words = without_small_words(&words);
    named(name, names).or_else(|| part(&words, names))
}

fn part(order: &[&str], names: &[&str]) -> Option<usize> {
    if order.is_empty() {
        return None;
    }
    matching(names, |name| {
        let name = without_small_words(name);
        name.windows(order.len()).any(|words| words == order)
    })
}

/// Whether a question can be about one of the views.
pub(super) fn is_about(question: &str, names: &[&str]) -> bool {
    let question = words(question);
    let is_view = |word: &String| {
        let word = word.as_str();
        ["view", "views", "ansicht", "ansichten"].contains(&word) || VERBS.contains(&word)
    };
    let is_part = |name: &&str| {
        let mut name = words(name).into_iter();
        name.any(|word| word.chars().count() >= LEAST && question.contains(&word))
    };
    question.iter().any(is_view) || names.iter().any(is_part)
}

#[cfg(test)]
mod tests {
    use super::*;

    const NAMES: [&str; 6] = [
        "EvolOS Setup",
        "Amazon prices",
        "Chess timer",
        "Tea timer",
        "My notes",
        "Yes or no",
    ];

    fn finds(text: &str) -> Option<&'static str> {
        let found = named(text, &NAMES).or_else(|| meant(text, &NAMES));
        found.map(|index| NAMES[index])
    }

    #[test]
    fn a_name_is_enough() {
        for text in [
            "Amazon",
            "amazon prices",
            "Amazon?",
            "open amazon",
            "Öffne Amazon",
        ] {
            assert_eq!(finds(text), Some("Amazon prices"), "{text}");
        }
        for text in [
            "show me my notes",
            "mach mal bitte die Notes auf",
            "notes öffnen",
        ] {
            assert_eq!(finds(text), Some("My notes"), "{text}");
        }
        assert_eq!(finds("start the tea timer"), Some("Tea timer"));
        assert_eq!(finds("tea"), Some("Tea timer"));
    }

    #[test]
    fn what_can_mean_something_else_opens_nothing() {
        for text in [
            "",
            "?",
            "am",
            "yes",
            "timer",
            "open timer",
            "open a tea timer",
            "open",
            "is amazon prices good",
            "what does amazon sell",
            "show me the weather",
        ] {
            assert_eq!(finds(text), None, "{text}");
        }
    }

    #[test]
    fn a_model_can_leave_out_or_add_small_words() {
        for (name, found) in [
            ("Amazon", Some(1)),
            ("the notes view", Some(4)),
            ("My notes", Some(4)),
            ("prices", Some(1)),
            ("timer", None),
            ("", None),
            ("the", None),
        ] {
            assert_eq!(called(name, &NAMES), found, "{name}");
        }
    }

    #[test]
    fn a_model_hears_of_the_views_when_they_matter() {
        for question in [
            "which views do i have",
            "I want the prices again",
            "open it",
        ] {
            assert!(is_about(question, &NAMES), "{question}");
        }
        assert!(!is_about("How far is the moon?", &NAMES));
    }
}
