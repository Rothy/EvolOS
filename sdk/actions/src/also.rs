//! Second names: "When I say outside, I mean the balcony." The words of a person are enough
//! for that, so it needs no model. See docs/adr/0083-one-ai-in-several-steps.md

use alloc::{string::String, vec::Vec};
use core::ops::Range;

/// What somebody said about a second name.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Naming {
    /// As it was written.
    pub also: String,
    /// What it means, by any name that somebody uses for it.
    pub thing: String,
    /// It should mean that no longer.
    pub ends: bool,
}

enum Part {
    /// One of these words.
    One(&'static [&'static str]),
    /// One of these words or nothing.
    Maybe(&'static [&'static str]),
    Also,
    Thing,
}

use Part::{Also, Maybe, One, Thing};

const SAY: Part = One(&["say", "write"]);
const MEAN: Part = One(&["mean", "meine"]);
const ALWAYS: Part = Maybe(&["always", "immer", "damit"]);
const THE: Part = Maybe(&[
    "the", "my", "den", "die", "das", "dem", "meinen", "meine", "mein",
]);

/// The shorter ones come later, because they would fit into the longer ones.
const SENTENCES: [(&[Part], bool); 11] = [
    (
        &[
            Also,
            One(&["doesn't", "doesnt"]),
            MEAN,
            THE,
            Thing,
            One(&["anymore"]),
        ],
        true,
    ),
    (
        &[
            Also,
            One(&["doesn't", "doesnt"]),
            MEAN,
            THE,
            Thing,
            One(&["any"]),
            One(&["more"]),
        ],
        true,
    ),
    (
        &[
            Also,
            One(&["does"]),
            One(&["not"]),
            MEAN,
            THE,
            Thing,
            One(&["anymore"]),
        ],
        true,
    ),
    (
        &[
            Also,
            One(&["does"]),
            One(&["not"]),
            MEAN,
            THE,
            Thing,
            One(&["any"]),
            One(&["more"]),
        ],
        true,
    ),
    (
        &[
            One(&["mit"]),
            Also,
            MEAN,
            One(&["ich"]),
            One(&["nicht"]),
            One(&["mehr"]),
            THE,
            Thing,
        ],
        true,
    ),
    (
        &[
            One(&["when", "if", "whenever"]),
            One(&["i"]),
            SAY,
            Also,
            One(&["i"]),
            ALWAYS,
            MEAN,
            THE,
            Thing,
        ],
        false,
    ),
    (
        &[
            One(&["by", "with"]),
            Also,
            One(&["i"]),
            ALWAYS,
            MEAN,
            THE,
            Thing,
        ],
        false,
    ),
    (
        &[
            One(&["wenn"]),
            One(&["ich"]),
            Also,
            One(&["sage", "schreibe"]),
            MEAN,
            One(&["ich"]),
            ALWAYS,
            THE,
            Thing,
        ],
        false,
    ),
    (
        &[
            One(&["wenn"]),
            One(&["ich"]),
            Also,
            One(&["sage", "schreibe"]),
            One(&["dann"]),
            MEAN,
            One(&["ich"]),
            ALWAYS,
            THE,
            Thing,
        ],
        false,
    ),
    (
        &[One(&["mit"]), Also, MEAN, One(&["ich"]), ALWAYS, THE, Thing],
        false,
    ),
    (
        &[
            One(&["unter"]),
            Also,
            One(&["verstehe"]),
            One(&["ich"]),
            ALWAYS,
            THE,
            Thing,
        ],
        false,
    ),
];

/// The second name that somebody gives or takes away with this text, if it says nothing else.
pub fn naming(text: &str) -> Option<Naming> {
    // A question or several sentences want more.
    let text = text.trim().trim_end_matches(['.', '!']);
    if text.contains(['?', '!', '\n', ';']) || text.contains(". ") {
        return None;
    }
    let text = text.replace('’', "'");
    let is_edge = |letter: char| matches!(letter, ',' | '"' | '“' | '”' | '„' | ':');
    let words = text
        .split_whitespace()
        .map(|word| word.trim_matches(is_edge));
    let words: Vec<&str> = words.filter(|word| !word.is_empty()).collect();
    SENTENCES.iter().find_map(|(parts, ends)| {
        let mut found = (0..0, 0..0);
        fits(parts, &words, 0, &mut found).then(|| Naming {
            also: words[found.0].join(" "),
            thing: words[found.1].join(" "),
            ends: *ends,
        })
    })
}

/// Whether the words from `at` on are these parts, and where the two names are.
fn fits(
    parts: &[Part],
    words: &[&str],
    at: usize,
    found: &mut (Range<usize>, Range<usize>),
) -> bool {
    let Some((part, rest)) = parts.split_first() else {
        return at == words.len();
    };
    let is_one = |all: &[&str]| {
        words
            .get(at)
            .is_some_and(|word| all.contains(&&*word.to_lowercase()))
    };
    match part {
        One(all) => is_one(all) && fits(rest, words, at + 1, found),
        Maybe(all) => {
            is_one(all) && fits(rest, words, at + 1, found) || fits(rest, words, at, found)
        }
        Also | Thing => (at + 1..=words.len()).any(|end| {
            let fits = fits(rest, words, end, found);
            if fits {
                match part {
                    Also => found.0 = at..end,
                    _ => found.1 = at..end,
                }
            }
            fits
        }),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_second_name_is_read_from_plain_words() {
        for (text, also, thing, ends) in [
            (
                "When I say outside, I mean the balcony",
                "outside",
                "balcony",
                false,
            ),
            (
                "If I say \"the box\", I always mean the Bedroom PC.",
                "the box",
                "Bedroom PC",
                false,
            ),
            ("By outside I mean my balcony", "outside", "balcony", false),
            (
                "Mit Gefrierer meine ich immer den Freezer",
                "Gefrierer",
                "Freezer",
                false,
            ),
            (
                "Mit draußen meine ich den Balkon!",
                "draußen",
                "Balkon",
                false,
            ),
            (
                "Wenn ich draußen sage, meine ich den Balkon",
                "draußen",
                "Balkon",
                false,
            ),
            (
                "Wenn ich draußen sage, dann meine ich damit die Lampe am Tor",
                "draußen",
                "Lampe am Tor",
                false,
            ),
            (
                "Unter draußen verstehe ich den Balkon",
                "draußen",
                "Balkon",
                false,
            ),
            (
                "Outside does not mean the balcony any more",
                "Outside",
                "balcony",
                true,
            ),
            (
                "outside doesn’t mean the balcony anymore",
                "outside",
                "balcony",
                true,
            ),
            (
                "Mit draußen meine ich nicht mehr den Balkon",
                "draußen",
                "Balkon",
                true,
            ),
        ] {
            let wanted = Naming {
                also: also.into(),
                thing: thing.into(),
                ends,
            };
            assert_eq!(naming(text), Some(wanted), "{text}");
        }
    }

    #[test]
    fn nothing_else_is_taken_for_one() {
        for text in [
            "",
            "When I say outside, I mean",
            "What do you think I mean by outside?",
            "When I say outside, do I mean the balcony?",
            "I mean the balcony",
            "Outside means fresh air",
            "Outside does not mean the balcony",
            "When I say stop, I mean it. Turn the lamp off",
            "Mit dem Auto meine ich",
            "Turn the lamp outside on",
        ] {
            assert_eq!(naming(text), None, "{text}");
        }
    }
}
