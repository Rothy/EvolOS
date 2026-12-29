//! What the questions about sharing look like.

use alloc::{
    format,
    string::{String, ToString},
    vec::Vec,
};
use evolos_elements::{
    flow::{At, Flow, Scroll},
    font::Face,
    layout::plain,
    paint::Rect,
    scene::{Button, Look},
    style::{BUTTON, GROUND, HEADING, INSET, MUTED, RADIUS, SMALL, TEXT, TITLE},
};
use evolos_protocol::{SIGN_IN_ADDRESS, SignIn};
use evolos_setup::{Consent, Consents, Part as Kinds};
use evolos_view_parts::Kind;

use super::offer::{Offer, Part};
use crate::{
    app::{Action, App, Question},
    made::{Open, Origin},
    view::Scene,
};

pub(super) const LIST: i32 = 560;
pub(super) const LETTERS: i32 = 860;
/// Where the text next to a checkbox begins.
const BESIDE_MARK: i32 = 32;
/// A checkbox has room above and below its line of text.
const CLOSER: i32 = 8;
const MOST_PICTURE: i32 = 140;
pub(super) const PERSONAL: &str = "There may be an address or a phone number in it.";
const LICENSE: &str = "By sharing, you say: I may pass this on and share it under the GPL 3 or \
                       later, as the Developer Certificate of Origin says \
                       (developercertificate.org).";
const FROM_NOW_ON: &str = "Until this PC is switched off, EvolOS then shares what is new by itself. \
                           You can change that in EvolOS Setup under Sharing.";

/// What the question about sharing shows.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) enum Page {
    /// All views, or the parts if there is only one.
    #[default]
    Offers,
    /// The parts of one of several views.
    Offer(usize),
    /// The text of a part, or of a file of a driver.
    Part(usize, usize),
}

impl App {
    pub(crate) fn draw_sharing(&mut self, scene: &mut Scene, question: Question) {
        let mut scroll = core::mem::take(&mut self.sharing.scroll);
        // The open views draw their elements.
        let mut open = core::mem::take(&mut self.open);
        match (question, self.sharing.page) {
            (Question::SignIn, _) => self.draw_sign_in(scene, &mut scroll),
            _ if let Some(driver) = &self.sharing.driver => {
                self.draw_driver(scene, &mut scroll, driver);
            }
            _ if let Some(offer) = &self.sharing.old_device_offer => {
                self.draw_old_device(scene, &mut scroll, offer);
            }
            (_, Page::Part(offer, part)) => self.draw_part(scene, &mut scroll, offer, part),
            (_, page) => self.draw_offers(scene, &mut scroll, page, &mut open),
        }
        self.open = open;
        self.sharing.scroll = scroll;
    }

    fn draw_offers(&self, scene: &mut Scene, scroll: &mut Scroll, page: Page, open: &mut [Open]) {
        let offers = &self.sharing.offers;
        let consents = &self.setup.consents;
        let one = match (page, &offers[..]) {
            (Page::Offer(index), _) => offers.get(index).map(|offer| (index, offer)),
            (_, [offer]) => Some((0, offer)),
            _ => None,
        };
        let title = match one {
            Some((_, offer)) if page == Page::Offers => {
                format!("Share \u{201c}{}\u{201d} with everybody?", offer.title)
            }
            Some((_, offer)) => offer.title.clone(),
            None => "Share these views with everybody?".into(),
        };
        let body = |scene: &mut Scene, at: At| {
            let mut flow = Flow::new(at);
            if page == Page::Offers {
                let text = "We check it, and then every EvolOS can use it.";
                flow.add(|at| scene.body(at, text));
            }
            match one {
                Some((index, offer)) => {
                    let open = open
                        .iter_mut()
                        .find(|open| open.origin == Origin::Message(offer.message));
                    flow.add(|at| draw_parts(scene, at, (index, offer), consents, open));
                }
                None => {
                    for (index, offer) in offers.iter().enumerate() {
                        flow.add(|at| draw_offer(scene, at, index, offer, consents));
                    }
                }
            }
            flow.height()
        };
        scene.dialog_with_foot(LIST, &title, scroll, body, |scene, at| {
            if page == Page::Offers {
                let sent = "Only what is chosen and your name at GitHub are sent, never your chat.";
                self.draw_answers(scene, at, sent)
            } else {
                scene.buttons(at, &[back()])
            }
        });
    }

