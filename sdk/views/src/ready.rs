//! A ready-made view and what a model may fill in.
//!
//! ```json
//! {
//!   "about": "Splits the bill of a restaurant and the tip among people",
//!   "words": ["bill", "tip", "restaurant", "rechnung", "trinkgeld"],
//!   "fill in": {"bill": "the bill without the tip", "people": "how many share it"},
//!   "view": {"title": "Split the bill", "values": {"bill": 50, "people": 2}, "content": []}
//! }
//! ```

use alloc::{
    borrow::ToOwned,
    string::{String, ToString},
    vec::Vec,
};

use crate::{
    check::{check, read},
    json::Json,
    offers::{Cell, Choice, Column, Field, Offer, Takes, most},
};

#[derive(Clone, Debug)]
pub struct Ready {
    pub id: String,
    pub about: String,
    /// What people call it, in any language.
    pub words: Vec<String>,
    fields: Vec<(String, String)>,
    view: Json,
}

const TITLE: &str = "title";

impl Ready {
    /// Reads an entry of the catalog. Says why it cannot be used.
    pub fn read(id: &str, text: &str) -> Result<Ready, String> {
        let json: Json = serde_json::from_str(text).map_err(|error| error.to_string())?;
        let Json::Object(parts) = json else {
            return Err("an entry has to be one JSON object".into());
        };
        let mut ready = Ready {
            id: id.to_owned(),
            about: String::new(),
            words: Vec::new(),
            fields: Vec::new(),
            view: Json::Null,
        };
        for (name, part) in parts {
            match (&*name, part) {
                ("about", Json::Text(about)) => ready.about = about,
                ("words", Json::Array(words)) => {
                    ready.words = words.into_iter().filter_map(text_of).collect();
                }
                ("fill in", Json::Object(fields)) => {
                    let fields = fields.into_iter();
                    let fields = fields.filter_map(|(name, about)| Some((name, text_of(about)?)));
                    ready.fields = fields.collect();
                }
                ("view", view) => ready.view = view,
                _ => return Err("the parts are about, words, fill in and view".into()),
            }
        }
        check(&ready.description()).map_err(|refused| refused.model)?;
        if ready.about.is_empty() || ready.words.is_empty() {
            return Err("it needs \"about\" and \"words\"".into());
        }
        if ready.offer().fields.len() < ready.fields.len() {
            return Err("\"fill in\" names something that is not in \"values\"".into());
        }
        Ok(ready)
    }

    pub fn description(&self) -> String {
        serde_json::to_string(&self.view).unwrap_or_default()
    }

    /// The same entry, the way the user has it open now.
    pub fn with(mut self, description: &str) -> Ready {
        if let Ok(view) = read(description) {
            self.view = view;
        }
        self
    }

    pub fn offer(&self) -> Offer {
        let fields = self.fields.iter();
        let fields = fields.filter_map(|(name, about)| {
            Some(Field {
                name: name.clone(),
                about: about.clone(),
                takes: self.takes(name)?,
            })
        });
        Offer {
            id: self.id.clone(),
            about: self.about.clone(),
            words: self.words.join(", "),
            fields: fields.collect(),
        }
    }

    /// The description with what the model filled in. What does not fit stays
    /// as it is.
    pub fn filled(&self, choice: &Choice) -> String {
        let mut view = self.view.clone();
        for (name, new) in &choice.values {
            let Some(takes) = self.takes(name).filter(|_| self.may_fill(name)) else {
                continue;
            };
            let place = match name.as_str() {
                TITLE => view.get_mut(TITLE),
                _ => view
                    .get_mut("values")
                    .and_then(|values| values.get_mut(name)),
            };
            if let Some(place) = place
                && let Some(new) = takes.accept(new, place)
            {
                *place = new;
            }
        }
        let text = serde_json::to_string(&view).unwrap_or_default();
        if check(&text).is_ok() {
            text
        } else {
            self.description()
        }
    }

    fn may_fill(&self, name: &str) -> bool {
        self.fields.iter().any(|(field, _)| field == name)
    }

