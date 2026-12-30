//! Giving away a driver that the person built and that works with the device.

#[cfg(test)]
mod tests;

use alloc::{format, vec::Vec};
use evolos_driver_files::{File, SharedDriver};
use evolos_elements::{
    flow::{At, Flow, Scroll},
    paint::Rect,
    scene::{Button, Look},
    style::BUTTON,
};
use evolos_protocol::{DeviceIds, MAX_SHARING, SharingProblem, SignIn};
use evolos_setup::{Consent, Part};
use evolos_views::looks_personal;

use super::{
    Page, Share,
    page::{LIST, PERSONAL, draw_text},
};
use crate::{
    app::{Action, App, Effect},
    view::Scene,
};

/// What each file tells others.
const ABOUT: [&str; 4] = [
    "The name and the number of the device.",
    "The program that runs on your PC.",
    "What the model worked from, and how it describes the device.",
    "That you used it with this device, and that it works.",
];

/// The question shows the files that others will see.
pub(super) struct DriverOffer {
    driver: SharedDriver,
    files: [File; 4],
}

impl DriverOffer {
    fn looks_personal(&self) -> bool {
        self.files.iter().any(is_personal)
    }
}

/// Programs and tables are full of numbers, which are not for a phone.
fn is_personal(file: &File) -> bool {
    file.text.contains('@') && looks_personal(&file.text)
}

impl App {
    fn may_share_drivers(&self) -> bool {
        self.can_share()
            && self.setup.consents.of(Part::Driver) != Consent::Never
            && self.sending() < MAX_SHARING
    }

    /// The person just said that it works, and knows now what it is worth.
    pub(crate) fn offer_driver(&mut self, ids: DeviceIds) {
        if self.question.is_some() || !self.may_share_drivers() {
            return;
        }
        let Some(offer) = self.driver_offer(ids) else {
            return;
        };
        let is_always = self.setup.consents.of(Part::Driver) == Consent::Always;
        if is_always && self.sharing.sign_in == SignIn::In && !offer.looks_personal() {
            self.give_driver_away(&offer);
        } else {
            self.ask_to_share_driver(offer);
        }
    }

    pub(crate) fn share_driver(&mut self, ids: DeviceIds) {
        if self.driver_button(ids).is_some()
            && let Some(offer) = self.driver_offer(ids)
        {
            self.ask_to_share_driver(offer);
        }
    }

    fn driver_offer(&mut self, ids: DeviceIds) -> Option<DriverOffer> {
        let mut driver = self.kept.driver_for(ids)?.clone();
        if driver.device.evolos.is_empty() {
            // An older EvolOS did not note it. The driver runs with this one now.
            driver.device.evolos = self.setup.computer.version.clone();
        }
        match driver.files() {
            Ok(files) => Some(DriverOffer { driver, files }),
            Err(problem) => {
                self.kept.set_share(ids, Share::Failed(problem));
                None
            }
        }
    }

    fn ask_to_share_driver(&mut self, offer: DriverOffer) {
        self.ask_to_share_these(Vec::new(), Some(offer));
    }

    pub(super) fn give_driver_away(&mut self, offer: &DriverOffer) {
        let id = self.next_contribution();
        let requests = offer.driver.requests(id);
        self.effects
            .extend(requests.into_iter().map(Effect::Sharing));
        self.kept
            .set_share(offer.driver.device.ids(), Share::Sent(id));
    }

    /// What the card of a device offers, if its driver can be shared.
    pub(crate) fn driver_button(&self, ids: DeviceIds) -> Option<&'static str> {
        if self.kept.origin_of(ids).is_some() {
            return None;
        }
        let label = match self.kept.share_of(ids) {
            None | Some(Share::New | Share::Asked | Share::Stopped(_)) => "Share",
            // The same files would fail again.
            Some(Share::Failed(SharingProblem::Driver | SharingProblem::TooLong)) => return None,
            Some(Share::Failed(_)) => "Share again",
            Some(Share::Sent(_) | Share::Shared { .. }) => return None,
        };
        self.may_share_drivers().then_some(label)
    }

    pub(super) fn draw_driver(&self, scene: &mut Scene, scroll: &mut Scroll, offer: &DriverOffer) {
        if let Page::Part(_, file) = self.sharing.page {
            if let Some(file) = offer.files.get(file) {
                draw_text(scene, scroll, file.name, &file.text);
            }
            return;
        }
        let title = format!("Share your driver for {}?", offer.driver.title());
        let body = |scene: &mut Scene, at: At| {
            let mut flow = Flow::new(at);
            let text = "It helps others with the same device. People check it first.";
            flow.add(|at| scene.body(at, text));
            for (place, (file, about)) in offer.files.iter().zip(ABOUT).enumerate() {
                let show = Button::new(Some(Action::ShowPart(0, place)), "Show", Look::Quiet);
                flow.add(|at| draw_file(scene, at, (file.name, about), &show));
                if is_personal(file) {
                    flow.near(|at| scene.note(at, PERSONAL));
                }
            }
            flow.height()
        };
        let sent = "Only these files and your name at GitHub are sent, never your chat.";
        scene.dialog_with_foot(LIST, &title, scroll, body, |scene, at| {
            self.draw_answers(scene, at, sent)
        });
    }
}

fn draw_file(scene: &mut Scene, at: At, (name, about): (&str, &str), show: &Button<Action>) -> i32 {
    let width = scene.width_of(show);
    let left = At::new(at.x, at.y, at.width - width);
    let mut flow = Flow::new(left);
    flow.add(|at| scene.body(at, name));
    flow.near(|at| scene.note(at, about));
    let height = flow.height().max(BUTTON);
    let place = Rect::new(
        at.x + left.width,
        at.y + (height - BUTTON) / 2,
        width,
        BUTTON,
    );
    scene.shortened_button(place, show);
    height
}
