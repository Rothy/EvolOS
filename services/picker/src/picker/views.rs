//! Views from models on other computers: what is wrong with an answer, and who
//! writes the next one.

use super::{Picker, Remote};
use crate::question::Attempt;
use evolos_protocol::End;

impl Picker {
    /// A model that made a mistake gets one chance to correct it.
    pub(super) fn finish_view(&mut self, is_cut: bool) {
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
            Some(Attempt {
                has_schema,
                refused: None,
            }) if !is_cut => {
                let attempt = Attempt {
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

    /// The next model answers, although nothing is wrong with the connection.
    pub(super) fn pass_on(&mut self) {
        if let Some(Remote { id, model, .. }) = self.remote() {
            self.disconnect(*id, model.server);
            self.ask_next();
        }
    }
}
