//! Turns the text of a model into a view, or says what is wrong with it.

use alloc::{
    borrow::ToOwned,
    format,
    string::{String, ToString},
    vec,
    vec::Vec,
};
use core::cell::Cell;

use crate::{
    code::{self, Named, Names, Place, Problem},
    description::{
        AlertLook, ButtonLook, ChoiceLook, Computed, Description, Element, Entry, Expression,
        Field, Icon, List, Range, Single, Start, Statement, Text, Value, What,
    },
    format::{self, ELEMENTS, Holds, ICON, Kind, PARTS, Property, is_picture, most},
    json::Json,
};

/// Why a text is no view.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Refused {
    /// One sentence for the user.
    pub user: &'static str,
    /// One precise sentence for the model.
    pub model: String,
}

const INCOMPLETE: &str = "The model did not write a complete view.";
const TOO_LARGE: &str = "This view is too large.";
const UNKNOWN: &str = "This view needs something that EvolOS does not have.";
const MISTAKE: &str = "The model made a mistake in this view.";

impl From<Problem> for Refused {
    fn from(model: Problem) -> Self {
        Refused {
            user: MISTAKE,
            model,
        }
    }
}

type Checked<T> = Result<T, Refused>;

fn refused<T>(user: &'static str, model: impl Into<String>) -> Checked<T> {
    let model = model.into();
    Err(Refused { user, model })
}

fn at_most(count: usize, most: usize, what: &str) -> Checked<()> {
    if count > most {
        return refused(TOO_LARGE, format!("there are more than {most} {what}"));
    }
    Ok(())
}

/// Reads a view. Text around the JSON is left out.
pub fn check(text: &str) -> Checked<Description> {
    view(&read(text)?)
}

pub(crate) fn read(text: &str) -> Checked<Json> {
    at_most(text.len(), most::DESCRIPTION, "letters")?;
    let start = text.find('{');
    let end = text.rfind('}');
    let (Some(start), Some(end)) = (start, end) else {
        return refused(INCOMPLETE, "the answer has to be one JSON object");
    };
    match serde_json::from_str::<Json>(text.get(start..=end).unwrap_or_default()) {
        Ok(json) => {
            let icon = json.get(ICON).cloned();
            let mut json = without_pictures(json);
            if let (Some(icon), Some(place)) = (icon, json.get_mut(ICON)) {
                *place = icon;
            }
            Ok(json)
        }
        Err(error) => refused(INCOMPLETE, format!("the JSON is wrong: {error}")),
    }
}

pub(crate) fn view(json: &Json) -> Checked<Description> {
    match json {
        Json::Object(parts) => description(parts),
        _ => refused(INCOMPLETE, "the answer has to be one JSON object"),
    }
}

/// The font does not know them, so nobody would see them.
fn without_pictures(json: Json) -> Json {
    let clean = |text: String| {
        if !text.contains(is_picture) {
            return text;
        }
        let rest: String = text.chars().filter(|one| !is_picture(*one)).collect();
        rest.trim().to_owned()
    };
    match json {
        Json::Text(text) => Json::Text(clean(text)),
        Json::Array(all) => Json::Array(all.into_iter().map(without_pictures).collect()),
        Json::Object(all) => {
            let entries = all.into_iter();
            let clean = entries.map(|(key, value)| (clean(key), without_pictures(value)));
            Json::Object(clean.collect())
        }
        other => other,
    }
}

