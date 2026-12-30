//! Sorts and finds names as a person expects it.

use core::cmp::Ordering;

pub fn small(text: &str) -> impl Iterator<Item = char> {
    text.chars().flat_map(char::to_lowercase)
}

/// Whether these small letters are in a text with letters of any size.
pub fn has_letters(text: &str, word: &str) -> bool {
    text.char_indices().any(|(place, _)| {
        let mut letters = small(&text[place..]);
        word.chars().all(|letter| letters.next() == Some(letter))
    })
}

/// Equal if only the size of the letters is different.
pub fn same_letters(one: &str, two: &str) -> Ordering {
    if one == two {
        Ordering::Equal
    } else {
        small(one).cmp(small(two))
    }
}

/// Sorts "Sensor 2" before "Sensor 10", without a text for each comparison.
pub fn in_order(one: &str, two: &str) -> Ordering {
    if one == two {
        return Ordering::Equal;
    }
    let (mut one, mut two) = (one, two);
    loop {
        let order = match (Piece::next(&mut one), Piece::next(&mut two)) {
            (Some(one), Some(two)) => one.compare(&two),
            (one, two) => return one.is_some().cmp(&two.is_some()),
        };
        if order.is_ne() {
            return order;
        }
    }
}

enum Piece<'a> {
    Letter(char),
    /// Without zeros in front.
    Number(&'a str),
}

impl<'a> Piece<'a> {
    fn next(rest: &mut &'a str) -> Option<Piece<'a>> {
        let first = rest.chars().next()?;
        if !first.is_ascii_digit() {
            *rest = &rest[first.len_utf8()..];
            return Some(Piece::Letter(first));
        }
        let end = rest.find(|letter: char| !letter.is_ascii_digit());
        let (number, after) = rest.split_at(end.unwrap_or(rest.len()));
        *rest = after;
        Some(Piece::Number(number.trim_start_matches('0')))
    }

    fn compare(&self, other: &Piece) -> Ordering {
        match (self, other) {
            (Piece::Letter(one), Piece::Letter(two)) => one.to_lowercase().cmp(two.to_lowercase()),
            (Piece::Number(one), Piece::Number(two)) => (one.len(), one).cmp(&(two.len(), two)),
            (Piece::Letter(one), Piece::Number(_)) => one.cmp(&'0'),
            (Piece::Number(_), Piece::Letter(two)) => '0'.cmp(two),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn numbers_count_and_the_size_of_letters_does_not() {
        let mut names = ["Track 10", "track 2", "Intro", "Track 02b", "9", "10"];
        names.sort_by(|one, two| in_order(one, two));
        assert_eq!(
            names,
            ["9", "10", "Intro", "track 2", "Track 02b", "Track 10"]
        );
        assert!(has_letters("Ein ÜBERBLICK", "über"));
        assert!(!has_letters("Ein Blick", "über"));
        assert_eq!(same_letters("Kitchen", "kitchen"), Ordering::Equal);
    }
}