    fn takes(&self, name: &str) -> Option<Takes> {
        let start = match name {
            TITLE => self.view.get(TITLE)?,
            _ => self.view.get("values")?.get(name)?,
        };
        Some(match start {
            Json::Number(now) => {
                let mut limits = (None, None);
                self.view.walk(&mut |element| {
                    let uses = ["number", "slider", "counter"]
                        .iter()
                        .any(|kind| element.is_text(kind, name));
                    if uses {
                        limits.0 = limits.0.or(element.number("min"));
                        limits.1 = limits.1.or(element.number("max"));
                    }
                });
                Takes::Number {
                    now: *now,
                    min: limits.0,
                    max: limits.1,
                }
            }
            Json::Text(now) => {
                let now = now.clone();
                let mut all = Vec::new();
                self.view.walk(&mut |element| {
                    if element.is_text("choice", name)
                        && let Some(Json::Array(options)) = element.get("options")
                    {
                        all = options.iter().cloned().filter_map(text_of).collect();
                    }
                });
                if all.is_empty() {
                    Takes::Text { now }
                } else {
                    Takes::OneOf { now, all }
                }
            }
            Json::Flag(now) => Takes::Flag { now: *now },
            Json::Array(rows) => rows_of(rows)?,
            _ => return None,
        })
    }
}

fn text_of(json: Json) -> Option<String> {
    match json {
        Json::Text(text) => Some(text),
        _ => None,
    }
}

fn rows_of(rows: &[Json]) -> Option<Takes> {
    let Json::Object(first) = rows.first()? else {
        return None;
    };
    let columns: Vec<Column> = first
        .iter()
        .filter(|(_, json)| matches!(json, Json::Number(_) | Json::Text(_)))
        .map(|(name, json)| Column {
            name: name.clone(),
            is_number: matches!(json, Json::Number(_)),
        })
        .collect();
    let cell = |row: &Json, column: &Column| match row.get(&column.name) {
        Some(Json::Number(number)) => Cell::Number(*number),
        Some(Json::Text(text)) => Cell::Text(text.clone()),
        _ if column.is_number => Cell::Number(0.0),
        _ => Cell::Text(String::new()),
    };
    let row = |row: &Json| columns.iter().map(|column| cell(row, column)).collect();
    // A single blank row only names the fields.
    let is_blank = |json: &Json| match json {
        Json::Text(text) => text.is_empty(),
        Json::Number(number) => *number == 0.0,
        _ => true,
    };
    let is_empty = rows.len() == 1 && first.iter().all(|(_, json)| is_blank(json));
    let now = if is_empty { &[] } else { rows };
    let now = now.iter().take(most::ROWS).map(row).collect();
    (!columns.is_empty()).then_some(Takes::Rows { columns, now })
}

fn shortened(text: &str) -> String {
    text.trim().chars().take(most::TEXT).collect()
}

impl Takes {
    fn accept(&self, new: &Json, old: &Json) -> Option<Json> {
        match (self, new) {
            (Takes::Number { min, max, .. }, Json::Number(number)) => {
                let least = min.unwrap_or(f64::NEG_INFINITY);
                let most = max.unwrap_or(f64::INFINITY);
                Some(Json::Number(number.min(most).max(least)))
            }
            (Takes::Text { .. }, Json::Text(text)) => {
                let text = shortened(text);
                (!text.is_empty()).then_some(Json::Text(text))
            }
            (Takes::OneOf { all, .. }, Json::Text(text)) => all.contains(text).then(|| new.clone()),
            (Takes::Flag { .. }, Json::Flag(_)) => Some(new.clone()),
            (Takes::Rows { columns, .. }, Json::Array(rows)) => {
                let Json::Array(old) = old else {
                    return None;
                };
                let Json::Object(like) = old.first()? else {
                    return None;
                };
                let rows = rows.iter().take(most::ROWS);
                let rows: Vec<Json> = rows.filter_map(|row| new_row(row, columns, like)).collect();
                (!rows.is_empty()).then_some(Json::Array(rows))
            }
            _ => None,
        }
    }
}

/// A row with every field of the others. What nobody may fill in is blank.
fn new_row(row: &Json, columns: &[Column], like: &[(String, Json)]) -> Option<Json> {
    let mut is_blank = true;
    let cells = like.iter().map(|(name, old)| {
        let new = columns
            .iter()
            .find(|column| column.name == *name)
            .and_then(|_| row.get(name));
        let cell = match (old, new) {
            (Json::Number(_), Some(Json::Number(number))) => Json::Number(*number),
            (Json::Number(_), _) => Json::Number(0.0),
            (Json::Text(_), Some(Json::Text(text))) => Json::Text(shortened(text)),
            (Json::Text(_), _) => Json::Text(String::new()),
            _ => Json::Flag(false),
        };
        is_blank &= matches!(&cell, Json::Text(text) if text.is_empty())
            || matches!(cell, Json::Flag(_) | Json::Number(0.0));
        (name.clone(), cell)
    });
    let cells = cells.collect();
    (!is_blank).then_some(Json::Object(cells))
}
