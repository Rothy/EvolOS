//! What was said in the conversation.

use alloc::{format, string::String, vec::Vec};
use evolos_protocol::{End, RemoteModel};
use evolos_views::{Choice, offers::OPEN};

/// Older messages are forgotten.
const LONGEST_CONVERSATION: usize = 128 << 10;
const MOST_MESSAGES: usize = 80;

pub struct Message {
    pub user: bool,
    pub text: String,
    pub end: End,
    pub by: Option<RemoteModel>,
    /// What models hear instead of the text, if that is the description of a
    /// view.
    pub summary: Option<String>,
}

impl Message {
    pub fn summarize(&mut self) {
        let Some(summary) = &mut self.summary else {
            return;
        };
        if is_in_parts(&self.text) {
            let title = evolos_view_parts::begun(&self.text)
                .title
                .unwrap_or_default();
            *summary = format!("I built the view \"{title}\".");
        } else if let Some(Choice { view, .. }) = Choice::read(&self.text) {
            *summary = view.map_or(
                "There is no ready-made view for this.".into(),
                |id| match &*id {
                    OPEN => "I changed the open view.".into(),
                    _ => format!("I opened the ready-made view \"{id}\"."),
                },
            );
        } else if let Ok(view) = evolos_views::check(&self.text) {
            *summary = format!("I built the view \"{}\".", view.title);
        }
    }

    pub fn for_models(&self) -> &str {
        self.summary.as_deref().unwrap_or(&self.text)
    }
}

/// Forgets the oldest questions with their answers and returns how many
/// messages that were.
pub fn shorten(messages: &mut Vec<Message>) -> usize {
    let mut length: usize = messages.iter().map(|message| message.text.len()).sum();
    let mut forgotten = 0;
    while messages.len() - forgotten > 2
        && (messages.len() - forgotten > MOST_MESSAGES || length > LONGEST_CONVERSATION)
    {
        for message in &messages[forgotten..forgotten + 2] {
            length -= message.text.len();
        }
        forgotten += 2;
    }
    messages.drain(..forgotten);
    forgotten
}

/// Otherwise the description of a view is one JSON object.
pub fn is_in_parts(description: &str) -> bool {
    description.starts_with("=== ")
}