fn description(parts: &[(String, Json)]) -> Checked<Description> {
    for (at, (name, _)) in parts.iter().enumerate() {
        if name != ICON && !PARTS.iter().any(|part| part.name == name) {
            let known: Vec<&str> = PARTS.iter().map(|part| part.name).collect();
            let known = known.join("\", \"");
            return refused(
                MISTAKE,
                format!("there is no part \"{name}\", the parts are \"{known}\""),
            );
        }
        if parts[..at].iter().any(|(other, _)| other == name) {
            return refused(MISTAKE, format!("the part \"{name}\" is there twice"));
        }
    }
    let part = |name: &str| {
        parts
            .iter()
            .find(|(one, _)| one == name)
            .map(|(_, json)| json)
    };
    let title = match part("title") {
        Some(Json::Text(title)) if !title.trim().is_empty() => title.trim().to_owned(),
        _ => return refused(MISTAKE, "\"title\" has to be a text"),
    };
    let icon = match part(ICON) {
        Some(Json::Text(icon)) => icon.trim().to_owned(),
        _ => String::new(),
    };
    let Some(Json::Array(content)) = part("content") else {
        return refused(MISTAKE, "\"content\" has to be a list of elements");
    };
    let computed = computed(part("computed"))?;
    let mut values = values(part("values"), content, &computed)?;
    values_of_elements(content, &mut values, &computed, None);
    at_most(values.len(), most::VALUES, "values")?;
    at_most(computed.len(), most::COMPUTED, "computed values")?;

    let mut checker = Checker {
        names: Names {
            values: values.iter().map(named).collect(),
            computed: computed.iter().map(|(name, _)| name.clone()).collect(),
            uses_time: Cell::new(false),
        },
        elements: 0,
    };
    let computed: Vec<Computed> = computed
        .into_iter()
        .map(|(name, json)| {
            let expression = checker
                .expression(json, Place::default())
                .map_err(|problem| format!("computed value `{name}`: {problem}"))?;
            Ok(Computed { name, expression })
        })
        .collect::<Checked<_>>()?;
    let order = order(&computed)?;
    let every_second = match part("every second") {
        None | Some(Json::Null) => Vec::new(),
        Some(json) => checker
            .statements(json, Place::default())
            .map_err(|problem| format!("\"every second\": {problem}"))?,
    };
    let content = checker.elements(content, None, 0)?;
    if content.is_empty() {
        return refused(MISTAKE, "\"content\" needs at least one element");
    }
    Ok(Description {
        needs_time: checker.names.uses_time.get() || !every_second.is_empty(),
        title,
        icon,
        values,
        computed,
        order,
        every_second,
        content,
    })
}

fn named(value: &Value) -> Named {
    Named {
        name: value.name.clone(),
        fields: match &value.start {
            Start::Single(_) => None,
            Start::List(list) => Some(list.fields.iter().map(|field| field.name.clone()).collect()),
        },
    }
}

fn check_name(name: &str) -> Checked<()> {
    match code::problem_with_name(name) {
        Some(problem) => Err(problem.into()),
        None => Ok(()),
    }
}

fn computed(part: Option<&Json>) -> Checked<Vec<(String, &Json)>> {
    let entries = match part {
        None | Some(Json::Null) => return Ok(Vec::new()),
        Some(Json::Object(entries)) => entries,
        Some(_) => return refused(MISTAKE, "\"computed\" has to be an object"),
    };
    let mut computed: Vec<(String, &Json)> = Vec::new();
    for (name, json) in entries {
        check_name(name)?;
        if computed.iter().any(|(other, _)| other == name) {
            return refused(MISTAKE, format!("`{name}` is computed twice"));
        }
        // Some models name every value here once more.
        let is_itself = matches!(json, Json::Text(text) if text.trim() == name);
        if !is_itself {
            computed.push((name.clone(), json));
        }
    }
    Ok(computed)
}

fn values(
    part: Option<&Json>,
    content: &[Json],
    computed: &[(String, &Json)],
) -> Checked<Vec<Value>> {
    let entries = match part {
        None | Some(Json::Null) => return Ok(Vec::new()),
        Some(Json::Object(entries)) => entries,
        Some(_) => return refused(MISTAKE, "\"values\" has to be an object"),
    };
    let mut values: Vec<Value> = Vec::new();
    for (name, json) in entries {
        check_name(name)?;
        if values.iter().any(|value| value.name == *name) {
            return refused(MISTAKE, format!("the value `{name}` is there twice"));
        }
        if computed.iter().any(|(other, _)| other == name) {
            continue;
        }
        let start = match json {
            Json::Array(rows) => Start::List(list(name, rows, content)?),
            other => match single(other) {
                Some(single) => Start::Single(single),
                None => {
                    return refused(
                        MISTAKE,
                        format!("`{name}` has to be a number, a text, true, false or a list"),
                    );
                }
            },
        };
        let name = name.clone();
        values.push(Value { name, start });
    }
    Ok(values)
}

fn single(json: &Json) -> Option<Single> {
    match json {
        Json::Number(number) => Some(Single::Number(*number)),
        Json::Text(text) if text.len() <= most::TEXT => Some(Single::Text(text.clone())),
        Json::Flag(flag) => Some(Single::Flag(*flag)),
        Json::Null => Some(Single::Text(String::new())),
        _ => None,
    }
}

