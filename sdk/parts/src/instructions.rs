//! What a model gets to read.

use alloc::{format, string::String};

use crate::{Parts, Problem};

/// Explains the format. Goes before the wish.
pub const INSTRUCTIONS: &str = include_str!("instructions.txt");

const CHANGED_ONLY: &str = "Answer only with the parts that change, each after its own `===` line \
and complete, because it replaces the old one. A part that you leave out stays as it is.";

/// Goes before a wish that changes an open view, after [`INSTRUCTIONS`]. The
/// answer may hold only the parts that change. [`Parts::changed_by`] puts them
/// in place.
pub fn about_open(parts: &Parts) -> String {
    format!(
        "THE TOOL THAT IS OPEN\n\n{}\nThe user wants to change it. {CHANGED_ONLY} Keep everything \
         else about the tool. If the user wants something different altogether, answer with a \
         new tool in all its parts.\n",
        parts.write()
    )
}

/// Asks the model to correct its answer. Again only the changed parts.
pub fn repair(problems: &[Problem]) -> String {
    let mut text = String::from("The tool does not work yet:\n\n");
    for problem in problems {
        text += &format!("- {problem}\n");
    }
    text + "\nCorrect this, and look for the same mistakes in other places. " + CHANGED_ONLY + "\n"
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{begun, check};

    fn example() -> Parts {
        let (_, example) = INSTRUCTIONS.split_once("only for the form:\n").unwrap();
        Parts::read(example).unwrap()
    }

    #[test]
    fn the_example_works() {
        let checked = check(&example()).unwrap();
        assert_eq!(checked.title(), "Shelves");
        assert_eq!(begun(&example().write()).processes, 2);
    }

    #[test]
    fn it_stays_short() {
        assert!(INSTRUCTIONS.len() < 7_200, "{}", INSTRUCTIONS.len());
        assert!(!INSTRUCTIONS.contains(['\u{2014}', '\u{2013}', '\r']));
    }

    #[test]
    fn a_change_brings_the_open_parts() {
        let text = about_open(&example());
        assert!(text.contains(&example().write()));
    }

    #[test]
    fn a_correction_names_all_problems() {
        let text = repair(&[
            Problem::new("element box", Some(3), "`b` is unknown."),
            Problem::new("processes", None, "Nothing works."),
        ]);
        assert!(text.contains("- element box, line 3: `b` is unknown.\n"));
        assert!(text.contains("- processes: Nothing works.\n"));
    }
}