    /// Whether this yes counts for more than the question shows.
    fn is_sharing_from_now_on(&self) -> bool {
        let consents = &self.setup.consents;
        let is_always = Kinds::ALL
            .iter()
            .any(|&part| consents.of(part) == Consent::Always);
        self.sharing.sign_in != SignIn::In && is_always
    }

    pub(super) fn draw_answers(&self, scene: &mut Scene, at: At, sent: &str) -> i32 {
        let mut sent = sent.to_string();
        if self.sharing.sign_in != SignIn::In {
            sent.push_str(" You sign in there with a free account, on your phone.");
        }
        let mut flow = Flow::new(at);
        flow.add(|at| scene.note(at, &sent));
        flow.near(|at| scene.note(at, LICENSE));
        if self.is_sharing_from_now_on() {
            flow.near(|at| scene.note(at, FROM_NOW_ON));
        }
        if self.is_too_long() {
            let text = "That is longer than GitHub takes. Leave something out.";
            flow.add(|at| scene.body(at, text));
        }
        let share = self.can_give_away().then_some(Action::Share);
        let buttons = [
            Button::new(share, "Share", Look::Strong),
            Button::new(Some(Action::Cancel), "Not now", Look::Outlined),
        ];
        flow.add(|at| scene.buttons(at, &buttons));
        flow.height()
    }