fn blank(like: &Single) -> Single {
    match like {
        Single::Number(_) => Single::Number(0.0),
        Single::Text(_) => Single::Text(String::new()),
        Single::Flag(_) => Single::Flag(false),
    }
}

fn list(name: &str, rows: &[Json], content: &[Json]) -> Checked<List> {
    at_most(rows.len(), most::START_ROWS, "rows in a list")?;
    let mut fields: Vec<Field> = Vec::new();
    let mut entries = Vec::new();
    for row in rows {
        let Json::Object(row) = row else {
            return refused(
                MISTAKE,
                format!("every row of `{name}` has to be an object with named fields"),
            );
        };
        let mut found = Vec::new();
        for (field, json) in row {
            check_name(field)?;
            let Some(value) = single(json) else {
                return refused(
                    MISTAKE,
                    format!(
                        "field `{field}` of `{name}` has to be a number, a text, true or false"
                    ),
                );
            };
            if !fields.iter().any(|known| known.name == *field) {
                let name = field.clone();
                let blank = blank(&value);
                fields.push(Field { name, blank });
            }
            found.push((field, value));
        }
        entries.push(found);
    }
    if fields.is_empty() {
        let mut names = Vec::new();
        pushed_fields(content, name, &mut names);
        entries.clear();
        for field in names {
            check_name(&field)?;
            let blank = Single::Text(String::new());
            fields.push(Field { name: field, blank });
        }
    }
    if fields.is_empty() {
        return refused(
            MISTAKE,
            format!("`{name}` needs one row that names the fields, such as [{{\"field\": \"\"}}]"),
        );
    }
    at_most(fields.len(), most::FIELDS, "fields in a list")?;
    let mut rows: Vec<Vec<Single>> = entries
        .into_iter()
        .map(|entry| {
            let value = |field: &Field| {
                let found = entry.iter().rfind(|(name, _)| **name == field.name);
                found.map_or_else(|| field.blank.clone(), |(_, value)| value.clone())
            };
            fields.iter().map(value).collect()
        })
        .collect();
    // One blank row only names the fields.
    let is_blank = |row: &Vec<Single>| {
        row.iter()
            .zip(&fields)
            .all(|(one, field)| *one == field.blank)
    };
    if rows.len() == 1 && is_blank(&rows[0]) {
        rows.clear();
    }
    Ok(List { fields, rows })
}

/// Looks for the fields that buttons give to the rows of a list.
fn pushed_fields(json: &[Json], list: &str, fields: &mut Vec<String>) {
    for one in json {
        match one {
            Json::Array(all) => pushed_fields(all, list, fields),
            Json::Object(entries) => {
                for (key, value) in entries {
                    match value {
                        Json::Text(text) if key == "do" => {
                            for field in code::pushed_fields(text, list) {
                                if !fields.contains(&field) {
                                    fields.push(field);
                                }
                            }
                        }
                        Json::Array(all) => pushed_fields(all, list, fields),
                        _ => {}
                    }
                }
            }
            _ => {}
        }
    }
}

/// Adds the values that only an element names.
fn values_of_elements(
    content: &[Json],
    values: &mut Vec<Value>,
    computed: &[(String, &Json)],
    row_of: Option<usize>,
) {
    for json in content {
        let Json::Object(entries) = json else {
            continue;
        };
        let mut row_of = row_of;
        for (key, value) in entries {
            let kind = ELEMENTS
                .iter()
                .find(|one| one.name == key)
                .map(|one| one.kind);
            match (kind, value) {
                (Some(Kind::List), Json::Text(name)) => {
                    row_of = values.iter().position(|value| value.name == *name);
                }
                (Some(Kind::Value(holds)), Json::Text(name)) => {
                    let is_field = row_of.is_some_and(|list| {
                        let fields = named(&values[list]).fields.unwrap_or_default();
                        fields.iter().any(|field| code::is_alike(field, name))
                    });
                    let is_known = is_field
                        || values.iter().any(|value| match value.start {
                            Start::Single(_) => code::is_alike(&value.name, name),
                            Start::List(_) => value.name == *name,
                        })
                        || computed.iter().any(|(other, _)| other == name);
                    if is_known || code::problem_with_name(name).is_some() {
                        continue;
                    }
                    let start = match holds {
                        Holds::Number | Holds::Shown => Single::Number(0.0),
                        Holds::Text => Single::Text(first_option(entries).to_owned()),
                        Holds::Flag => Single::Flag(false),
                    };
                    values.push(Value {
                        name: name.clone(),
                        start: Start::Single(start),
                    });
                }
                (_, Json::Array(inside)) => values_of_elements(inside, values, computed, row_of),
                _ => {}
            }
        }
    }
}

