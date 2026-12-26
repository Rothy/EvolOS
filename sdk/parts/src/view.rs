//! Reads the part `view` with its elements.

use alloc::{format, rc::Rc, string::String, vec::Vec};
use evolos_script::{
    Statements,
    json::{Json, What as Is},
};

use crate::{
    description::{
        Board, Calc, Code, Column, Element, Every, Field, Options, Range, Shape, Thing, View, What,
    },
    reader::{Fields, Reader, short},
    things::{self, thing},
    tidy::apart,
};

pub const KINDS: &[&str] = &[
    "heading", "text", "note", "big", "badge", "alert", "facts", "progress", "divider", "button",
    "input", "number", "slider", "checkbox", "switch", "choice", "table", "chart", "row", "column",
    "panel", "section", "tabs", "each", "element", "board",
];
const LOOKS: &[&str] = &["normal", "main", "danger"];
const ALERTS: &[&str] = &["info", "good", "warning", "error"];
const CHOICES: &[&str] = &["buttons", "radio", "menu"];
const KEYS: &[&str] = &[
    "left",
    "right",
    "up",
    "down",
    "space",
    "enter",
    "escape",
    "backspace",
];
/// A program that repeats more often only costs power.
const SHORTEST: f64 = 0.02;

/// The names in `values`.
pub fn values(json: &Json) -> Vec<String> {
    let names = |json: &Json| match &json.what {
        Is::Object(entries) => entries.iter().map(|(name, _)| name.clone()).collect(),
        _ => Vec::new(),
    };
    json.get("values").map(names).unwrap_or_default()
}

pub fn view(reader: &mut Reader, json: &Json) -> View {
    let Some(fields) = reader.fields(json) else {
        return View::default();
    };
    let title = match fields.get("title").map(|json| &json.what) {
        Some(Is::Text(text)) if !title(text).is_empty() => title(text).into(),
        _ => {
            reader.wrong(fields.line, "The view needs a \"title\".");
            String::new()
        }
    };
    let icon = match fields.get("icon").map(|json| &json.what) {
        Some(Is::Text(icon)) => icon.trim().into(),
        _ => String::new(),
    };
    let values = match fields.get("values") {
        None => Vec::new(),
        Some(values) => match &values.what {
            Is::Object(entries) => entries.clone(),
            _ => {
                reader.wrong(values.line, "\"values\" needs an object.");
                Vec::new()
            }
        },
    };
    let start = reader.maybe_code(fields.get("start"));
    let every = fields.get("every");
    let every = every.map(|json| reader.items(json, self::every));
    let keys = fields.get("keys").map(|json| keys(reader, json));
    let content = match fields.get("content") {
        Some(_) => content(reader, fields.get("content")),
        None => {
            reader.wrong(fields.line, "The view needs a \"content\".");
            Vec::new()
        }
    };
    let width = fields.get("width").map(|json| &json.what);
    let is_wide = matches!(width, Some(Is::Text(width)) if width == "wide");
    reader.end("The view", &fields);
    View {
        title,
        icon,
        values,
        start,
        every: every.unwrap_or_default(),
        keys: keys.unwrap_or_default(),
        content,
        is_wide,
    }
}

/// The title is a name, so it has no calculations.
pub fn title(text: &str) -> &str {
    let Some((before, rest)) = text.split_once('{') else {
        return text.trim();
    };
    let after = rest.rsplit('}').next().unwrap_or("");
    let is_joint = |letter: char| !letter.is_alphanumeric() && !")!?".contains(letter);
    let parts = [before, after].map(|part| part.trim_end_matches(is_joint).trim_start());
    if parts[0].is_empty() {
        parts[1]
    } else {
        parts[0]
    }
}

fn every(reader: &mut Reader, json: &Json) -> Option<Every> {
    let fields = reader.fields(json)?;
    let seconds = match reader.maybe_calc(fields.get("seconds")) {
        Some(Calc::Number(number)) => Calc::Number(number.max(SHORTEST)),
        Some(seconds) => seconds,
        None => Calc::Number(1.0),
    };
    let condition = reader.maybe_calc(fields.get("if"));
    let code = reader.maybe_code(fields.get("do"));
    if fields.get("do").is_none() {
        reader.wrong(json.line, "\"every\" needs \"do\".");
    }
    reader.end("`every`", &fields);
    Some(Every {
        seconds,
        condition,
        code: code?,
    })
}

fn keys(reader: &mut Reader, json: &Json) -> Vec<(String, Rc<Code<Statements>>)> {
    let Is::Object(entries) = &json.what else {
        reader.wrong(json.line, "\"keys\" needs an object of keys and code.");
        return Vec::new();
    };
    let mut keys = Vec::new();
    for (name, code) in entries {
        let key = key_name(name);
        if key.is_none() {
            let text = format!(
                "There is no key `{name}`. Use letters, digits or: {}.",
                KEYS.join(", ")
            );
            reader.hint(code.line, text);
        }
        let code = reader.code(code);
        keys.extend(key.zip(code));
    }
    keys
}

