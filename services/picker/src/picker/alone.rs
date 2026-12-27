//! Questions that stand alone, such as those of the workshop. The conversation
//! does not know about them.

use alloc::{collections::VecDeque, string::String};
use core::mem;

use super::{Picker, SMALL, Turn, billions};
use crate::openai;

/// A question with documents about a device. More does not fit into a post.
pub const LONGEST_ALONE: usize = 96 << 10;
/// The longest program and some words about it.
pub const LONGEST_ALONE_ANSWER: usize = 72 << 10;

/// The question as it arrives.
#[derive(Default)]
pub(super) struct Draft {
    text: String,
    is_too_long: bool,
}

pub(super) struct Alone {
    question: String,
    written: usize,
}

impl Alone {
    pub(super) fn write(&self, model: &str) -> String {
        openai::question(model, &[("user", &self.question)], None)
    }

    /// Returns whether so much more still fits into the answer.
    pub(super) fn add(&mut self, bytes: usize) -> bool {
        self.written += bytes;
        self.written <= LONGEST_ALONE_ANSWER
    }
}

impl Picker {
    pub(super) fn add_alone(&mut self, text: &str, last: bool) {
        if self.turn.is_some() {
            return;
        }
        let draft = &mut self.alone;
        if draft.text.len() + text.len() <= LONGEST_ALONE {
            draft.text.push_str(text);
        } else {
            draft.is_too_long = true;
        }
        if last {
            self.ask_alone();
        }
    }

    /// Only strong models are asked. A small one would guess.
    fn ask_alone(&mut self) {
        let Draft { text, is_too_long } = mem::take(&mut self.alone);
        let mut others = VecDeque::new();
        if !is_too_long {
            let is_strong = |name: &str| billions(name).is_none_or(|size| size > SMALL);
            let strong = self.chosen.iter().filter(|model| is_strong(&model.name));
            others.extend(strong.cloned());
        }
        let alone = Alone {
            question: text,
            written: 0,
        };
        self.turn = Some(Turn {
            alone: Some(alone),
            facts: String::new(),
            open: String::new(),
            is_view: false,
            in_words: false,
            offers: None,
            others,
            remote: None,
            draft: None,
        });
        self.ask_next();
    }
}