fn first_option(entries: &[(String, Json)]) -> &str {
    let options = entries.iter().find(|(key, _)| key == "options");
    match options.map(|(_, options)| options) {
        Some(Json::Array(options)) => match options.first() {
            Some(Json::Text(first)) => first,
            _ => "",
        },
        _ => "",
    }
}

/// Sorts computed values so that each comes after the ones it needs.
fn order(computed: &[Computed]) -> Checked<Vec<usize>> {
    let needs: Vec<Vec<usize>> = computed
        .iter()
        .map(|one| {
            let mut found = Vec::new();
            code::needs(&one.expression, &mut found);
            found
        })
        .collect();
    let mut order = Vec::new();
    while order.len() < computed.len() {
        let next = (0..computed.len())
            .find(|at| !order.contains(at) && needs[*at].iter().all(|need| order.contains(need)));
        let Some(next) = next else {
            let around: Vec<&str> = (0..computed.len())
                .filter(|at| !order.contains(at))
                .map(|at| computed[at].name.as_str())
                .collect();
            return refused(
                MISTAKE,
                format!(
                    "these computed values need each other: {}",
                    around.join(", ")
                ),
            );
        };
        order.push(next);
    }
    Ok(order)
}

struct Checker {
    names: Names,
    elements: usize,
}

/// The properties of one element.
struct Entries<'a> {
    element: &'static format::Element,
    main: &'a Json,
    rest: Vec<(&'static Property, &'a Json)>,
}

impl<'a> Entries<'a> {
    fn new(json: &'a Json) -> Checked<Self> {
        let Json::Object(entries) = json else {
            return refused(MISTAKE, "every element has to be an object");
        };
        let find = |key: &str| ELEMENTS.iter().find(|element| element.name == key);
        let mut found = entries
            .iter()
            .filter_map(|(key, main)| Some((find(key)?, main)));
        let Some((element, main)) = found.next() else {
            let keys: Vec<&str> = entries.iter().map(|(key, _)| key.as_str()).collect();
            let known: Vec<&str> = ELEMENTS.iter().map(|element| element.name).collect();
            return refused(
                UNKNOWN,
                format!(
                    "there is no element with \"{}\", the elements are {}",
                    keys.join("\", \""),
                    known.join(", ")
                ),
            );
        };
        if let Some((other, _)) = found.next() {
            return refused(
                MISTAKE,
                format!(
                    "\"{}\" and \"{}\" are two elements, so write two objects",
                    element.name, other.name
                ),
            );
        }
        let mut rest: Vec<(&Property, &Json)> = Vec::new();
        for (key, value) in entries.iter().filter(|(key, _)| key != element.name) {
            let Some(property) = element.all_properties().find(|one| one.name == key) else {
                let known: Vec<&str> = element.all_properties().map(|one| one.name).collect();
                return refused(
                    MISTAKE,
                    format!(
                        "\"{}\" has no \"{key}\", it can have {}",
                        element.name,
                        known.join(", ")
                    ),
                );
            };
            if rest.iter().any(|(other, _)| other.name == property.name) {
                return refused(MISTAKE, format!("\"{key}\" is there twice"));
            }
            rest.push((property, value));
        }
        Ok(Entries {
            element,
            main,
            rest,
        })
    }

