//! Compares words, for whoever looks up what somebody wrote. It understands
//! nothing, so what should be found needs the words that people use.
#![cfg_attr(not(test), no_std)]

extern crate alloc;

use alloc::{string::String, vec::Vec};

/// 1 for the same word, less if one begins or ends with the other, as in
/// "split" and "splitting" or "Rechnung" and "Restaurantrechnung".
pub fn likeness(one: &str, other: &str) -> f32 {
    const SHORTEST: usize = 4;
    if one == other {
        return 1.0;
    }
    let (short, long) = if one.len() < other.len() {
        (one, other)
    } else {
        (other, one)
    };
    let is_part = short.len() >= SHORTEST && (long.starts_with(short) || long.ends_with(short));
    if is_part { 0.7 } else { 0.0 }
}

/// Each word once, in small letters, without accents and the "s" at the end.
pub fn words(text: &str) -> Vec<String> {
    let mut words: Vec<String> = Vec::new();
    for word in text.split(|letter: char| !letter.is_alphanumeric()) {
        let mut plain = String::new();
        for letter in word.chars().flat_map(char::to_lowercase) {
            match letter {
                'ä' | 'à' | 'á' | 'â' => plain.push('a'),
                'ö' | 'ó' | 'ô' => plain.push('o'),
                'ü' | 'ú' | 'û' => plain.push('u'),
                'é' | 'è' | 'ê' => plain.push('e'),
                'ß' => plain.push_str("ss"),
                other => plain.push(other),
            }
        }
        // "bills" and "bill", "timers" and "timer".
        if plain.len() > 4 && plain.ends_with('s') && !plain.ends_with("ss") {
            plain.pop();
        }
        if !plain.is_empty() && !words.contains(&plain) {
            words.push(plain);
        }
    }
    words
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn words_are_what_people_mean_by_them() {
        assert_eq!(
            words("Split BILLS, bills & Käse!"),
            ["split", "bill", "kase"]
        );
        assert!(words(" ?!").is_empty());
    }

    #[test]
    fn words_with_the_same_beginning_or_end_are_alike() {
        assert_eq!(likeness("bill", "bill"), 1.0);
        for (one, other) in [("split", "splitting"), ("restaurantrechnung", "rechnung")] {
            let alike = likeness(one, other);
            assert!(alike > 0.0 && alike < 1.0, "{one}");
        }
        for (one, other) in [("car", "care"), ("bill", "tip"), ("", "bill")] {
            assert_eq!(likeness(one, other), 0.0, "{one}");
        }
    }
}
