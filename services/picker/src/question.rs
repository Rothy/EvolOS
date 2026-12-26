//! What a model on another computer gets to read.

use crate::{message::Message, openai};
use alloc::{format, string::String, vec::Vec};
use evolos_actions::about;
use evolos_views::{INSTRUCTIONS, Offers};

/// How much of the conversation goes to another computer with a question.
const LONGEST_CONTEXT: usize = 24 << 10;

/// How a model on another computer is asked for a view.
pub struct Attempt {
    /// Not every server can hold its models to a schema.
    pub has_schema: bool,
    /// The answer before and what was wrong with it.
    pub refused: Option<(String, String)>,
}

/// The question with as much of the conversation as fits.
pub fn question(
    model: &str,
    facts: &str,
    messages: &[Message],
    view: Option<&Attempt>,
    offers: Option<&Offers>,
) -> String {
    let (before, now) = messages.split_at(messages.len() - 2);
    let question = format!("{facts}{}", now[0].text);
    let mut said = Vec::from([("user", question.as_str())]);
    let mut room = LONGEST_CONTEXT;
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
    let Some(view) = view else {
        let about = about();
        said.push(("system", &about));
        said.reverse();
        return openai::question(model, &said, None);
    };
    let choose = offers.map(Offers::question);
    said.push(("system", choose.as_deref().unwrap_or(INSTRUCTIONS)));
    said.reverse();
    let correction;
    if let Some((answer, refused)) = &view.refused {
        correction =
            format!("This is wrong: {refused}\nCorrect it and write the whole JSON again.");
        said.push(("assistant", answer));
        said.push(("user", &correction));
    }
    let schema = || offers.map_or_else(evolos_views::schema, Offers::schema);
    let schema = view.has_schema.then(schema);
    openai::question(model, &said, schema.as_deref())
}
