//! Reads own elements, and what stands on a board.

use alloc::{borrow::Cow, format, string::String, vec::Vec};
use evolos_script::json::{Json, What as Is};

use crate::{
    description::{Calc, Look, Numbers, OwnElement, Shape, Thing, Writing},
    reader::{Fields, Reader, is_word, short},
    tidy::apart,
};

pub const KINDS: &[&str] = &[
    "rect", "circle", "ellipse", "line", "polygon", "path", "text", "element", "group", "each",
];
const ALIGNS: &[&str] = &["left", "center", "right"];
const LARGEST: f64 = 10_000.0;

/// What others have to know of an own element.
#[derive(Clone, Debug, Default)]
pub struct Signature {
    pub name: String,
    pub takes: Vec<String>,
    pub size: [f64; 2],
    /// Its part could be read.
    pub is_known: bool,
}

impl Signature {
    pub fn read(name: &str, json: &Json) -> Self {
        let list = |name| match json.get(name).map(|json| &json.what) {
            Some(Is::List(items)) => items.as_slice(),
            _ => &[],
        };
        let takes = list("takes").iter().filter_map(|json| match &json.what {
            Is::Text(name) => Some(name.clone()),
            _ => None,
        });
        let size = |at: usize| match list("size").get(at).map(|json| &json.what) {
            Some(Is::Number(number)) => number.clamp(1.0, LARGEST),
            _ => 100.0,
        };
        Signature {
            name: name.into(),
            takes: takes.collect(),
            size: [size(0), size(1)],
            is_known: true,
        }
    }
}

impl Thing {
    pub fn new(line: u32, number: u16, shape: Shape) -> Self {
        Thing {
            line,
            number,
            condition: None,
            shape,
            look: Look::default(),
            press: None,
            drag: None,
            takes_rest: false,
            drop: None,
            key: None,
        }
    }
}

pub fn own_element(reader: &mut Reader, json: &Json, signature: &Signature) -> OwnElement {
    let mut content = Vec::new();
    if let Some(fields) = reader.fields(json) {
        fields.get("takes");
        if fields.get("size").is_none() {
            reader.wrong(json.line, "The element needs \"size\": [WIDTH, HEIGHT].");
        }
        for name in &signature.takes {
            if !is_word(name) {
                reader.wrong(
                    json.line,
                    format!("`{name}` cannot be the name of a parameter."),
                );
            }
        }
        reader.scope.clone_from(&signature.takes);
        match fields.get("content") {
            Some(json) => content = reader.items(&whole(json), thing),
            None => reader.wrong(json.line, "The element needs a \"content\"."),
        }
        reader.end("An own element", &fields);
    }
    OwnElement {
        name: signature.name.clone(),
        takes: signature.takes.clone(),
        size: signature.size,
        content,
    }
}

/// The content of a board or an element, each thing in its own object.
pub fn whole(json: &Json) -> Cow<'_, Json> {
    apart(json, KINDS).map_or(Cow::Borrowed(json), Cow::Owned)
}

pub fn thing(reader: &mut Reader, json: &Json) -> Option<Thing> {
    let fields = reader.fields(json)?;
    let number = reader.number();
    let Some((kind, value)) = fields.kind(KINDS) else {
        let kinds = KINDS.join(", ");
        let text = format!(
            "{} is no thing for a board or an own element. There are: {kinds}.",
            short(json)
        );
        reader.wrong(json.line, text);
        return None;
    };
    let mut thing = if kind == "each" {
        let (each, condition, content) = reader.each(value, &fields, |reader| {
            let content = fields.get("content");
            content
                .map(|json| reader.items(&whole(json), self::thing))
                .unwrap_or_default()
        })?;
        let mut thing = Thing::new(json.line, number, Shape::Each { each, content });
        thing.condition = condition;
        thing
    } else {
        let condition = reader.maybe_calc(fields.get("if"));
        let mut thing = Thing::new(json.line, number, shape(reader, kind, value, &fields)?);
        thing.condition = condition;
        thing
    };
    thing.look = Look {
        fill: reader.paint(fields.get("fill")),
        stroke: reader.paint(fields.get("stroke")),
        thick: reader.maybe_calc(fields.get("thick")),
        opacity: reader.maybe_calc(fields.get("opacity")),
        shadow: reader.maybe_calc(fields.get("shadow")),
    };
    touch(reader, &mut thing, &fields);
    reader.end(&format!("`{kind}`"), &fields);
    Some(thing)
}