    fn get(&self, name: &str) -> Option<&'a Json> {
        let found = self.rest.iter().find(|(property, _)| property.name == name);
        found.map(|(_, json)| *json)
    }

    fn need(&self, name: &str) -> Checked<&'a Json> {
        self.get(name).map_or_else(
            || {
                refused(
                    MISTAKE,
                    format!("\"{}\" needs \"{name}\"", self.element.name),
                )
            },
            Ok,
        )
    }

    /// What is wrong with a property, and where.
    fn problem(&self, property: &str, refused: Refused) -> Refused {
        let main = match self.main {
            Json::Text(text) => format!("{{\"{}\": \"{text}\"}}", self.element.name),
            _ => format!("\"{}\"", self.element.name),
        };
        let model = match property {
            "" => format!("{main}: {}", refused.model),
            _ => format!("{main}, \"{property}\": {}", refused.model),
        };
        Refused { model, ..refused }
    }

    fn number(&self, name: &str) -> Checked<Option<f64>> {
        let number = match self.get(name) {
            None | Some(Json::Null) => return Ok(None),
            Some(Json::Number(number)) => Some(*number),
            Some(Json::Text(text)) => text.trim().parse().ok().filter(|one: &f64| one.is_finite()),
            Some(_) => None,
        };
        match number {
            Some(_) => Ok(number),
            None => Err(self.problem(name, "it has to be a number".to_string().into())),
        }
    }

    fn one<T: Copy>(&self, name: &str, all: &[&str], meanings: &[T]) -> Checked<Option<T>> {
        let chosen = match self.get(name) {
            None | Some(Json::Null) => return Ok(None),
            Some(Json::Text(text)) => all.iter().position(|one| one == text),
            Some(_) => None,
        };
        match chosen {
            Some(chosen) => Ok(Some(meanings[chosen])),
            None => {
                let problem = format!("it has to be one of {}", all.join(", "));
                Err(self.problem(name, problem.into()))
            }
        }
    }
}

impl Checker {
    fn elements(
        &mut self,
        content: &[Json],
        row_of: Option<usize>,
        depth: usize,
    ) -> Checked<Vec<Element>> {
        at_most(depth, most::DEPTH, "groups inside of each other")?;
        content
            .iter()
            .map(|json| self.element(json, row_of, depth))
            .collect()
    }

    fn element(&mut self, json: &Json, row_of: Option<usize>, depth: usize) -> Checked<Element> {
        self.elements += 1;
        at_most(self.elements, most::ELEMENTS, "elements")?;
        let entries = Entries::new(json)?;
        let place = Place {
            row_of,
            ..Place::default()
        };
        let list = match (entries.element.kind, entries.main) {
            (Kind::List, _) if row_of.is_some() => {
                let problem = "a list cannot stand in the rows of another list";
                return Err(entries.problem("", problem.to_string().into()));
            }
            (Kind::List, Json::Text(name)) => {
                let list = self.names.list(name.trim());
                Some(list.map_err(|problem| entries.problem("", problem.into()))?)
            }
            (Kind::List, _) => {
                let problem = "it needs the name of a list";
                return Err(entries.problem("", problem.to_string().into()));
            }
            _ => None,
        };
        let own_place = Place {
            row_of: list.or(row_of),
            ..Place::default()
        };
        let condition = match entries.get("if") {
            None | Some(Json::Null) => None,
            Some(Json::Text(text)) if text.trim().is_empty() => None,
            Some(json) => Some(
                self.expression(json, own_place)
                    .map_err(|problem| entries.problem("if", problem.into()))?,
            ),
        };
        let is_filter = list.is_some() && condition.as_ref().is_some_and(code::is_about_item);
        let (filter, condition) = if is_filter {
            (condition, None)
        } else {
            (None, condition)
        };
        let what = self.what(&entries, list, filter, place, depth)?;
        Ok(Element { condition, what })
    }

