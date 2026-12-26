//! What the questions about sharing look like.

use alloc::{format, string::ToString};
use evolos_elements::{
    flow::{Flow, Scroll},
    font::Face,
    layout::plain,
    paint::Rect,
    scene::{Button, Look},
    style::{GROUND, HEADING, INSET, MUTED, RADIUS, SMALL, TEXT, TITLE},
};
use evolos_protocol::{SIGN_IN_ADDRESS, SignIn};

use crate::{
    app::{Action, App, Question},
    view::Scene,
};

impl App {
    pub(crate) fn draw_sharing(&mut self, scene: &mut Scene, question: Question) {
        let mut scroll = core::mem::take(&mut self.sharing.scroll);
        if question == Question::SignIn {
            self.draw_sign_in(scene, &mut scroll);
        } else {
            self.draw_offers(scene, &mut scroll);
        }
        self.sharing.scroll = scroll;
    }

    fn draw_offers(&self, scene: &mut Scene, scroll: &mut Scroll) {
        let offers = &self.sharing.offers;
        let title = match &offers[..] {
            [offer] => format!("Share \u{201c}{}\u{201d} with everybody?", offer.title),
            _ => "Share these views with everybody?".into(),
        };
        let mut sent =
            "Only the view and your name at GitHub are sent, never your chat.".to_string();
        if self.sharing.sign_in != SignIn::In {
            sent.push_str(" You sign in there with a free account, on your phone.");
        }
        let license = "By sharing, you say: I may pass this on and share it under the GPL 3 or \
                       later, as the Developer Certificate of Origin says \
                       (developercertificate.org).";
        scene.dialog(&title, scroll, |scene, at| {
            let mut flow = Flow::new(at);
            let text = "We check it, and then every EvolOS can use it.";
            flow.add(|at| scene.body(at, text));
            if offers.len() > 1 {
                for (index, offer) in offers.iter().enumerate() {
                    let action = Some(Action::ChooseOffer(index));
                    flow.add(|at| scene.checkbox(at, &offer.title, offer.is_chosen, action));
                }
            }
            flow.add(|at| scene.note(at, &sent));
            flow.near(|at| scene.note(at, license));
            let label = if self.sharing.shows_text {
                "Hide what is sent"
            } else {
                "Show what is sent"
            };
            let show = Button::new(Some(Action::ShowSent), label, Look::Quiet);
            flow.near(|at| scene.buttons(at, &[show]));
            let chosen = || offers.iter().filter(|offer| offer.is_chosen);
            if self.sharing.shows_text {
                for offer in chosen() {
                    flow.near(|at| {
                        let width = (at.width - 2 * INSET).max(1);
                        let page = plain(scene.fonts, &offer.text, SMALL, Face::Mono, width);
                        let height = page.height + 2 * INSET;
                        let rect = Rect::new(at.x, at.y, at.width, height);
                        scene.fill(rect, RADIUS, GROUND);
                        scene.page(&page, (at.x + INSET, at.y + INSET), MUTED);
                        height
                    });
                }
            }
            let share = chosen().next().map(|_| Action::Share);
            let buttons = [
                Button::new(share, "Share", Look::Strong),
                Button::new(Some(Action::Cancel), "Not now", Look::Outlined),
            ];
            flow.add(|at| scene.buttons(at, &buttons));
            flow.height()
        });
    }

    fn draw_sign_in(&self, scene: &mut Scene, scroll: &mut Scroll) {
        scene.dialog("Sign in at GitHub", scroll, |scene, at| {
            let mut flow = Flow::new(at);
            if let SignIn::Code(code) = &self.sharing.sign_in {
                let mut large = |scene: &mut Scene, before, text, size, face| {
                    flow.add(|at| scene.body(at, before));
                    flow.near(|at| {
                        let page = plain(scene.fonts, text, size, face, at.width);
                        scene.page(&page, (at.x, at.y), TEXT);
                        page.height
                    });
                };
                let before = "Open this address on your phone or on another computer:";
                large(scene, before, SIGN_IN_ADDRESS, HEADING, Face::Bold);
                large(scene, "Then enter this code:", code, TITLE, Face::Mono);
                let text = "EvolOS then shares by itself. It never sees your password, and \
                            forgets the sign-in when you switch this PC off.";
                flow.add(|at| scene.note(at, text));
            } else {
                flow.add(|at| scene.body(at, "GitHub makes a code for you."));
            }
            let cancel = Button::new(Some(Action::Cancel), "Cancel", Look::Outlined);
            flow.add(|at| scene.buttons(at, &[cancel]));
            flow.height()
        });
    }
}
