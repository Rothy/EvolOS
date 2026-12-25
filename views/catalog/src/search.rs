//! Finds the few views that a wish could mean. The model chooses among them.

use alloc::{string::String, vec, vec::Vec};
use evolos_views::Ready;

use crate::{Catalog, Entry};

/// A small model reads about as many without getting lost.
const MOST: usize = 4;

/// Views with a smaller part of the best score only have a word in common.
const SHARE: f32 = 0.35;

/// Different words of a wish that count.
const MOST_WORDS: usize = 60;

/// They say nothing about what somebody wants.
const EMPTY_WORDS: &str = "a an and are as at be build by can create for from give have how i in is \
    it make me my need of on one or please show so some something that the this to tool view want \
    way what which who with would you app application program der die das dem den des ein eine \
    einen einem einer ich du mir mich mein meine meinen und oder mit fur von zu zum zur im ist bau \
    baue bauen mach mache erstelle brauche mochte will bitte auf aus wie was kann werkzeug ansicht";

impl Catalog {
    /// The best one comes first. Without a word in common there is none.
    pub fn find(&self, wish: &str) -> Vec<Ready> {
        let mut scores = vec![0.0f32; self.all.len()];
        for word in words(wish).into_iter().take(MOST_WORDS) {
            let likeness = self.all.iter().map(|one| one.keys.likeness(&word));
            let likeness: Vec<f32> = likeness.collect();
            let count = likeness.iter().filter(|one| **one > 0.0).count();
            let rarity = libm::log2f(1.0 + scores.len() as f32 / count.max(1) as f32);
            for (score, one) in scores.iter_mut().zip(likeness) {
                *score += one * rarity;
            }
        }
        let best = scores.iter().copied().fold(0.0, f32::max);
        let mut found: Vec<(f32, &Entry)> = scores
            .into_iter()
            .zip(&self.all)
            .filter(|(score, _)| *score > 0.0 && *score >= best * SHARE)
            .collect();
        found.sort_by(|(one, _), (other, _)| other.total_cmp(one));
        let found = found.into_iter().take(MOST);
        found.filter_map(|(_, entry)| entry.ready()).collect()
    }
}

pub(crate) struct Keys {
    /// What people call the view.
    main: Vec<String>,
    /// What the sentence about it says.
    about: Vec<String>,
}

impl Keys {
    pub fn of(ready: &Ready) -> Keys {
        Keys {
            main: ready.words.iter().flat_map(|one| words(one)).collect(),
            about: words(&ready.about),
        }
    }

    fn likeness(&self, word: &str) -> f32 {
        let best = |all: &[String]| {
            let all = all.iter().map(|one| likeness(one, word));
            all.fold(0.0, f32::max)
        };
        best(&self.main).max(best(&self.about) * 0.5)
    }
}

/// 1 for the same word, less if one begins or ends with the other, as in
/// "split" and "splitting" or "Rechnung" and "Restaurantrechnung".
fn likeness(one: &str, other: &str) -> f32 {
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

fn words(text: &str) -> Vec<String> {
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
        let says_nothing = EMPTY_WORDS.split_whitespace().any(|empty| empty == plain);
        if !plain.is_empty() && !says_nothing && !words.contains(&plain) {
            words.push(plain);
        }
    }
    words
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Added, VERSION};

    fn catalog() -> Catalog {
        let entry = |id: &str, about: &str, words: &str| {
            format!(
                r#""{id}":{{"about":"{about}","words":["{words}"],"fill in":{{}},
                "view":{{"title":"T","values":{{}},"content":[{{"text":"x"}}]}}}}"#
            )
        };
        let views = [
            entry("tip", "Splits a bill among people", "Rechnung teilen"),
            entry("rent", "Splits the rent among people", "Miete"),
            entry("sheep", "Counts sheep", "Schäfchen"),
            entry("cows", "Counts cows", "Kühe"),
            entry("goats", "Counts goats", "Ziegen"),
            entry("hens", "Counts hens", "Hühner"),
            entry("ducks", "Counts ducks", "Enten"),
        ];
        let mut catalog = Catalog { all: Vec::new() };
        let views = views.join(",");
        let file = format!(r#"{{"version":{VERSION},"views":{{{views}}}}}"#);
        assert_eq!(catalog.add(&file), Added::Yes);
        catalog
    }

    #[test]
    fn a_wish_finds_what_it_names() {
        let catalog = catalog();
        for (wish, expected) in [
            ("Please split the bill for me!", "tip"),
            ("RESTAURANTRECHNUNG", "tip"),
            ("wie teilen wir die miete?", "rent"),
            ("schafchen", "sheep"),
            ("one hen, two hens", "hens"),
            ("Kühe", "cows"),
        ] {
            assert_eq!(catalog.find(wish)[0].id, expected, "{wish}");
        }
    }

    #[test]
    fn only_a_few_that_fit_are_found() {
        let catalog = catalog();
        for wish in [
            "",
            "?!",
            "please build me a view",
            "weather in Leeds",
            "cat",
        ] {
            assert!(catalog.find(wish).is_empty(), "{wish}");
        }
        assert_eq!(catalog.find("counts").len(), MOST);
        let found = catalog.find("Rechnung teilen, bill, among");
        assert_eq!(found.len(), 1, "a single common word is not enough");
    }
}
