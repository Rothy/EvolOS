//! What a model has to know before it writes a view.

use alloc::{format, string::String};

/// Comes before the wish of the user, or as the system message.
pub const INSTRUCTIONS: &str = r#"Build a small tool that works. Answer with one JSON object with these parts in this order:
"title": the name of the tool
"plan": in English, what the user enters and presses, and how each result is calculated from it, with all numbers
"values": what the tool remembers, with start values: numbers, texts, true, false or lists of rows. The first row of a list names the fields. If it is blank, the list starts empty
"computed": results, always calculated from the values, with ? : and never with if
"content": the elements from top to bottom
"every second": STATEMENTS, only if time passes, such as if (on) { x = x + 1 }

Show: {"text":TEXT} and also heading, note, big, badge; {"alert":TEXT,"look":"info|good|warning|error"} {"facts":{"NAME":TEXT}} {"progress":NUMBER,"max":NUMBER} {"divider":true}
Enter: {"number":VALUE,"label":TEXT,"min":0,"max":9,"step":1} {"slider":VALUE,"label":TEXT,"min":0,"max":9} {"input":VALUE,"label":TEXT,"lines":1} {"checkbox":VALUE,"label":TEXT} and also switch; {"choice":VALUE,"label":TEXT,"options":["a","b"],"look":"buttons|radio|menu"}
Press: {"button":TEXT,"do":STATEMENTS,"look":"main|danger","icon":"plus"}
For each row, called item: {"list":LIST,"content":[ELEMENTS],"across":3,"empty":TEXT} {"table":LIST,"columns":{"NAME":"{item.x}"}} {"chart":LIST,"label":"{item.x}","amount":"item.y"}
Groups: {"row":[ELEMENTS]} {"column":[ELEMENTS]} {"card":TEXT,"content":[ELEMENTS]} and also section; {"tabs":[{"tab":TEXT,"content":[ELEMENTS]}]}
Any element can have "if":CONDITION.

STATEMENTS: x = x + 1; done = !done; if (x > 3) { x = 0 } else { x = 1 }; list.push({field: x}); list.remove(item); list.clear(); list.setAll({field: 0}); item.field = 5; x = random(1, 6)
Functions: round(x, 2) fixed(x, 2) floor ceil abs sqrt pow(x, 2) min max number(text) string length upper lower trim contains(text, 'a') count(list, item.x > 3) sum(list, item.x) average(list, item.x) minutes(65) is 1:05, now is the time in seconds, time(now) date(now) days(text), x > 3 ? 'yes' : 'no', list[0].field

{"title":"A","plan":"The user enters x and y and chooses a kind. z is x for the first kind and x + y for the second.","values":{"x":2,"y":5,"kind":"first"},"computed":{"z":"kind == 'first' ? x : x + y"},"content":[{"number":"x","label":"X"},{"number":"y","label":"Y"},{"choice":"kind","label":"Kind","options":["first","second"]},{"big":"{round(z, 2)}"}]}
{"title":"B","plan":"The user enters a name and adds it as a row. Each row can be checked and removed. The checked rows are counted.","values":{"name":"","rows":[{"name":"","on":false}]},"computed":{},"content":[{"input":"name","label":"Name"},{"button":"Add","do":"if (name != '') { rows.push({name: name, on: false}); name = '' }"},{"list":"rows","content":[{"row":[{"checkbox":"item.on","label":"{item.name}"},{"button":"Remove","do":"rows.remove(item)"}]}]},{"text":"{count(rows, item.on)} of {count(rows)}"}]}
{"title":"C","plan":"One of two rows is shown. A button goes to the next row and adds 1 to n.","values":{"at":0,"n":0,"rows":[{"p":"a"},{"p":"b"}]},"computed":{},"content":[{"big":"{rows[at].p}"},{"button":"Next","do":"at = (at + 1) % count(rows); n = n + 1"},{"text":"{n}"}]}

A, B and C only show the form. Now build what the user wants, with names, labels and calculations that fit, in the language of the user."#;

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
        let places = PARTS.map(|part| INSTRUCTIONS.find(&format!("\n\"{}\": ", part.name)));
        assert!(places.iter().all(Option::is_some) && places.is_sorted());
        for element in &ELEMENTS {
            for property in element.all_properties() {
                has(&format!("\"{}\":", property.name));
            }
        }
        let words: Vec<&str> = INSTRUCTIONS
            .split(|letter: char| !letter.is_ascii_alphanumeric())
            .collect();
        let functions = CALCULATIONS.iter().map(|one| one.name);
        let elements = ELEMENTS.iter().map(|one| one.name);
        let all = functions
            .chain(SUMMARIES.iter().map(|one| one.name))
            .chain(elements)
            .chain(LIST_ACTIONS)
            .chain(ALERTS.iter().chain(CHOICES).copied());
        for name in all {
            assert!(words.contains(&name), "{name}");
        }
    }

    #[test]
    fn they_name_nothing_else() {
        let (_, elements) = INSTRUCTIONS.split_once("\nShow: ").unwrap();
        let (elements, _) = elements.split_once("\nSTATEMENTS: ").unwrap();
        for name in names(elements, "{\"", "\":") {
            let is_known = ELEMENTS.iter().any(|one| one.name == name);
            assert!(is_known || name == "tab" || name == "NAME", "{name}");
        }
        for name in names(elements, ",\"", "\":") {
            let mut properties = ELEMENTS.iter().flat_map(|one| one.all_properties());
            assert!(properties.any(|one| one.name == name), "{name}");
        }
        for name in names(elements, "\"look\":\"", "\"") {
            let has_all = |looks: &[&str]| name.split('|').all(|look| looks.contains(&look));
            assert!(
                [ALERTS, BUTTONS, CHOICES].into_iter().any(has_all),
                "{name}"
            );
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
    fn their_examples_are_valid() {
        let is_example = |line: &&str| line.starts_with("{\"title\"");
        let examples: Vec<&str> = INSTRUCTIONS.lines().filter(is_example).collect();
        assert_eq!(examples.len(), 3);
        for example in examples {
            check(example).unwrap();
            let mut guide = Guide::new();
            // The guide wants longer titles.
            let example = example.replacen(":\"", ":\"Title ", 1);
            assert!(guide.add(example.as_bytes()));
            assert!(guide.is_complete());
        }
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
            "pow(x, 2)",
            "contains(text, 'a')",
            "count(list, item.x > 3)",
            "sum(list, item.x)",
            "average(list, item.x)",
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
