//! What a model on another computer gets to read.

use crate::{
    message::{Message, is_in_parts},
    speech::Dialect,
};
use alloc::{format, string::String, vec::Vec};
use evolos_actions::{Subject, about};
use evolos_view_parts::Parts;
use evolos_views::{INSTRUCTIONS, Offers, about_open_view};

/// How much of the conversation goes to another computer with a question.
pub const LONGEST_CONTEXT: usize = 24 << 10;

/// How a model on another computer is asked for a view.
pub enum Attempt {
    /// In parts, without a schema.
    Parts {
        /// What is wrong with the answer so far.
        repair: Option<String>,
    },
    /// As one JSON object.
    Json {
        /// Not every server can hold its models to a schema.
        has_schema: bool,
        /// The answer before and what was wrong with it.
        refused: Option<(String, String)>,
    },
}

impl Attempt {
    pub fn is_in_parts(&self) -> bool {
        matches!(self, Attempt::Parts { .. })
    }
}

pub struct Question<'a> {
    pub dialect: Dialect,
    pub model: &'a str,
    pub facts: &'a str,
    /// The view that the wish changes, or nothing.
    pub open: &'a str,
    pub messages: &'a [Message],
    /// `None` if it is not about a view.
    pub attempt: Option<&'a Attempt>,
    /// What the model looked up before its answer.
    pub looked_up: &'a [Subject],
    pub offers: Option<&'a Offers>,
}

impl Question<'_> {
    /// With at most so many bytes of what was said before.
    pub fn write(&self, mut room: usize) -> String {
        let (before, now) = self.messages.split_at(self.messages.len() - 2);
        let question = format!("{}{}{}", self.facts, self.about_open(), now[0].text);
        let mut said = Vec::from([("user", question.as_str())]);
        for pair in before.rchunks_exact(2) {
            let [question, answer] = pair else {
                break;
            };
            let answer = answer.for_models();
            let length = question.text.len() + answer.len();
            if length > room {
                break;
            }
            // Some models insist on turns.
            if !question.text.is_empty() && !answer.is_empty() {
                room -= length;
                said.push(("assistant", answer));
                said.push(("user", &question.text));
            }
        }
        let choose = self.offers.map(Offers::question);
        let about = about();
        let system = match self.attempt {
            None => &about,
            Some(Attempt::Parts { .. }) => evolos_view_parts::INSTRUCTIONS,
            Some(Attempt::Json { .. }) => choose.as_deref().unwrap_or(INSTRUCTIONS),
        };
        said.push(("system", system));
        said.reverse();

        let looked_up = self.looked_up.iter().filter(|_| self.attempt.is_none());
        let looked_up: Vec<_> = looked_up
            .map(|subject| (subject.call(), subject.functions()))
            .collect();
        for (call, functions) in &looked_up {
            said.push(("assistant", call));
            said.push(("user", functions));
        }

        let correction;
        let mut schema = None;
        match self.attempt {
            Some(Attempt::Parts {
                repair: Some(repair),
            }) => {
                said.push(("assistant", &now[1].text));
                said.push(("user", repair));
            }
            Some(Attempt::Json {
                has_schema,
                refused,
            }) => {
                if let Some((answer, refused)) = refused {
                    correction = format!(
                        "This is wrong: {refused}\nCorrect it and write the whole JSON again."
                    );
                    said.push(("assistant", answer));
                    said.push(("user", &correction));
                }
                let offers = self.offers;
                schema =
                    has_schema.then(|| offers.map_or_else(evolos_views::schema, Offers::schema));
            }
            _ => {}
        }
        self.dialect.question(self.model, &said, schema.as_deref())
    }

    fn about_open(&self) -> String {
        if self.open.is_empty() || self.offers.is_some() {
            return String::new();
        }
        match self.attempt {
            Some(Attempt::Parts { repair: None }) => about_open(self.open),
            Some(Attempt::Json { .. }) => about_open_view(self.open),
            _ => String::new(),
        }
    }
}

/// For a model that writes in parts.
fn about_open(open: &str) -> String {
    if is_in_parts(open)
        && let Ok(parts) = Parts::read(open)
    {
        return evolos_view_parts::about_open(&parts);
    }
    format!(
        "This tool is open. It is written in an older format:\n{open}\n\
         Write it again in your format with all its parts, and with only this change:\n"
    )
}
