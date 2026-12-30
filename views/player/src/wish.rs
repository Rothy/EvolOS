//! Sentences about music that need no model.

use alloc::{string::String, vec::Vec};

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Wish {
    Show,
    /// Words of the name.
    Play(String),
    Pause,
    GoOn,
    Next,
    Previous,
    /// In milliseconds from the beginning.
    Jump(u64),
    /// In milliseconds from here, backwards if negative.
    Skip(i64),
}

const NUMBERS: [&str; 13] = [
    "zero", "one", "two", "three", "four", "five", "six", "seven", "eight", "nine", "ten",
    "eleven", "twelve",
];

/// What the sentence means, if it is about music. While nothing is open,
/// "pause" and the like can mean something else.
pub fn wish(text: &str, is_open: bool) -> Option<Wish> {
    let plain: String = text
        .chars()
        .filter(|letter| letter.is_alphanumeric() || matches!(letter, ' ' | ':'))
        .flat_map(char::to_lowercase)
        .collect();
    let words = plain.split_whitespace();
    let words: Vec<&str> = words.filter(|&word| word != "please").collect();
    let is_named = |word: &str| matches!(word, "music" | "song" | "track" | "player");
    let fixed = match words[..] {
        ["music" | "player"]
        | ["play", "music"]
        | ["play", "some" | "my" | "the", "music"]
        | ["open" | "show" | "start", "music" | "player"]
        | [
            "open" | "show" | "start",
            "my" | "the",
            "music" | "player" | "songs",
        ] => Some(Wish::Show),
        ["pause" | "stop", what] | ["pause" | "stop", "the" | "this", what] if is_named(what) => {
            Some(Wish::Pause)
        }
        ["continue" | "resume", what] | ["continue" | "resume", "the" | "this", what]
            if is_named(what) =>
        {
            Some(Wish::GoOn)
        }
        ["next", what] | ["play", "the", "next", what] | ["play", "next", what]
            if is_named(what) =>
        {
            Some(Wish::Next)
        }
        ["previous" | "last", what] | ["play", "the", "previous" | "last", what]
            if is_named(what) =>
        {
            Some(Wish::Previous)
        }
        _ => None,
    };
    if fixed.is_some() || !is_open {
        return fixed.or_else(|| named(&words));
    }
    match words[..] {
        ["pause"] => Some(Wish::Pause),
        ["go", "on"] | ["continue"] | ["resume"] | ["play"] => Some(Wish::GoOn),
        ["next"] => Some(Wish::Next),
        ["previous"] => Some(Wish::Previous),
        ["jump" | "go" | "skip", "to", ref place @ ..] => match place {
            ["the", "beginning" | "start"] => Some(Wish::Jump(0)),
            _ => span(place).map(Wish::Jump),
        },
        ["jump" | "go" | "skip", way, ref by @ ..] => {
            let by = i64::try_from(span(by)?).ok()?;
            match way {
                "back" | "backwards" => Some(Wish::Skip(-by)),
                "forward" | "ahead" | "forwards" => Some(Wish::Skip(by)),
                _ => None,
            }
        }
        _ => named(&words),
    }
}

fn named(words: &[&str]) -> Option<Wish> {
    match words {
        ["play", name @ ..] if !name.is_empty() => Some(Wish::Play(name.join(" "))),
        _ => None,
    }
}

/// Such as "minute three", "2 minutes 30 seconds", "1:30".
fn span(words: &[&str]) -> Option<u64> {
    const MOST: u64 = 100_000;
    let number = |word: &str| -> Option<u64> {
        let written = NUMBERS.iter().position(|&number| number == word);
        let value = written.map(|value| value as u64).or(word.parse().ok())?;
        (value <= MOST).then_some(value)
    };
    let unit = |word: &str| match word {
        "hour" | "hours" => Some(3600),
        "minute" | "minutes" => Some(60),
        "second" | "seconds" => Some(1),
        _ => None,
    };
    if let [clock] = words
        && clock.contains(':')
    {
        let mut seconds = 0;
        for part in clock.split(':') {
            seconds = seconds * 60 + number(part)?;
        }
        return (seconds <= MOST).then_some(seconds * 1000);
    }
    let mut seconds = 0;
    let words: Vec<&str> = words
        .iter()
        .copied()
        .filter(|&word| word != "and")
        .collect();
    if words.is_empty() || !words.len().is_multiple_of(2) {
        return None;
    }
    for pair in words.chunks(2) {
        let (value, factor) = match (number(pair[0]), number(pair[1])) {
            (Some(value), None) => (value, unit(pair[1])?),
            (None, Some(value)) => (value, unit(pair[0])?),
            _ => return None,
        };
        seconds += value * factor;
    }
    Some(seconds * 1000)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sentences_about_music_are_understood() {
        for text in ["music", "Play music!", "show my music", "Open the player."] {
            assert_eq!(wish(text, false), Some(Wish::Show), "{text}");
        }
        for text in ["pause", "Pause the music", "stop the music, please"] {
            assert_eq!(wish(text, true), Some(Wish::Pause), "{text}");
        }
        for (text, to) in [
            ("jump to minute three", 180_000),
            ("Go to 1:30", 90_000),
            ("skip to 1:02:03", 3_723_000),
            ("jump to 2 minutes and 5 seconds", 125_000),
            ("go to the beginning", 0),
        ] {
            assert_eq!(wish(text, true), Some(Wish::Jump(to)), "{text}");
        }
        let back = wish("jump back 10 seconds", true);
        assert_eq!(back, Some(Wish::Skip(-10_000)));
        let forward = wish("skip ahead one minute", true);
        assert_eq!(forward, Some(Wish::Skip(60_000)));
        assert_eq!(wish("next song", true), Some(Wish::Next));
        let name = Wish::Play("blue in green".into());
        assert_eq!(wish("Play Blue in Green", false), Some(name));
    }

    #[test]
    fn other_sentences_go_to_the_model() {
        for text in [
            "",
            "pause",
            "continue",
            "next",
            "what is music?",
            "go to 1:30",
            "stop the pump",
            "jump",
        ] {
            assert_eq!(wish(text, false), None, "{text}");
        }
        for text in [
            "jump to conclusions",
            "go to bed",
            "jump to minute",
            "go to minute 99999999999999999999",
            "go to 1:x",
            "skip back",
            "stop the pump",
        ] {
            assert_eq!(wish(text, true), None, "{text}");
        }
    }
}
