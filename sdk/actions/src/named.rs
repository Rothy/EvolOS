//! Finds the thing that somebody means by its name, for every view that lists some.

use alloc::{string::String, vec::Vec};

/// "Qwen 3 8b" means "Qwen3-8B".
fn compact(name: &str) -> String {
    let letters = name.chars().filter(|letter| letter.is_alphanumeric());
    letters.flat_map(char::to_lowercase).collect()
}

/// Why [`the_one`] found nothing.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Missed {
    Nothing,
    /// How a person sees them.
    Several(Vec<String>),
}

/// Something that can be found, its name, and how a person sees it.
pub struct Named<T> {
    pub it: T,
    pub name: String,
    pub shown: String,
}

/// Whether a person means the same with both names. Spaces and large letters are no difference.
pub fn is_same_name(one: &str, other: &str) -> bool {
    let one = compact(one);
    !one.is_empty() && one == compact(other)
}

/// The one with this name, or else the only one whose name has it inside.
pub fn the_one<T>(
    all: impl Iterator<Item = Named<T>>,
    wanted: &str,
) -> Result<(T, String), Missed> {
    let (raw, wanted) = (wanted.trim(), compact(wanted));
    let is_same = |one: &Named<T>| one.name == raw && !raw.is_empty();
    let is_like = |one: &Named<T>| !wanted.is_empty() && compact(&one.name) == wanted;
    let has = |one: &Named<T>| !wanted.is_empty() && compact(&one.name).contains(&wanted);
    let mut all: Vec<Named<T>> = all.filter(|one| is_same(one) || has(one)).collect();
    if all.iter().any(is_same) {
        all.retain(is_same);
    } else if all.iter().any(is_like) {
        all.retain(is_like);
    }
    match all.len() {
        0 => Err(Missed::Nothing),
        1 => {
            let one = all.remove(0);
            Ok((one.it, one.shown))
        }
        _ => Err(Missed::Several(
            all.into_iter().map(|one| one.shown).collect(),
        )),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_name_has_to_be_clear() {
        let called = |names: &[&str], wanted| {
            let all = names.iter().enumerate();
            let all = all.map(|(it, name)| Named {
                it,
                name: (*name).into(),
                shown: format!("The {name}"),
            });
            the_one(all, wanted)
        };
        let lamps = ["Lamp", "Garden lamp", "Garden Lamp", "garden-door"];
        for (wanted, expected) in [
            ("Lamp", 0),
            ("lamp", 0),
            ("garden door", 3),
            ("DOOR", 3),
            // The same but for a large letter.
            ("Garden Lamp", 2),
        ] {
            let found = called(&lamps, wanted).unwrap();
            assert_eq!(found, (expected, format!("The {}", lamps[expected])));
        }
        for wanted in ["", "?", "Window"] {
            assert_eq!(called(&lamps, wanted), Err(Missed::Nothing));
        }
        let all = lamps[1..]
            .iter()
            .map(|name| format!("The {name}"))
            .collect();
        assert_eq!(called(&lamps, "garden"), Err(Missed::Several(all)));
    }
}
