//! Views from models on other computers: what is wrong with an answer, and who
//! writes the next one.

use super::{LONGEST_PARTS, LONGEST_VIEW, Picker, Remote};
use crate::{message::is_in_parts, question::Attempt};
use alloc::string::String;
use core::mem;
use evolos_actions::looked_up;
use evolos_protocol::{End, Format, ModelEvent, RemoteModel, Server, Speed};
use evolos_view_parts::Parts;

/// How often a model corrects a view in parts.
const MOST_REPAIRS: u32 = 2;
/// For what the chat says about mistakes.
const LONGEST_REPAIR: usize = 16 << 10;

/// A view in parts that may have mistakes.
pub(super) struct Draft {
    by: RemoteModel,
    parts: Parts,
    repairs: u32,
}

impl Picker {
    pub(super) fn begin(&mut self, format: Format) {
        // Corrections need the answer before.
        if format != Format::Repair
            && let Some(answer) = self.messages.last_mut()
        {
            answer.text.clear();
            answer.summary = Some(String::new());
        }
        self.tell(ModelEvent::Begins {
            chat: self.chat,
            format,
        });
    }

    pub(super) fn add_to_view(&mut self, text: &str) {
        let Some(remote) = self.remote_mut() else {
            return;
        };
        remote.view.push_str(text);
        let length = remote.view.len();
        let is_in_parts = remote.attempt.as_ref().is_some_and(Attempt::is_in_parts);
        if !is_in_parts {
            if length > LONGEST_VIEW {
                self.pass_on();
            }
        } else if length > LONGEST_PARTS {
            self.do_without_parts(End::TooLong);
        } else {
            self.tell_text(text);
        }
    }

    pub(super) fn finish_view(&mut self, is_cut: bool) {
        let attempt = self.remote().and_then(|remote| remote.attempt.as_ref());
        match attempt.is_some_and(Attempt::is_in_parts) {
            true if is_cut => self.do_without_parts(End::TooLong),
            true => self.finish_parts(),
            false => self.finish_json(is_cut),
        }
    }

    /// Whether the parts work is up to the chat, which can open them.
    fn finish_parts(&mut self) {
        let Some(turn) = &mut self.turn else {
            return;
        };
        let Some(remote) = &mut turn.remote else {
            return;
        };
        let text = mem::take(&mut remote.view);
        let (before, repairs) = match turn.draft.take() {
            Some(draft) => (draft.parts, draft.repairs),
            None if is_in_parts(&turn.open) => (Parts::read(&turn.open).unwrap_or_default(), 0),
            None => (Parts::default(), 0),
        };
        let result = before.changed_by(&text);
        if result.is_err() && matches!(remote.model.server, Server::Computer(_)) {
            return self.do_without_parts(End::Unable);
        }
        let (parts, text) = match result {
            Ok(parts) => {
                let text = parts.write();
                (parts, text)
            }
            Err(_) => (before, text),
        };
        turn.draft = Some(Draft {
            by: remote.model.clone(),
            parts,
            repairs,
        });
        if let Some(answer) = self.messages.last_mut() {
            answer.text = text;
        }
        self.finish_remote(End::Finished);
    }

    /// The chat found mistakes in the last answer.
    pub(super) fn repair(&mut self, text: &str, is_last: bool) {
        if self.repair.len() + text.len() <= LONGEST_REPAIR {
            self.repair.push_str(text);
        }
        if !is_last {
            return;
        }
        let repair = mem::take(&mut self.repair);
        self.turn = self.tried.take();
        let Some(draft) = self.turn.as_mut().and_then(|turn| turn.draft.as_mut()) else {
            return self.finish(End::Unable, Speed::default());
        };
        draft.repairs += 1;
        let (model, is_over) = (draft.by.clone(), draft.repairs > MOST_REPAIRS);
        if !self.chosen.contains(&model) || !self.is_usable(&model) {
            return self.ask_next();
        }
        self.tell_by(Some(model.clone()));
        if is_over {
            return self.ask_for_json(model, End::Unable);
        }
        self.begin(Format::Repair);
        let repair = Some(repair);
        self.ask_remote(model, Some(Attempt::Parts { repair }));
    }

    /// This model cannot write in parts.
    fn do_without_parts(&mut self, end: End) {
        if let Some(Remote { id, model, .. }) = self.remote() {
            let (id, model) = (*id, model.clone());
            self.disconnect(id, model.server);
            self.ask_for_json(model, end);
        }
    }

    /// Small models at home do better if a schema holds them. Whoever writes
    /// one JSON object cannot change a view in parts, though.
    fn ask_for_json(&mut self, model: RemoteModel, end: End) {
        let Some(turn) = &mut self.turn else {
            return;
        };
        turn.remote = None;
        turn.draft = None;
        if matches!(model.server, Server::Cloud(_)) || is_in_parts(&turn.open) {
            return self.finish(end, Speed::default());
        }
        self.begin(Format::Json);
        if self.has_nothing_ready(Some(&model)) {
            return self.answer_with_nothing();
        }
        let attempt = Attempt::Json {
            has_schema: true,
            refused: None,
        };
        self.ask_remote(model, Some(attempt));
    }

    /// A model that made a mistake gets one chance to correct it.
    fn finish_json(&mut self, is_cut: bool) {
        let Some(turn) = &self.turn else {
            return;
        };
        let Some(remote) = &turn.remote else {
            return;
        };
        let view = remote.view.clone();
        let result = match turn.offers_for(&remote.model.name, false) {
            Some(offers) => offers.check(&view),
            None => evolos_views::check(&view).map(|_| ()),
        };
        let Err(refused) = result else {
            self.write(&view);
            return self.finish_remote(End::Finished);
        };
        match &remote.attempt {
            Some(Attempt::Json {
                has_schema,
                refused: None,
            }) if !is_cut => {
                let attempt = Attempt::Json {
                    has_schema: *has_schema,
                    refused: Some((view, refused.model)),
                };
                self.ask_again(attempt);
            }
            _ => self.pass_on(),
        }
    }

    pub(super) fn ask_again(&mut self, attempt: Attempt) {
        if let Some(Remote { id, model, .. }) = self.remote() {
            let (id, model) = (*id, model.clone());
            self.disconnect(id, model.server);
            self.ask_remote(model, Some(attempt));
        }
    }

    /// Gives the model what it looks up before it answers, and returns whether it did.
    pub(super) fn looks_up(&mut self) -> bool {
        let wish = self.remote().and_then(|remote| looked_up(&remote.held));
        let (Some(subject), Some(turn)) = (wish, &mut self.turn) else {
            return false;
        };
        if turn.looked_up.contains(&subject) {
            return false;
        }
        turn.looked_up.push(subject);
        if let Some(Remote { id, model, .. }) = self.remote() {
            let (id, model) = (*id, model.clone());
            self.disconnect(id, model.server);
            self.ask_remote(model, None);
        }
        true
    }

    /// The next model answers, although nothing is wrong with the connection.
    fn pass_on(&mut self) {
        if let Some(Remote { id, model, .. }) = self.remote() {
            self.disconnect(*id, model.server);
            self.ask_next();
        }
    }
}