    fn what(
        &mut self,
        entries: &Entries,
        list: Option<usize>,
        filter: Option<Expression>,
        place: Place,
        depth: usize,
    ) -> Checked<What> {
        let rows = Place {
            row_of: list.or(place.row_of),
            ..Place::default()
        };
        let main_text = |checker: &Self| {
            checker
                .text(entries.main, place)
                .map_err(|problem| entries.problem("", problem))
        };
        let empty = match entries.get("empty") {
            None | Some(Json::Null) => Text::default(),
            Some(json) => self
                .text(json, place)
                .map_err(|problem| entries.problem("empty", problem))?,
        };
        let list = list.unwrap_or_default();
        let what = match entries.element.name {
            "heading" => What::Heading(main_text(self)?),
            "text" => What::Text(main_text(self)?),
            "note" => What::Note(main_text(self)?),
            "big" => What::Big(main_text(self)?),
            "badge" => What::Badge(main_text(self)?),
            "alert" => {
                use AlertLook::*;
                let looks = [Info, Good, Warning, Error];
                let look = entries.one("look", format::ALERTS, &looks)?;
                What::Alert {
                    text: main_text(self)?,
                    look: look.unwrap_or_default(),
                }
            }
            "facts" => What::Facts(self.pairs(entries, "", entries.main, place)?),
            "progress" => {
                let expression = |json, property| {
                    self.expression(json, place)
                        .map_err(|problem| entries.problem(property, problem.into()))
                };
                What::Progress {
                    value: expression(entries.main, "")?,
                    max: match entries.get("max") {
                        Some(max) => expression(max, "max")?,
                        None => Expression::Single(Single::Number(100.0)),
                    },
                }
            }
            "divider" => What::Divider,
            "input" => What::Input {
                lines: entries.number("lines")?.unwrap_or(1.0).clamp(1.0, 12.0) as u8,
                field: self.entry(entries, place)?,
            },
            "number" => What::Number {
                range: range(entries)?,
                field: self.entry(entries, place)?,
            },
            "slider" => {
                let range = range(entries)?;
                let min = range.min.unwrap_or(0.0);
                let max = range.max.unwrap_or(100.0).max(min + 1.0);
                What::Slider {
                    range: Range {
                        min: Some(min),
                        max: Some(max),
                        ..range
                    },
                    field: self.entry(entries, place)?,
                }
            }
            "checkbox" => What::Checkbox(self.entry(entries, place)?),
            "switch" => What::Switch(self.entry(entries, place)?),
            "choice" => {
                use ChoiceLook::*;
                let options = options(entries)?;
                let look = entries.one("look", format::CHOICES, &[Buttons, Radio, Menu])?;
                let usual = match options.len() {
                    ..=4 => Buttons,
                    5..=6 => Radio,
                    _ => Menu,
                };
                What::Choice {
                    options,
                    look: look.unwrap_or(usual),
                    field: self.entry(entries, place)?,
                }
            }
            "button" => {
                use ButtonLook::*;
                let look = entries.one("look", format::BUTTONS, &[Normal, Main, Danger])?;
                let icons = {
                    use Icon::*;
                    [
                        Plus, Minus, Check, Trash, Close, Up, Down, Left, Right, Search, Clock,
                        Edit,
                    ]
                };
                let icon = entries.one("icon", format::ICONS, &icons)?;
                let label = main_text(self)?;
                if label.0.is_empty() && icon.is_none() {
                    let problem = "a button needs a text in words".to_string();
                    return Err(entries.problem("", problem.into()));
                }
                let press = self
                    .statements(entries.need("do")?, place)
                    .map_err(|problem| entries.problem("do", problem.into()))?;
                if press.is_empty() {
                    let problem = "there is no statement".to_string();
                    return Err(entries.problem("do", problem.into()));
                }
                What::Button {
                    label,
                    look: look.unwrap_or_default(),
                    icon,
                    press,
                }
            }
            "list" => What::List {
                list,
                across: entries.number("across")?.unwrap_or(1.0).clamp(1.0, 10.0) as u8,
                content: self.group(entries, entries.need("content")?, rows, depth)?,
                empty,
                filter,
            },
            "table" => What::Table {
                list,
                columns: self.pairs(entries, "columns", entries.need("columns")?, rows)?,
                empty,
                filter,
            },
            "chart" => What::Chart {
                list,
                label: self
                    .text(entries.need("label")?, rows)
                    .map_err(|problem| entries.problem("label", problem))?,
                amount: self
                    .expression(entries.need("amount")?, rows)
                    .map_err(|problem| entries.problem("amount", problem.into()))?,
                empty,
                filter,
            },
            "row" => What::Row(self.group(entries, entries.main, place, depth)?),
            "column" => What::Column(self.group(entries, entries.main, place, depth)?),
            name @ ("card" | "section") => {
                let (title, content) = match (entries.main, entries.get("content")) {
                    (Json::Array(_), None) => (Text::default(), entries.main),
                    _ => (main_text(self)?, entries.need("content")?),
                };
                let content = self.group(entries, content, place, depth)?;
                if name == "card" {
                    What::Card { title, content }
                } else {
                    What::Section { title, content }
                }
            }
            "tabs" => What::Tabs(self.tabs(entries, place, depth)?),
            "entries" => What::Entries {
                list,
                empty,
                filter,
            },
            "counter" => What::Counter {
                range: range(entries)?,
                field: self.entry(entries, place)?,
            },
            "timer" => self.timer(entries, place)?,
            _ => {
                let side = |json, property| {
                    self.text(json, rows)
                        .map_err(|problem| entries.problem(property, problem))
                };
                What::Slides {
                    list,
                    front: side(entries.need("front")?, "front")?,
                    back: match entries.get("back") {
                        None | Some(Json::Null) => None,
                        Some(back) => Some(side(back, "back")?),
                    },
                    empty,
                    filter,
                }
            }
        };
        Ok(what)
    }

