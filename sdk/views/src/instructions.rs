//! What a model has to know before it writes a view.

use alloc::{format, string::String};

/// Comes before the wish of the user, or as the system message.
pub const INSTRUCTIONS: &str = include_str!("instructions.txt");

/// Comes before a wish that changes the view with this description.
pub fn about_open_view(description: &str) -> String {
    format!(
        "This view is open:\n{description}\nWrite it again as a whole, with only this change:\n"
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        Guide, check,
        format::{
            ALERTS, BUTTONS, CALCULATIONS, CHOICES, ELEMENTS, ICONS, LIST_ACTIONS, PARTS, SUMMARIES,
        },
    };

    fn names<'a>(text: &'a str, start: &str, end: &str) -> Vec<&'a str> {
        let pieces = text.split(start).skip(1);
        pieces
            .filter_map(|piece| piece.split_once(end))
            .map(|(name, _)| name)
            .collect()
    }

    /// Everything before a bracket, such as `round` in `round(x, 2)`.
    fn calls(text: &str) -> Vec<&str> {
        let ends = text.match_indices('(').map(|(end, _)| &text[..end]);
        ends.map(|text| {
            let is_name = |letter: char| letter.is_ascii_alphanumeric();
            &text[text.trim_end_matches(is_name).len()..]
        })
        .filter(|name| !name.is_empty())
        .collect()
    }

    #[test]
    fn they_name_everything_there_is() {
        let has = |text: &str| assert!(INSTRUCTIONS.contains(text), "{text}");
        for part in PARTS {
            has(&format!("\n\"{}\": ", part.name));
        }
        for element in &ELEMENTS {
            has(&format!("{{\"{}\":", element.name));
            for property in element.all_properties() {
                has(&format!("\"{}\":", property.name));
            }
        }
        let words: Vec<&str> = INSTRUCTIONS
            .split(|letter: char| !letter.is_ascii_alphanumeric())
            .collect();
        let functions = CALCULATIONS.iter().map(|one| one.name);
        let all = functions
            .chain(SUMMARIES.iter().map(|one| one.name))
            .chain(LIST_ACTIONS)
            .chain(ALERTS.iter().chain(CHOICES).copied());
        for name in all {
            assert!(words.contains(&name), "{name}");
        }
    }

    #[test]
    fn they_name_nothing_else() {
        let elements = &INSTRUCTIONS[INSTRUCTIONS.find("Elements that").unwrap()..];
        for name in names(elements, "{\"", "\":") {
            let is_known = ELEMENTS.iter().any(|one| one.name == name);
            assert!(is_known || name == "tab" || name == "Name", "{name}");
        }
        for name in names(elements, ",\"", "\":") {
            let mut properties = ELEMENTS.iter().flat_map(|one| one.all_properties());
            assert!(properties.any(|one| one.name == name), "{name}");
        }
        for name in names(elements, "\"look\":\"", "\"") {
            assert!([ALERTS, BUTTONS, CHOICES].concat().contains(&name));
        }
        for name in names(elements, "\"icon\":\"", "\"") {
            assert!(ICONS.contains(&name));
        }
        for name in calls(INSTRUCTIONS) {
            let is_known = CALCULATIONS.iter().any(|one| one.name == name)
                || SUMMARIES.iter().any(|one| one.name == name)
                || LIST_ACTIONS.contains(&name);
            assert!(is_known, "{name}");
        }
    }

    #[test]
    fn their_example_is_valid() {
        let example = INSTRUCTIONS
            .lines()
            .find(|line| line.starts_with("{\"title\""))
            .unwrap();
        check(example).unwrap();
        let mut guide = Guide::new();
        assert!(guide.add(example.as_bytes()));
        assert!(guide.is_complete());
    }

    #[test]
    fn the_statements_and_calculations_are_valid() {
        let after = |start: &str| {
            let line = INSTRUCTIONS.lines().find_map(|one| one.strip_prefix(start));
            line.unwrap()
        };
        let view = |content: &str| {
            format!(
                r#"{{"title":"T","values":{{"x":1,"y":2,"done":false,"name":"","text":"","list":[{{"x":1,"field":2}}]}},"content":[{content}]}}"#
            )
        };
        let statements = after("STATEMENTS: ").replace("; list.remove(item)", "");
        let statements = statements.replace("; item.field = 5", "");
        check(&view(&format!(
            r#"{{"button":"B","do":"{statements}"}},{{"list":"list","content":[{{"button":"R","do":"item.field = 5; list.remove(item)"}}]}}"#
        )))
        .unwrap();
        for call in [
            "round(x, 2)",
            "contains(text, 'a')",
            "count(list)",
            "count(list, item.x > 3)",
            "sum(list, item.x)",
            "minutes(65)",
            "time(now)",
            "x > 3 ? 'yes' : 'no'",
            "list[0].field",
        ] {
            assert!(after("Functions: ").contains(call), "{call}");
            check(&view(&format!(r#"{{"text":"{{{call}}}"}}"#))).unwrap();
        }
    }
}
