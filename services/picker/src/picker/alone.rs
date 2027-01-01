//! Questions that stand alone, such as those of the workshop. The conversation
//! does not know about them.

use alloc::{collections::VecDeque, string::String, vec::Vec};
use core::mem;
use evolos_protocol::MAX_PHOTO;

use super::{Picker, Turn};
use crate::{claude, speech::Dialect};

/// A question with documents about a device. More does not fit into a post.
pub const LONGEST_ALONE: usize = 96 << 10;
/// The longest program and some words about it.
pub const LONGEST_ALONE_ANSWER: usize = 72 << 10;

/// The question as it arrives.
#[derive(Default)]
pub(super) struct Draft {
    text: String,
    /// Only a model that sees and searches the web can answer.
    needs_eyes: bool,
    photo: Vec<u8>,
    is_too_long: bool,
}

pub(super) struct Alone {
    question: String,
    needs_eyes: bool,
    photo: Vec<u8>,
    written: usize,
}

impl Alone {
    pub(super) fn write(&self, dialect: Dialect, model: &str) -> String {
        match self.needs_eyes {
            true => claude::question_with_eyes(model, &self.question, &self.photo),
            false => dialect.question(model, &[("user", &self.question)], None),
        }
    }

    /// Returns whether so much more still fits into the answer.
    pub(super) fn add(&mut self, bytes: usize) -> bool {
        self.written += bytes;
        self.written <= LONGEST_ALONE_ANSWER
    }
}

impl Picker {
    pub(super) fn needs_eyes(&mut self) {
        if self.turn.is_none() {
            self.alone.needs_eyes = true;
        }
    }

    pub(super) fn add_photo(&mut self, data: &[u8]) {
        if self.turn.is_some() {
            return;
        }
        let draft = &mut self.alone;
        if draft.needs_eyes && draft.photo.len() + data.len() <= MAX_PHOTO {
            draft.photo.extend_from_slice(data);
        } else {
            draft.is_too_long = true;
        }
    }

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
        let Draft {
            text,
            needs_eyes,
            photo,
            is_too_long,
        } = mem::take(&mut self.alone);
        let mut others = VecDeque::new();
        if !is_too_long {
            let strong = self.chosen.iter().filter(|model| match needs_eyes {
                true => model.sees_and_searches(),
                false => model.is_strong(),
            });
            others.extend(strong.cloned());
        }
        let alone = Alone {
            question: text,
            needs_eyes,
            photo,
            written: 0,
        };
        self.turn = Some(Turn {
            alone: Some(alone),
            facts: String::new(),
            open: String::new(),
            is_view: false,
            in_words: false,
            offers: None,
            looked_up: Vec::new(),
            others,
            remote: None,
            draft: None,
        });
        self.ask_next();
    }
}