    fn group(
        &mut self,
        entries: &Entries,
        content: &Json,
        place: Place,
        depth: usize,
    ) -> Checked<Vec<Element>> {
        let Json::Array(content) = content else {
            let problem = "it needs a list of elements".to_string();
            return Err(entries.problem("", problem.into()));
        };
        self.elements(content, place.row_of, depth + 1)
    }

    fn tabs(
        &mut self,
        entries: &Entries,
        place: Place,
        depth: usize,
    ) -> Checked<Vec<(Text, Vec<Element>)>> {
        let problem = || {
            let problem = "it needs a list of {\"tab\": title, \"content\": [elements]}";
            entries.problem("", problem.to_string().into())
        };
        let Json::Array(all) = entries.main else {
            return Err(problem());
        };
        at_most(all.len(), most::TABS, "tabs")?;
        let mut tabs = Vec::new();
        for tab in all {
            let Json::Object(parts) = tab else {
                return Err(problem());
            };
            let part = |name: &str| {
                parts
                    .iter()
                    .find(|(one, _)| one == name)
                    .map(|(_, json)| json)
            };
            let (Some(title), Some(content), 2) = (part("tab"), part("content"), parts.len())
            else {
                return Err(problem());
            };
            let title = self.text(title, place)?;
            tabs.push((title, self.group(entries, content, place, depth)?));
        }
        if tabs.is_empty() {
            return Err(problem());
        }
        Ok(tabs)
    }

    fn timer(&self, entries: &Entries, place: Place) -> Checked<What> {
        if place.row_of.is_some() {
            let problem = "a timer cannot stand in the rows of a list".to_string();
            return Err(entries.problem("", problem.into()));
        }
        self.names.uses_time.set(true);
        let seconds = |json, property: &str| {
            self.expression(json, place)
                .map_err(|problem| entries.problem(property, problem.into()))
        };
        let phases = match (entries.get("seconds"), entries.get("phases")) {
            (Some(_), Some(_)) => {
                let problem = "it can have \"seconds\" or \"phases\", not both".to_string();
                return Err(entries.problem("", problem.into()));
            }
            (Some(json), None) => vec![(String::new(), seconds(json, "seconds")?)],
            (None, Some(Json::Object(phases))) if !phases.is_empty() => {
                at_most(phases.len(), most::PAIRS, "phases")?;
                let phases = phases.iter();
                phases
                    .map(|(name, json)| Ok((name.clone(), seconds(json, name)?)))
                    .collect::<Checked<_>>()?
            }
            (None, Some(_)) => {
                let problem = "it has to be an object with names and seconds".to_string();
                return Err(entries.problem("phases", problem.into()));
            }
            (None, None) => Vec::new(),
        };
        let mode = match (entries.get("seconds"), phases.is_empty()) {
            (Some(_), _) => "down",
            (None, false) => "phases",
            (None, true) => "up",
        };
        if matches!(entries.get("mode"), Some(Json::Text(other)) if other != mode) {
            let problem = format!("the rest of the timer needs the mode \"{mode}\"");
            return Err(entries.problem("mode", problem.into()));
        }
        Ok(What::Timer {
            field: self.entry(entries, place)?,
            phases,
            has_laps: matches!(entries.get("laps"), Some(Json::Flag(true))),
        })
    }

