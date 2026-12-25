//! The format as a JSON schema, for models that run elsewhere.

use alloc::{format, string::String, vec::Vec};

use crate::format::{BLOCKS, ELEMENTS, Element, Kind, PARTS, most};

/// Shorter than the checker allows, because some models repeat themselves
/// without end and only a limit stops them.
const TEXT: usize = 300;
const CODE: usize = 600;
const ROWS: usize = 30;

/// A JSON schema that every view fits. It cannot say everything, so the
/// answer still has to pass [`check`](crate::check).
pub fn schema() -> String {
    let single = one_of(&[plain("number"), text(TEXT), plain("boolean")]);
    let row = map(&single);
    let value = one_of(&[
        plain("number"),
        text(TEXT),
        plain("boolean"),
        list(&row, ROWS),
    ]);
    let parts = PARTS.iter().map(|part| {
        let schema = match part.name {
            "title" => text(most::NAME),
            "plan" => text(TEXT),
            "blocks" => blocks(),
            "values" => map(&value),
            "computed" => map(&text(TEXT)),
            "every second" => text(CODE),
            _ => kind(Kind::Content),
        };
        (part.name, part.required, schema)
    });
    let view = object(parts);
    let elements: Vec<String> = ELEMENTS.iter().map(element).collect();
    format!(
        r#"{},"$defs":{{"element":{}}}}}"#,
        view.strip_suffix('}').unwrap_or(&view),
        one_of(&elements)
    )
}

fn element(element: &Element) -> String {
    let main = (element.name, true, kind(element.kind));
    let properties = element
        .all_properties()
        .map(|property| (property.name, property.required, kind(property.kind)));
    object([main].into_iter().chain(properties))
}

fn kind(kind: Kind) -> String {
    match kind {
        Kind::Text => text(TEXT),
        Kind::Expression | Kind::Varying => one_of(&[plain("number"), text(TEXT)]),
        Kind::Statements => text(CODE),
        Kind::Value(_) | Kind::List => text(most::NAME),
        Kind::Number => plain("number"),
        Kind::Options => list(&text(TEXT), most::OPTIONS),
        Kind::One(all) => format!(r#"{{"enum":["{}"]}}"#, all.join("\",\"")),
        Kind::Pairs => map(&text(TEXT)),
        Kind::Amounts => map(&self::kind(Kind::Expression)),
        Kind::Content => list(r##"{"$ref":"#/$defs/element"}"##, ROWS),
        Kind::Tabs => {
            let tab = [
                ("tab", true, text(TEXT)),
                ("content", true, self::kind(Kind::Content)),
            ];
            list(&object(tab), most::TABS)
        }
        Kind::Nothing => plain("boolean"),
    }
}

fn blocks() -> String {
    let block = kind(Kind::One(&BLOCKS));
    format!(r#"{{"type":"array","items":{block}}}"#)
}

pub(crate) fn plain(name: &str) -> String {
    format!(r#"{{"type":"{name}"}}"#)
}

pub(crate) fn text(longest: usize) -> String {
    format!(r#"{{"type":"string","maxLength":{longest}}}"#)
}

fn list(items: &str, most: usize) -> String {
    format!(r#"{{"type":"array","items":{items},"minItems":1,"maxItems":{most}}}"#)
}

fn map(value: &str) -> String {
    format!(r#"{{"type":"object","additionalProperties":{value}}}"#)
}

pub(crate) fn one_of(all: &[String]) -> String {
    format!(r#"{{"anyOf":[{}]}}"#, all.join(","))
}

pub(crate) fn object<'a>(properties: impl IntoIterator<Item = (&'a str, bool, String)>) -> String {
    let mut all = Vec::new();
    let mut required = Vec::new();
    for (name, is_required, schema) in properties {
        all.push(format!(r#""{name}":{schema}"#));
        if is_required {
            required.push(format!(r#""{name}""#));
        }
    }
    format!(
        r#"{{"type":"object","properties":{{{}}},"required":[{}],"additionalProperties":false}}"#,
        all.join(","),
        required.join(",")
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::Value;

    #[test]
    fn it_has_every_element_in_the_right_order() {
        let text = schema();
        let schema: Value = serde_json::from_str(&text).unwrap();
        let elements = schema["$defs"]["element"]["anyOf"].as_array().unwrap();
        assert_eq!(elements.len(), ELEMENTS.len());
        for (one, element) in elements.iter().zip(&ELEMENTS) {
            assert_eq!(one["required"][0], element.name);
            assert!(one["properties"]["if"].is_object());
            assert_eq!(one["additionalProperties"], false);
        }
        let places = PARTS.map(|part| text.find(&format!("\"{}\":", part.name)));
        assert!(places.is_sorted() && places[0].is_some());
        assert_eq!(schema["required"].as_array().unwrap().len(), 6);
    }
}