/// Accepts the names of browsers too.
pub fn key_name(name: &str) -> Option<String> {
    if name == " " {
        return Some("space".into());
    }
    let name = name.trim().to_lowercase();
    let name = name.strip_prefix("arrow").unwrap_or(&name);
    let name = match name {
        "esc" => "escape",
        "return" => "enter",
        _ => name,
    };
    (KEYS.contains(&name) || name.chars().count() == 1).then(|| name.into())
}

fn element(reader: &mut Reader, json: &Json) -> Option<Element> {
    let number = reader.number();
    if let Is::Text(_) = &json.what {
        return Some(Element {
            line: json.line,
            number,
            condition: None,
            what: What::Text(reader.text(json)),
        });
    }
    let fields = reader.fields(json)?;
    let Some((kind, value)) = fields.kind(KINDS) else {
        let is_thing = fields.kind(things::KINDS).is_some();
        let text = if is_thing {
            format!(
                "{} is a thing. Put it into the content of a \"board\".",
                short(json)
            )
        } else {
            format!(
                "{} is no element. There are: {}.",
                short(json),
                KINDS.join(", ")
            )
        };
        reader.wrong(json.line, text);
        return None;
    };
    let (condition, what) = if kind == "each" {
        let across = reader.maybe_calc(fields.get("across"));
        let (each, condition, content) = reader.each(value, &fields, |reader| {
            content(reader, fields.get("content"))
        })?;
        let what = What::Each {
            each,
            across,
            content,
        };
        (condition, Some(what))
    } else {
        let condition = reader.maybe_calc(fields.get("if"));
        (condition, what(reader, kind, value, &fields))
    };
    reader.end(&format!("`{kind}`"), &fields);
    Some(Element {
        line: json.line,
        number,
        condition,
        what: what?,
    })
}

fn content(reader: &mut Reader, json: Option<&Json>) -> Vec<Element> {
    let Some(json) = json else {
        return Vec::new();
    };
    let apart = apart(json, KINDS);
    reader.items(apart.as_ref().unwrap_or(json), element)
}

fn what(reader: &mut Reader, kind: &str, value: &Json, fields: &Fields) -> Option<What> {
    let look = |reader: &mut Reader, words| reader.word(fields.get("look"), words);
    Some(match kind {
        "heading" => What::Heading(reader.text(value)),
        "text" => What::Text(reader.text(value)),
        "note" => What::Note(reader.text(value)),
        "big" => What::Big(reader.text(value)),
        "badge" => What::Badge(reader.text(value)),
        "alert" => What::Alert {
            text: reader.text(value),
            look: look(reader, ALERTS),
        },
        "facts" => What::Facts(pairs(reader, value)),
        "progress" => What::Progress {
            amount: reader.calc(value)?,
            max: reader.maybe_calc(fields.get("max")),
        },
        "divider" => What::Divider,
        "button" => What::Button {
            label: reader.text(value),
            look: look(reader, LOOKS),
            code: needed(reader, fields, "do").and_then(|json| reader.code(json))?,
        },
        "input" => What::Input {
            lines: match fields.get("lines").map(|json| &json.what) {
                Some(Is::Number(lines)) => lines.clamp(1.0, 20.0) as u8,
                _ => 1,
            },
            field: field(reader, value, fields)?,
        },
        "number" => What::Number {
            range: range(reader, fields),
            field: field(reader, value, fields)?,
        },
        "slider" => What::Slider {
            range: range(reader, fields),
            field: field(reader, value, fields)?,
        },
        "checkbox" => What::Checkbox(field(reader, value, fields)?),
        "switch" => What::Switch(field(reader, value, fields)?),
        "choice" => What::Choice {
            options: match needed(reader, fields, "options")? {
                Json {
                    what: Is::List(options),
                    ..
                } => Options::Texts(options.iter().map(|text| reader.text(text)).collect()),
                json => Options::Calc(reader.calc(json)?),
            },
            look: look(reader, CHOICES),
            field: field(reader, value, fields)?,
        },
        "table" => {
            let columns = needed(reader, fields, "columns")?;
            let (rows, columns) = rows(reader, value, fields, |reader| {
                Some(self::columns(reader, columns))
            })?;
            What::Table { rows, columns }
        }
        "chart" => {
            let label = fields.get("label");
            let amount = needed(reader, fields, "amount")?;
            let (rows, (label, amount)) = rows(reader, value, fields, |reader| {
                Some((reader.maybe_text(label), reader.calc(amount)?))
            })?;
            What::Chart {
                rows,
                label,
                amount,
            }
        }
        "row" => What::Row(content(reader, Some(value))),
        "column" => What::Column(content(reader, Some(value))),
        "panel" => What::Panel(reader.text(value), content(reader, fields.get("content"))),
        "section" => What::Section(reader.text(value), content(reader, fields.get("content"))),
        "tabs" => What::Tabs(reader.items(value, tab)),
        "element" => What::Board(own_element(reader, value, fields)?),
        _ => What::Board(board(reader, value, fields)?),
    })
}