    fn entry(&self, entries: &Entries, place: Place) -> Checked<Entry> {
        let Json::Text(name) = entries.main else {
            let problem = "it needs the name of the value that the user changes".to_string();
            return Err(entries.problem("", problem.into()));
        };
        let target = code::target(name, &self.names, place)
            .map_err(|problem| entries.problem("", problem.into()))?;
        let label = match entries.get("label") {
            None | Some(Json::Null) => Text::default(),
            Some(label) => self
                .text(label, place)
                .map_err(|problem| entries.problem("label", problem))?,
        };
        let change = match entries.get("do") {
            None | Some(Json::Null) => Vec::new(),
            Some(json) => self
                .statements(json, place)
                .map_err(|problem| entries.problem("do", problem.into()))?,
        };
        Ok(Entry {
            target,
            label,
            change,
        })
    }

    fn pairs(
        &self,
        entries: &Entries,
        property: &str,
        json: &Json,
        place: Place,
    ) -> Checked<Vec<(String, Text)>> {
        let Json::Object(pairs) = json else {
            let problem = "it has to be an object with titles and texts".to_string();
            return Err(entries.problem(property, problem.into()));
        };
        at_most(pairs.len(), most::PAIRS, "entries in an element")?;
        if pairs.is_empty() {
            let problem = "it needs at least one entry".to_string();
            return Err(entries.problem(property, problem.into()));
        }
        pairs
            .iter()
            .map(|(title, json)| {
                let text = self
                    .text(json, place)
                    .map_err(|problem| entries.problem(title, problem))?;
                Ok((title.clone(), text))
            })
            .collect()
    }

    fn text(&self, json: &Json, place: Place) -> Checked<Text> {
        match json {
            Json::Text(text) if text.len() > most::TEXT => refused(TOO_LARGE, "a text is too long"),
            Json::Text(text) => Ok(code::text(text, &self.names, place)?),
            Json::Number(number) => Ok(code::text(&number.to_string(), &self.names, place)?),
            _ => refused(MISTAKE, "it has to be a text"),
        }
    }

    fn expression(&self, json: &Json, place: Place) -> Result<Expression, Problem> {
        match json {
            Json::Number(number) => Ok(Expression::Single(Single::Number(*number))),
            Json::Flag(flag) => Ok(Expression::Single(Single::Flag(*flag))),
            Json::Text(text) => code::expression(text, &self.names, place).or_else(|problem| {
                // Some models write a text with braces instead.
                if !text.contains('{') {
                    return Err(problem);
                }
                let text = code::text(text, &self.names, place);
                text.map(Expression::Text).map_err(|_| problem)
            }),
            _ => Err("it has to be a calculation".into()),
        }
    }

    /// Without any for an empty text.
    fn statements(&self, json: &Json, place: Place) -> Result<Vec<Statement>, Problem> {
        match json {
            Json::Text(text) if text.trim().is_empty() => Ok(Vec::new()),
            Json::Text(text) => code::statements(text, &self.names, place),
            Json::Array(all) => {
                let mut statements = Vec::new();
                for one in all {
                    let Json::Text(text) = one else {
                        return Err("it has to be a text with statements".into());
                    };
                    statements.extend(code::statements(text, &self.names, place)?);
                }
                if statements.len() > most::STATEMENTS {
                    return Err("there are too many statements".into());
                }
                Ok(statements)
            }
            _ => Err("it has to be a text with statements".into()),
        }
    }
}

fn range(entries: &Entries) -> Checked<Range> {
    let (min, max) = match (entries.number("min")?, entries.number("max")?) {
        (Some(min), Some(max)) if min > max => (Some(max), Some(min)),
        both => both,
    };
    Ok(Range {
        min,
        max,
        step: entries
            .number("step")?
            .filter(|step| *step > 0.0)
            .unwrap_or(1.0),
    })
}

fn options(entries: &Entries) -> Checked<Vec<String>> {
    let problem = || {
        let problem = "it has to be a list of texts".to_string();
        entries.problem("options", problem.into())
    };
    let Json::Array(all) = entries.need("options")? else {
        return Err(problem());
    };
    at_most(all.len(), most::OPTIONS, "options")?;
    let mut options = vec![];
    for option in all {
        options.push(match option {
            Json::Text(text) if text.len() <= most::TEXT => text.clone(),
            Json::Number(number) => number.to_string(),
            _ => return Err(problem()),
        });
    }
    if options.is_empty() {
        return Err(problem());
    }
    Ok(options)
}
