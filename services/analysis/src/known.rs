//! What others found out about old devices. It comes with EvolOS, so nobody has
//! to begin again and no search says which device a person has.

use alloc::{string::String, vec::Vec};

/// The name and everything in the folder of each device.
static ALL: &[(&str, &str)] = include!(concat!(env!("OUT_DIR"), "/known.rs"));

/// The device that these words of a person or of the model fit best.
pub fn known(words: &str) -> Option<&'static str> {
    let words = words_of(words);
    let fits = |name: &str| {
        let name = words_of(name);
        let same = words.iter().filter(|word| name.contains(word));
        // A number such as E1526 says it alone, a word such as "gateway" does not.
        same.map(|word| if is_number(word) { 2 } else { 1 })
            .sum::<usize>()
    };
    let best = ALL.iter().max_by_key(|(name, _)| fits(name))?;
    (fits(best.0) >= 2).then_some(best.1)
}

fn is_number(word: &str) -> bool {
    word.len() >= 4 && word.contains(|letter: char| letter.is_ascii_digit())
}

/// Without accents, because people write Tradfri and Trådfri.
fn words_of(text: &str) -> Vec<String> {
    let plain = |letter: char| match letter {
        'å' | 'ä' | 'á' | 'à' | 'â' => 'a',
        'ö' | 'ó' | 'ô' | 'ø' => 'o',
        'ü' | 'ú' => 'u',
        'é' | 'è' | 'ê' => 'e',
        _ => letter,
    };
    let text: String = text
        .chars()
        .flat_map(char::to_lowercase)
        .map(plain)
        .collect();
    let mut words: Vec<String> = text
        .split(|letter: char| !letter.is_alphanumeric())
        .filter(|word| !word.is_empty())
        .map(Into::into)
        .collect();
    words.sort();
    words.dedup();
    words
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn people_find_their_device() {
        let starts = |words: &str, name: &str| {
            known(words).is_some_and(|text| text.starts_with(&std::format!("# {name}")))
        };
        for words in [
            "IKEA Tradfri Gateway",
            "trådfri gateway",
            "E1526",
            "ein altes Gateway von Ikea",
        ] {
            assert!(starts(words, "IKEA Trådfri gateway"), "{words}");
        }
        assert!(starts(
            "Teufel Raumfeld Connector 2",
            "Raumfeld Connector 2"
        ));
        for words in ["", "gateway", "my old gateway", "a camera", "2"] {
            assert_eq!(known(words), None, "{words}");
        }
    }

    #[test]
    fn it_fits_into_a_question() {
        for (name, text) in ALL {
            assert!(text.len() < 16 << 10, "{name}");
        }
    }
}