fn needed<'a>(reader: &mut Reader, fields: &Fields<'a>, name: &'static str) -> Option<&'a Json> {
    let json = fields.get(name);
    if json.is_none() {
        reader.wrong(fields.line, format!("\"{name}\" is missing."));
    }
    json
}

fn columns(reader: &mut Reader, json: &Json) -> Vec<Column> {
    let entries = named(reader, json).iter();
    let columns = entries.map(|(name, json)| {
        let cell = match &json.what {
            Is::Text(cell) => cell.trim(),
            _ => "",
        };
        let is_plain = !cell.is_empty() && !cell.contains('{');
        // `item.name` without its braces.
        if is_plain && reader.speaks_of_entry(cell) {
            let braces = Json {
                line: json.line,
                what: Is::Text(["{", cell, "}"].concat()),
            };
            return Column {
                title: reader.text_in(json.line, name),
                cell: reader.text(&braces),
                field: None,
            };
        }
        Column {
            title: reader.text_in(json.line, name),
            cell: reader.text(json),
            field: (is_plain && is_field(name)).then(|| name.clone()),
        }
    });
    columns.collect()
}

fn is_field(name: &str) -> bool {
    let is_part = |letter: char| letter.is_alphanumeric() || matches!(letter, '_' | '$');
    !name.is_empty() && name.chars().all(is_part)
}

fn pairs(reader: &mut Reader, json: &Json) -> Vec<(crate::Text, crate::Text)> {
    let entries = named(reader, json).iter();
    let pairs = entries.map(|(name, json)| (reader.text_in(json.line, name), reader.text(json)));
    pairs.collect()
}

fn named<'a>(reader: &mut Reader, json: &'a Json) -> &'a [(String, Json)] {
    let Is::Object(entries) = &json.what else {
        let text = format!(
            "An object of names and texts is needed, not {}.",
            short(json)
        );
        reader.wrong(json.line, text);
        return &[];
    };
    entries
}

fn field(reader: &mut Reader, value: &Json, fields: &Fields) -> Option<Field> {
    let label = reader.maybe_text(fields.get("label"));
    let code = reader.maybe_code(fields.get("do"));
    Some(Field {
        place: reader.place(value)?,
        label,
        code,
    })
}

fn range(reader: &mut Reader, fields: &Fields) -> Range {
    Range {
        min: reader.maybe_calc(fields.get("min")),
        max: reader.maybe_calc(fields.get("max")),
        step: reader.maybe_calc(fields.get("step")),
    }
}

fn rows<T>(
    reader: &mut Reader,
    value: &Json,
    fields: &Fields,
    read: impl FnOnce(&mut Reader) -> Option<T>,
) -> Option<(Calc, T)> {
    let rows = reader.calc(value)?;
    let entry = match fields.get("as").map(|json| &json.what) {
        Some(Is::Text(name)) => name,
        _ => "item",
    };
    Some((rows, reader.with(&[entry], read)?))
}

fn tab(reader: &mut Reader, json: &Json) -> Option<(crate::Text, Vec<Element>)> {
    let fields = reader.fields(json)?;
    let title = needed(reader, &fields, "tab")?;
    let tab = (reader.text(title), content(reader, fields.get("content")));
    reader.end("A tab", &fields);
    Some(tab)
}

fn board(reader: &mut Reader, value: &Json, fields: &Fields) -> Option<Board> {
    let size = match &value.what {
        Is::List(numbers) if numbers.len() == 2 => {
            [reader.calc(&numbers[0])?, reader.calc(&numbers[1])?]
        }
        _ => {
            reader.wrong(value.line, "\"board\" needs [WIDTH, HEIGHT].");
            return None;
        }
    };
    let background = reader.paint(fields.get("background"));
    let things = fields.get("content");
    let things = things.map(|json| reader.items(&things::whole(json), thing));
    let mut pointer = |name| {
        let json = fields.get(name);
        reader.with(&["x", "y"], |reader| reader.maybe_code(json))
    };
    Some(Board {
        size,
        background,
        is_element: false,
        content: things.unwrap_or_default(),
        down: pointer("down"),
        moved: pointer("move"),
        up: pointer("up"),
    })
}

/// An own element between others is like a board that only holds it.
fn own_element(reader: &mut Reader, value: &Json, fields: &Fields) -> Option<Board> {
    let shape = things::element(reader, value, fields)?;
    let press = reader.maybe_code(fields.get("press"));
    let Shape::Element { element, .. } = shape else {
        return None;
    };
    let thing = Thing {
        press,
        ..Thing::new(value.line, reader.number(), shape)
    };
    Some(Board {
        size: reader.names.elements[element].size.map(Calc::Number),
        background: None,
        is_element: true,
        content: [thing].into(),
        down: None,
        moved: None,
        up: None,
    })
}
