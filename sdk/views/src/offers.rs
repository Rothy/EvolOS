//! Ready-made views that a model may choose from, instead of building one.
//!
//! The question names a few of them and what can be filled in. The answer is
//! short: `{"view":"tip","values":{"bill":80,"people":4}}`.

use alloc::{
    format,
    string::{String, ToString},
    vec::Vec,
};
use serde::{Deserialize, Serialize};

use crate::{Refused, json::Json, schema};

/// What the model answers when nothing fits.
pub const NONE: &str = "none";

/// Names the view that the user has open.
pub const OPEN: &str = "open";

/// The same as a whole answer.
pub const NOTHING: &str = r#"{"view":"none"}"#;

pub(crate) mod most {
    /// Rows and letters that a model may fill in.
    pub const ROWS: usize = 12;
    pub const TEXT: usize = 60;
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Offers {
    /// The one that fits best comes first.
    pub views: Vec<Offer>,
    /// For wishes such as "until Christmas". Empty if nobody knows it.
    #[serde(default)]
    pub today: String,
    /// The user looks at the only view here and wants to change it.
    #[serde(default)]
    pub is_open: bool,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Offer {
    pub id: String,
    /// One sentence that says what the view does.
    pub about: String,
    /// What people call it, in several languages.
    #[serde(default)]
    pub words: String,
    pub fields: Vec<Field>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Field {
    pub name: String,
    pub about: String,
    pub takes: Takes,
}

/// What a field can be filled with, and what it is as long as nobody does.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub enum Takes {
    Number {
        now: f64,
        min: Option<f64>,
        max: Option<f64>,
    },
    Text {
        now: String,
    },
    OneOf {
        now: String,
        all: Vec<String>,
    },
    Flag {
        now: bool,
    },
    Rows {
        columns: Vec<Column>,
        now: Vec<Vec<Cell>>,
    },
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Column {
    pub name: String,
    pub is_number: bool,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(untagged)]
pub enum Cell {
    Number(f64),
    Text(String),
}

impl Offers {
    pub fn read(text: &str) -> Option<Offers> {
        serde_json::from_str(text).ok()
    }

    pub fn write(&self) -> String {
        serde_json::to_string(self).unwrap_or_default()
    }

    /// For a small model that only has to choose one. In our measurements it
    /// chose better if it knew the words and if the best one came last.
    pub fn to_choose(&self) -> Offers {
        let mut offers = self.clone();
        offers.views.reverse();
        for view in &mut offers.views {
            view.fields.clear();
            if !view.words.is_empty() {
                view.about += &format!(" ({})", view.words);
            }
        }
        offers
    }

    /// For a model that only has to fill in this one.
    pub fn only(&self, id: &str) -> Option<Offers> {
        let view = self.views.iter().find(|view| view.id == id)?;
        Some(Offers {
            views: [view.clone()].into(),
            today: self.today.clone(),
            is_open: self.is_open,
        })
    }

    /// What a model has to know before it reads the wish.
    pub fn question(&self) -> String {
        let mut text = String::from(if self.is_open {
            "The user has this tool open:\n"
        } else {
            "The user wishes for a tool. These tools are ready:\n"
        });
        for view in &self.views {
            text += &format!("\n\"{}\": {}\n", view.id, view.about);
            for field in &view.fields {
                text += &format!("  {}: {}, {}", field.name, field.about, field.takes.kind());
                if self.is_open {
                    text += &format!(", now {}", field.takes.now());
                }
                text += "\n";
            }
        }
        text += if self.is_open {
            "\n\"none\": the wish needs more than other values\n\
             \nFill in the values that the wish changes. All others are null and stay as they are."
        } else {
            "\n\"none\": no tool above does this\n\
             \nChoose the tool that does what the user wants. A tool that is only similar is wrong, \
             then the answer is \"none\". Then fill in what the wish says. What it does not say \
             is null. Write texts in the language of the wish."
        };
        text += "\nAnswer with {\"view\":NAME,\"values\":{...}} or {\"view\":\"none\"}.\n";
        if !self.today.is_empty() {
            text += &format!("Today is {}.\n", self.today);
        }
        text + "The wish: "
    }

    /// Whether a model that nothing held to the schema chose one of these.
    pub fn check(&self, answer: &str) -> Result<(), Refused> {
        let is_offered = |id: &String| self.views.iter().any(|offer| offer.id == *id);
        match Choice::read(answer) {
            Some(Choice { view, .. }) if view.as_ref().is_none_or(is_offered) => Ok(()),
            _ => Err(Refused {
                model: "\"view\" has to be the name of a tool above or \"none\".".into(),
                user: "The model did not choose a view.",
            }),
        }
    }

    /// A JSON schema that every answer fits.
    pub fn schema(&self) -> String {
        let name = |id: &str| format!(r#"{{"enum":["{id}"]}}"#);
        let views = self.views.iter().map(|view| {
            let fields = view.fields.iter();
            let values = fields.map(|field| (&*field.name, true, or_null(&field.takes)));
            let parts = [
                ("view", true, name(&view.id)),
                ("values", true, schema::object(values)),
            ];
            schema::object(parts)
        });
        let none = schema::object([("view", true, name(NONE))]);
        schema::one_of(&views.chain([none]).collect::<Vec<_>>())
    }
}

fn or_null(takes: &Takes) -> String {
    schema::one_of(&[takes.schema(), schema::plain("null")])
}

impl Takes {
    /// What can be filled in.
    fn kind(&self) -> String {
        match self {
            Takes::Number { .. } => "a number".into(),
            Takes::Text { .. } => "a text".into(),
            Takes::OneOf { all, .. } => {
                let all: Vec<String> = all.iter().map(|one| quoted(one)).collect();
                format!("one of {}", all.join(" "))
            }
            Takes::Flag { .. } => "true or false".into(),
            Takes::Rows { columns, .. } => {
                let kind = |one: &Column| if one.is_number { "NUMBER" } else { "TEXT" }.to_string();
                format!("rows [{}]", row(columns, columns.iter().map(kind)))
            }
        }
    }

    fn now(&self) -> String {
        match self {
            Takes::Number { now, .. } => now.to_string(),
            Takes::Text { now } | Takes::OneOf { now, .. } => quoted(now),
            Takes::Flag { now } => now.to_string(),
            Takes::Rows { columns, now } => {
                let rows = now
                    .iter()
                    .map(|one| row(columns, one.iter().map(Cell::to_json)));
                format!("[{}]", rows.collect::<Vec<_>>().join(","))
            }
        }
    }

    fn schema(&self) -> String {
        match self {
            Takes::Number { .. } => schema::plain("number"),
            Takes::Text { .. } => schema::text(most::TEXT),
            Takes::OneOf { all, .. } => {
                let all: Vec<String> = all.iter().map(|one| quoted(one)).collect();
                format!(r#"{{"enum":[{}]}}"#, all.join(","))
            }
            Takes::Flag { .. } => schema::plain("boolean"),
            Takes::Rows { columns, .. } => {
                let kind = |column: &Column| match column.is_number {
                    true => schema::plain("number"),
                    false => schema::text(most::TEXT),
                };
                let columns = columns.iter().map(|one| (&*one.name, true, kind(one)));
                let row = schema::object(columns);
                let most = most::ROWS;
                format!(r#"{{"type":"array","items":{row},"maxItems":{most}}}"#)
            }
        }
    }
}

fn row(columns: &[Column], cells: impl Iterator<Item = String>) -> String {
    let pairs = columns.iter().zip(cells);
    let pairs = pairs.map(|(column, cell)| format!("\"{}\":{cell}", column.name));
    format!("{{{}}}", pairs.collect::<Vec<_>>().join(","))
}

impl Cell {
    fn to_json(&self) -> String {
        match self {
            Cell::Number(number) => number.to_string(),
            Cell::Text(text) => quoted(text),
        }
    }
}

pub(crate) fn quoted(text: &str) -> String {
    serde_json::to_string(text).unwrap_or_default()
}

/// What a model chose.
#[derive(Clone, Debug, PartialEq)]
pub struct Choice {
    /// `None` if nothing fits.
    pub view: Option<String>,
    pub(crate) values: Vec<(String, Json)>,
}

impl Choice {
    /// Reads the answer of a model. The description of a view is no choice.
    pub fn read(text: &str) -> Option<Choice> {
        let start = text.find('{')?;
        let end = text.rfind('}')?;
        let Ok(Json::Object(parts)) = serde_json::from_str(text.get(start..=end)?) else {
            return None;
        };
        let mut view = None;
        let mut values = Vec::new();
        for (name, json) in parts {
            match (&*name, json) {
                ("view", Json::Text(id)) => view = Some(id),
                ("values", Json::Object(all)) => values = all,
                _ => {}
            }
        }
        let view = Some(view?).filter(|id| id != NONE);
        Some(Choice { view, values })
    }
}

#[cfg(test)]
mod tests;