/// What the user can do with it.
fn touch(reader: &mut Reader, thing: &mut Thing, fields: &Fields) {
    let (press, drag, drop, key) = (
        fields.get("press"),
        fields.get("drag"),
        fields.get("drop"),
        fields.get("key"),
    );
    let rest = fields.get("with rest");
    if reader.is_element {
        if [press, drag, drop].iter().any(Option::is_some) {
            let text = "An own element only looks. Put \"press\", \"drag\" and \"drop\" beside \
                        {\"element\": …} in the view.";
            reader.wrong(fields.line, text);
        }
        return;
    }
    thing.press = reader.maybe_code(press);
    thing.drag = drag.and_then(|json| reader.any(json));
    thing.takes_rest = rest.is_some_and(|json| json.what != Is::Flag(false));
    thing.drop = reader.with(&["dropped"], |reader| reader.maybe_code(drop));
    thing.key = key.and_then(|json| reader.parameter(json));
}

fn shape(reader: &mut Reader, kind: &str, value: &Json, fields: &Fields) -> Option<Shape> {
    let at = |reader: &mut Reader| {
        let json = fields.get("at")?;
        reader.numbers(json, 2, "X, Y")
    };
    Some(match kind {
        "rect" => Shape::Rect {
            place: reader.numbers(value, 4, "X, Y, WIDTH, HEIGHT")?,
            round: reader.maybe_calc(fields.get("round")),
        },
        "circle" => Shape::Circle(reader.numbers(value, 3, "X, Y, RADIUS")?),
        "ellipse" => Shape::Ellipse(reader.numbers(value, 4, "X, Y, RADIUS_X, RADIUS_Y")?),
        "line" => Shape::Line(reader.numbers(value, 4, "X1, Y1, X2, Y2")?),
        "polygon" => Shape::Polygon(corners(reader, value)?),
        "path" => Shape::Path {
            data: reader.text(value),
            at: at(reader),
        },
        "text" => Shape::Text(Writing {
            text: reader.text(value),
            at: at(reader),
            size: reader.maybe_calc(fields.get("size")),
            align: reader.word(fields.get("align"), ALIGNS),
            is_bold: reader.maybe_calc(fields.get("bold")),
            width: reader.maybe_calc(fields.get("width")),
            lines: reader.maybe_calc(fields.get("lines")),
        }),
        "group" => Shape::Group {
            content: reader.items(&whole(value), thing),
            at: at(reader),
        },
        _ => {
            let at = at(reader);
            match element(reader, value, fields)? {
                Shape::Element { element, with, .. } => Shape::Element { element, with, at },
                other => other,
            }
        }
    })
}

/// Also accepts a list for each corner.
fn corners(reader: &mut Reader, value: &Json) -> Option<Numbers> {
    if let Is::List(items) = &value.what
        && let Some(Is::List(_)) = items.first().map(|item| &item.what)
    {
        let mut numbers = Vec::new();
        for item in items {
            let Numbers::Each(corner) = reader.numbers(item, 2, "X, Y")? else {
                return None;
            };
            numbers.extend(corner);
        }
        return Some(Numbers::Each(numbers));
    }
    reader.numbers(value, 6, "X1, Y1, X2, Y2, X3, Y3")
}

/// An own element with its parameters in the order of `takes`.
pub fn element(reader: &mut Reader, value: &Json, fields: &Fields) -> Option<Shape> {
    let names = reader.names;
    let with = fields.get("with");
    let place = match &value.what {
        Is::Text(name) => names.elements.iter().position(|one| one.name == *name),
        _ => None,
    };
    let Some(element) = place else {
        let text = match &value.what {
            Is::Text(name) => format!("There is no part `=== element {name}`."),
            _ => format!(
                "The name of an own element is needed, not {}.",
                short(value)
            ),
        };
        let others: Vec<&str> = names.elements.iter().map(|one| &*one.name).collect();
        let text = match others.as_slice() {
            [] => text,
            others => format!("{text} There are: {}.", others.join(", ")),
        };
        reader.wrong(value.line, text);
        return None;
    };
    reader.used_elements.insert(element);
    let signature = &names.elements[element];
    let entries = match with.map(|json| &json.what) {
        Some(Is::Object(entries)) => entries.as_slice(),
        None => &[],
        _ => {
            reader.wrong(value.line, "\"with\" needs an object of parameters.");
            &[]
        }
    };
    let mut given: Vec<Calc> = signature.takes.iter().map(|_| Calc::Nothing).collect();
    for (name, json) in entries {
        let calc = reader.parameter(json);
        match signature.takes.iter().position(|one| one == name) {
            Some(at) => given[at] = calc.unwrap_or(Calc::Nothing),
            None if !signature.is_known => {}
            None => {
                let takes = signature.takes.join(", ");
                let text = format!(
                    "`{}` does not take `{name}`, only: {takes}.",
                    signature.name
                );
                reader.wrong(json.line, text);
            }
        }
    }
    for name in &signature.takes {
        if !entries.iter().any(|(one, _)| one == name) {
            reader.hint(
                value.line,
                format!("`{}` is missing `{name}`.", signature.name),
            );
        }
    }
    Some(Shape::Element {
        element,
        with: given,
        at: None,
    })
}
