//! Giving away what the AI found out about an old device, so that nobody else
//! has to begin again.

#[cfg(test)]
mod tests;

use alloc::{format, string::String, vec::Vec};
use evolos_elements::flow::{At, Flow, Scroll};
use evolos_protocol::{MAX_SHARING, SharingProblem, SharingRequest, parts};
use evolos_views::looks_personal;

use super::{
    Share,
    page::{LETTERS, PERSONAL, draw_letters},
};
use crate::{
    app::{App, Effect},
    view::Scene,
};

/// The question shows every letter of it.
pub(super) struct OldDeviceOffer {
    name: String,
    text: String,
}

impl App {
    /// The name of the device, an empty line and what the AI noted.
    fn old_device(&self) -> Option<OldDeviceOffer> {
        let (name, notes) = self.analysis.results()?;
        let text = format!("{name}\n\n{notes}");
        let name = name.into();
        Some(OldDeviceOffer { name, text })
    }

    /// What the view offers, if there is something that others do not have.
    pub(crate) fn old_device_button(&self) -> Option<&'static str> {
        if !self.can_share() || self.sending() >= MAX_SHARING {
            return None;
        }
        let text = self.old_device()?.text;
        match &self.sharing.old_device {
            Some((old, share)) if *old == text => match share {
                Share::New | Share::Asked | Share::Stopped(_) => Some("Share"),
                // The same text would fail again.
                Share::Failed(SharingProblem::OldDevice | SharingProblem::TooLong) => None,
                Share::Failed(_) => Some("Share again"),
                Share::Sent(_) | Share::Shared { .. } => None,
            },
            Some((_, Share::Sent(_))) => None,
            _ => Some("Share"),
        }
    }

    pub(crate) fn share_old_device(&mut self) {
        if self.old_device_button().is_some()
            && let Some(offer) = self.old_device()
        {
            self.sharing.old_device = Some((offer.text.clone(), Share::Asked));
            self.ask_to_share_these(Vec::new(), None);
            self.sharing.old_device_offer = Some(offer);
        }
    }

    /// The person wanted it at the beginning, and leaves the device now or is
    /// done with it. Asks once for each text.
    pub(crate) fn offer_old_device(&mut self) {
        let text = self.old_device().map(|offer| offer.text);
        let last = self.sharing.old_device.as_ref().map(|(text, _)| text);
        let is_new = text.is_some() && text.as_ref() != last;
        if self.analysis.wants_to_share() && is_new && self.question.is_none() {
            self.share_old_device();
        }
    }

    /// The view says whether and how far.
    pub(crate) fn show_old_device_share(&mut self) {
        let note = self.sharing.old_device.as_ref();
        let note = note.and_then(|(_, share)| share.note());
        let (can_share, button) = (self.can_share(), self.old_device_button());
        self.analysis.set_sharing(can_share, button, note);
    }

    pub(super) fn give_old_device_away(&mut self, offer: OldDeviceOffer) {
        let id = self.next_contribution();
        let all: Vec<&str> = parts(&offer.text).collect();
        let requests = (1..).zip(&all).map(|(number, part)| {
            Effect::Sharing(SharingRequest::OldDevice {
                id,
                text: (*part).into(),
                last: number == all.len(),
            })
        });
        self.effects.extend(requests);
        self.sharing.old_device = Some((offer.text, Share::Sent(id)));
    }

    pub(super) fn draw_old_device(
        &self,
        scene: &mut Scene,
        scroll: &mut Scroll,
        offer: &OldDeviceOffer,
    ) {
        let title = format!(
            "Share this about \u{201c}{}\u{201d} with everybody?",
            offer.name
        );
        let body = |scene: &mut Scene, at: At| {
            let mut flow = Flow::new(at);
            let text = "It saves the next person all this work. People check it first.";
            flow.add(|at| scene.body(at, text));
            if looks_personal(&offer.text) && offer.text.contains('@') {
                flow.add(|at| scene.note(at, PERSONAL));
            }
            flow.add(|at| draw_letters(scene, at, &offer.text));
            flow.height()
        };
        let sent =
            "Only this text and your name at GitHub are sent, never your photos or your chat.";
        scene.dialog_with_foot(LETTERS, &title, scroll, body, |scene, at| {
            self.draw_answers(scene, at, sent)
        });
    }
}