    fn draw_part(&self, scene: &mut Scene, scroll: &mut Scroll, offer: usize, part: usize) {
        let offer = self.sharing.offers.get(offer);
        let Some(part) = offer.and_then(|offer| offer.parts.get(part)) else {
            return;
        };
        let title = match part.kind {
            Kind::View => part.name.clone(),
            Kind::Element => format!("Element {}", part.name),
            Kind::Process => format!("Process {}", part.name),
            Kind::Ability => format!("Ability {}", part.name),
        };
        draw_text(scene, scroll, &title, &part.text);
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

/// Every letter that others will see.
pub(super) fn draw_text(scene: &mut Scene, scroll: &mut Scroll, title: &str, text: &str) {
    let body = |scene: &mut Scene, at: At| draw_letters(scene, at, text);
    scene.dialog_with_foot(LETTERS, title, scroll, body, |scene, at| {
        scene.buttons(at, &[back()])
    });
}

pub(super) fn draw_letters(scene: &mut Scene, at: At, text: &str) -> i32 {
    let width = (at.width - 2 * INSET).max(1);
    let page = plain(scene.fonts, text, SMALL, Face::Mono, width);
    let height = page.height + 2 * INSET;
    scene.fill(Rect::new(at.x, at.y, at.width, height), RADIUS, GROUND);
    scene.page(&page, (at.x + INSET, at.y + INSET), MUTED);
    height
}

fn back() -> Button<'static, Action> {
    Button::new(Some(Action::BackToOffers), "Back", Look::Outlined)
}

/// A checkbox with a button at the right that shows more.
fn row(
    scene: &mut Scene,
    at: At,
    (label, is_on, choose): (&str, bool, Option<Action>),
    show: Option<Action>,
) -> i32 {
    let show = show.map(|show| Button::new(Some(show), "Show", Look::Quiet));
    let width = show.as_ref().map_or(0, |show| scene.width_of(show));
    let left = At::new(at.x, at.y, at.width - width);
    let height = scene.checkbox(left, label, is_on, choose);
    if let Some(show) = show {
        let place = Rect::new(at.x + at.width - width, at.y, width, BUTTON);
        scene.shortened_button(place, &show);
    }
    height
}

/// One of several views.
fn draw_offer(scene: &mut Scene, at: At, index: usize, offer: &Offer, consents: &Consents) -> i32 {
    let sent = offer.sent();
    let mut flow = Flow::new(at);
    let can_choose = !sent.is_empty() || offer.blocked(0, consents).is_none();
    let choose = can_choose.then_some(Action::ChooseOffer(index));
    let show = Some(Action::ShowOffer(index));
    flow.add(|at| row(scene, at, (&offer.title, !sent.is_empty(), choose), show));
    let kinds = [
        (Kind::View, "view", "views"),
        (Kind::Element, "element", "elements"),
        (Kind::Process, "process", "processes"),
        (Kind::Ability, "ability", "abilities"),
    ];
    let counts = kinds.iter().filter_map(|&(kind, one, many)| {
        let count = sent.iter().filter(|&&part| offer.parts[part].kind == kind);
        match count.count() {
            0 => None,
            1 => Some(format!("1 {one}")),
            count => Some(format!("{count} {many}")),
        }
    });
    let counts = counts.collect::<Vec<_>>().join(", ");
    flow.near(|at| draw_about(scene, at, &counts));
    flow.height()
}

fn beside(at: At) -> At {
    At::new(at.x + BESIDE_MARK, at.y, at.width - BESIDE_MARK)
}

/// Below a checkbox.
fn draw_about(scene: &mut Scene, at: At, text: &str) -> i32 {
    let at = At::new(at.x, at.y - CLOSER, at.width);
    match scene.note(beside(at), text) {
        0 => 0,
        height => height - CLOSER,
    }
}

fn draw_parts(
    scene: &mut Scene,
    at: At,
    (index, offer): (usize, &Offer),
    consents: &Consents,
    mut open: Option<&mut Open>,
) -> i32 {
    let sent = offer.sent();
    let mut flow = Flow::new(at);
    let is_along = |part: &usize| !offer.is_chosen(*part);
    if sent.iter().any(is_along) {
        let text = "Whatever a chosen part needs goes along. It is grey.";
        flow.add(|at| scene.note(at, text));
    }
    let mut last = None;
    for (place, part) in offer.parts.iter().enumerate() {
        if last.replace(part.kind) != Some(part.kind) {
            let heading = match part.kind {
                Kind::View => "View",
                Kind::Element => "Elements",
                Kind::Process => "Processes",
                Kind::Ability => "Abilities",
            };
            flow.add(|at| scene.heading(at, 3, heading));
        }
        let is_sent = sent.contains(&place);
        let blocked = offer.blocked(place, consents);
        let can_choose = blocked.is_none() && (!is_sent || offer.is_chosen(place));
        let choose = can_choose.then_some(Action::ChoosePart(index, place));
        let show = (!part.text.is_empty()).then_some(Action::ShowPart(index, place));
        flow.near(|at| row(scene, at, (&part.name, is_sent, choose), show));
        if let Some(kind) = blocked {
            let text = never(part, kind);
            flow.near(|at| draw_about(scene, at, &text));
        }
        let about = match part.kind {
            Kind::Ability => "Only its name is sent.",
            _ => part.about.as_str(),
        };
        flow.near(|at| draw_about(scene, at, about));
        if part.looks_personal {
            flow.near(|at| draw_about(scene, at, PERSONAL));
        }
        if let (Kind::Element, Some(open)) = (part.kind, &mut open) {
            flow.near(|at| {
                let view = &mut open.content;
                let height = view.draw_element(&part.name, scene, beside(at), MOST_PICTURE);
                height.unwrap_or(0)
            });
        }
    }
    flow.height()
}

/// Why a part cannot be chosen.
fn never(part: &Part, kind: Kind) -> String {
    let kinds = match kind {
        Kind::View => "views",
        Kind::Element => "elements",
        Kind::Process => "processes",
        Kind::Ability => "abilities",
    };
    if part.kind == kind {
        format!("You never share {kinds}. Setup can change that, under Sharing.")
    } else {
        format!(
            "It needs {kinds}, and you never share these. Setup can change that, under Sharing."
        )
    }
}
