//! Giving away the views and drivers that the model built, if the user wants that.

mod driver;
mod offer;
mod old_device;
mod page;
#[cfg(test)]
pub(crate) mod tests;

use alloc::{
    format,
    string::{String, ToString},
    vec::Vec,
};
use driver::DriverOffer;
use evolos_elements::flow::Scroll;
use evolos_protocol::{
    FetchProblem, MAX_SHARING, SharingEvent, SharingProblem, SharingRequest, SignIn, parts,
};
use evolos_setup::{Consent, Part, key_of};
use evolos_view_parts::Parts;
use evolos_views::shareable;
use offer::Offer;
use old_device::OldDeviceOffer;
pub(crate) use page::Page;

use crate::{
    app::{Action, App, Effect, Question, View},
    made::is_in_parts,
};

/// How far a view or a driver is on its way to everybody.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum Share {
    /// The model built it, and the user was not asked yet.
    New,
    Asked,
    /// The sharing cell knows it under this number.
    Sent(u32),
    /// The user stopped it, perhaps too late.
    Stopped(u32),
    Shared {
        number: u32,
        by: String,
    },
    Failed(SharingProblem),
}

#[derive(Default)]
pub(crate) struct Sharing {
    /// Its cell runs.
    is_there: bool,
    sign_in: SignIn,
    offers: Vec<Offer>,
    /// In the question instead of views.
    driver: Option<DriverOffer>,
    /// In the question instead of views.
    old_device_offer: Option<OldDeviceOffer>,
    /// The last text about an old device that the person was asked about.
    old_device: Option<(String, Share)>,
    page: Page,
    /// Where the user was before this page.
    before: Vec<(Page, Scroll)>,
    pub scroll: Scroll,
    /// Sent so far.
    count: u32,
}

impl Sharing {
    /// What the open question is about.
    pub(crate) fn question_key(&self) -> u64 {
        let offers: Vec<_> = self.offers.iter().map(|offer| offer.message).collect();
        let others = (self.driver.is_some(), self.old_device_offer.is_some());
        key_of(&(&self.sign_in, self.page, offers, others))
    }

    /// The person said no, so nothing of it stays in the question.
    pub(crate) fn forget_offer(&mut self) {
        self.driver = None;
        self.old_device_offer = None;
    }
}

impl App {
    pub fn sharing_connected(&mut self) {
        self.sharing_lost();
        self.sharing.is_there = true;
    }

    pub fn sharing_lost(&mut self) {
        self.sharing.is_there = false;
        let problem = match core::mem::take(&mut self.sharing.sign_in) {
            SignIn::In => SharingProblem::Unconfirmed,
            _ => SharingProblem::Connection(FetchProblem::Broken),
        };
        self.end_sending(|_| Share::Failed(problem));
        self.close_sign_in();
    }

    pub fn sharing(&mut self, event: SharingEvent) {
        match event {
            SharingEvent::State(sign_in) => self.sharing.sign_in = sign_in,
            SharingEvent::Shared { id, number, by } => {
                self.sent(id, &Share::Shared { number, by });
            }
            SharingEvent::Failed { id, problem } => self.sent(id, &Share::Failed(problem)),
        }
        self.close_sign_in();
        self.open_sign_in();
    }

    /// The code can come at any time, because the sign-in can end while EvolOS
    /// shares without asking. It waits while the user is in the setup or in a view
    /// of the model.
    pub(crate) fn open_sign_in(&mut self) {
        let has_code = matches!(self.sharing.sign_in, SignIn::Code(_));
        let is_away = matches!(self.view, View::Setup | View::Made(_));
        if has_code && self.is_sending() && self.question.is_none() && !is_away {
            self.sharing.scroll = Scroll::default();
            self.question = Some(Question::SignIn);
            self.focus = Some(Action::Cancel);
        }
    }

    fn sending(&self) -> usize {
        let views = self.messages.iter().filter_map(|it| it.view.as_ref());
        let views = views.filter_map(|view| view.share.as_ref());
        let drivers = self.kept.drivers().iter();
        let all = views.chain(drivers.filter_map(|it| it.share.as_ref()));
        let old_device = self.sharing.old_device.iter().map(|(_, share)| share);
        let all = all.chain(old_device);
        all.filter(|share| matches!(share, Share::Sent(_))).count()
    }

    pub(crate) fn is_sending(&self) -> bool {
        self.sending() > 0
    }

    fn all_shares(&mut self) -> impl Iterator<Item = &mut Share> {
        let views = self.messages.iter_mut().filter_map(|it| it.view.as_mut());
        let views = views.filter_map(|view| view.share.as_mut());
        let old_device = self.sharing.old_device.iter_mut();
        let old_device = old_device.map(|(_, share)| share);
        views.chain(self.kept.driver_shares()).chain(old_device)
    }

    fn sent(&mut self, id: u32, result: &Share) {
        let ways = [Share::Sent(id), Share::Stopped(id)];
        for share in self.all_shares().filter(|share| ways.contains(share)) {
            *share = result.clone();
        }
    }

    fn end_sending(&mut self, result: impl Fn(u32) -> Share) {
        for share in self.all_shares() {
            if let Share::Sent(id) = *share {
                *share = result(id);
            }
        }
    }

    fn close_sign_in(&mut self) {
        let is_needed = self.is_sending() && self.sharing.sign_in != SignIn::In;
        if self.question == Some(Question::SignIn) && !is_needed {
            self.question = None;
            self.focus = None;
        }
    }

    pub(crate) fn stop_sharing(&mut self) {
        self.effects.push(Effect::Sharing(SharingRequest::Stop));
        self.end_sending(Share::Stopped);
    }

    fn can_share(&self) -> bool {
        self.sharing.is_there && self.setup.is_online()
    }

    /// Whether the settings allow any part of this view.
    fn is_shareable(&self, view: &str) -> bool {
        let kinds = [Part::View, Part::Element, Part::Logic];
        let kinds = if is_in_parts(view) {
            &kinds[..]
        } else {
            &kinds[..1]
        };
        let consents = &self.setup.consents;
        kinds
            .iter()
            .any(|&kind| consents.of(kind) != Consent::Never)
    }

    /// The user goes from a view to the chat, and knows now what it is worth.
    pub(crate) fn leave_view(&mut self) {
        if self.is_trying_camera() {
            // There the person says whether it works.
            return self.show(View::Workshop);
        }
        self.show(View::Chat);
        if self.question.is_some() || !self.can_share() {
            return;
        }
        let is_signed_in = self.sharing.sign_in == SignIn::In;
        let consents = self.setup.consents;
        let mut offers = Vec::new();
        for message in 0..self.messages.len() {
            // The rest keeps its flag for the next time.
            if self.sending() + offers.len() >= MAX_SHARING {
                break;
            }
            if !self.is_new_and_known(message) {
                continue;
            }
            let Some(offer) = self.offer(message) else {
                continue;
            };
            if offer.blocked(0, &consents).is_some() {
                self.set_share(message, Share::New);
            } else if is_signed_in && offer.is_always_shared(&consents) && !offer.is_too_long() {
                self.give_away(&offer);
            } else {
                offers.push(offer);
            }
        }
        self.ask_to_share(offers);
    }

    pub(crate) fn share_view(&mut self, message: usize) {
        if self.share_button(message).is_some() {
            let offer = self.offer(message);
            self.ask_to_share(offer.into_iter().collect());
        }
    }

    fn set_share(&mut self, message: usize, share: Share) {
        let answer = self.messages.get_mut(message);
        if let Some(view) = answer.and_then(|answer| answer.view.as_mut()) {
            view.share = Some(share);
        }
    }

    /// Marks the view, so that nobody asks a second time.
    fn offer(&mut self, message: usize) -> Option<Offer> {
        let answer = self.messages.get_mut(message)?;
        let view = answer.view.as_mut()?;
        view.share.as_ref()?;
        let title = view.title("View");
        let offer = if is_in_parts(&answer.text) {
            let parts = Parts::read(&answer.text).ok();
            parts.map(|parts| Offer::in_parts(message, title, &parts))
        } else {
            shareable(&answer.text).map(|ready| Offer::whole(message, title, ready))
        };
        view.share = offer.as_ref().map(|_| Share::Asked);
        let mut offer = offer?;
        offer.allow(&self.setup.consents);
        Some(offer)
    }

    fn ask_to_share(&mut self, offers: Vec<Offer>) {
        if !offers.is_empty() {
            self.ask_to_share_these(offers, None);
        }
    }

    fn ask_to_share_these(&mut self, offers: Vec<Offer>, driver: Option<DriverOffer>) {
        self.sharing.offers = offers;
        self.sharing.driver = driver;
        self.sharing.old_device_offer = None;
        self.sharing.page = Page::default();
        self.sharing.before.clear();
        self.sharing.scroll = Scroll::default();
        self.question = Some(Question::Share);
        self.focus = Some(Action::Cancel);
    }

    fn is_too_long(&self) -> bool {
        self.sharing.offers.iter().any(Offer::is_too_long)
    }

    fn can_give_away(&self) -> bool {
        if self.sharing.driver.is_some() || self.sharing.old_device_offer.is_some() {
            return true;
        }
        let mut offers = self.sharing.offers.iter();
        offers.any(|offer| !offer.sent().is_empty()) && !self.is_too_long()
    }

    /// The user agreed to what the question shows.
    pub(crate) fn share(&mut self) {
        if !self.can_give_away() {
            return;
        }
        let offers = core::mem::take(&mut self.sharing.offers);
        for offer in offers.iter().filter(|offer| !offer.sent().is_empty()) {
            self.give_away(offer);
        }
        if let Some(driver) = self.sharing.driver.take() {
            self.give_driver_away(&driver);
        }
        if let Some(offer) = self.sharing.old_device_offer.take() {
            self.give_old_device_away(offer);
        }
        self.sharing.scroll = Scroll::default();
        self.question = Some(Question::SignIn);
        self.focus = Some(Action::Cancel);
        self.close_sign_in();
    }

    fn next_contribution(&mut self) -> u32 {
        self.sharing.count = self.sharing.count.wrapping_add(1);
        self.sharing.count
    }

    fn give_away(&mut self, offer: &Offer) {
        let id = self.next_contribution();
        let text = offer.text();
        let mut rest = parts(&text).peekable();
        while let Some(part) = rest.next() {
            self.effects.push(Effect::Sharing(SharingRequest::View {
                id,
                text: part.to_string(),
                last: rest.peek().is_none(),
            }));
        }
        self.set_share(offer.message, Share::Sent(id));
    }

    pub(crate) fn choose_offer(&mut self, index: usize) {
        if let Some(offer) = self.sharing.offers.get_mut(index) {
            offer.choose_all(&self.setup.consents);
        }
    }

    pub(crate) fn choose_part(&mut self, offer: usize, part: usize) {
        if let Some(offer) = self.sharing.offers.get_mut(offer) {
            offer.choose(part, &self.setup.consents);
        }
    }

    pub(crate) fn show_page(&mut self, page: Page) {
        let sharing = &mut self.sharing;
        let before = core::mem::replace(&mut sharing.page, page);
        let scroll = core::mem::take(&mut sharing.scroll);
        sharing.before.push((before, scroll));
        self.focus = Some(Action::BackToOffers);
    }

    /// Returns whether there was a page before this one.
    pub(crate) fn leave_page(&mut self) -> bool {
        let Some((before, scroll)) = self.sharing.before.pop() else {
            return false;
        };
        let left = core::mem::replace(&mut self.sharing.page, before);
        self.sharing.scroll = scroll;
        self.focus = Some(match left {
            Page::Offers => Action::Cancel,
            Page::Offer(offer) => Action::ShowOffer(offer),
            Page::Part(offer, part) => Action::ShowPart(offer, part),
        });
        true
    }

    /// What the card of a view offers, if it can be shared.
    pub(crate) fn share_button(&self, message: usize) -> Option<(Action, &'static str)> {
        let answer = self.messages.get(message)?;
        let view = answer.view.as_ref()?;
        let label = match view.share.as_ref()? {
            Share::New | Share::Asked | Share::Stopped(_) => "Share",
            Share::Failed(_) => "Share again",
            Share::Sent(_) | Share::Shared { .. } => return None,
        };
        let is_possible =
            self.can_share() && self.is_shareable(&answer.text) && self.sending() < MAX_SHARING;
        is_possible.then_some((Action::ShareView(message), label))
    }
}

impl Share {
    /// For the card of the view or of the device.
    pub fn note(&self) -> Option<String> {
        match self {
            Share::New | Share::Asked | Share::Stopped(_) => None,
            Share::Sent(_) => Some("Sharing".into()),
            Share::Shared { number, by } => {
                Some(format!("Shared as number {number} by {by}, thank you"))
            }
            Share::Failed(SharingProblem::Unconfirmed) => {
                let text = "GitHub did not confirm it. Look there before you share it again";
                Some(text.into())
            }
            Share::Failed(problem) => Some(format!("Not shared: {}", sentence(*problem))),
        }
    }
}

fn sentence(problem: SharingProblem) -> String {
    match problem {
        SharingProblem::View => "EvolOS cannot send this view",
        SharingProblem::Connection(problem) => match problem {
            FetchProblem::Address | FetchProblem::Unreachable | FetchProblem::Offline => {
                "GitHub is out of reach"
            }
            FetchProblem::Random => "this processor is too old for encryption",
            FetchProblem::Date => "the clock of this PC is wrong",
            FetchProblem::Identity => "somebody else answered instead of GitHub",
            FetchProblem::Refused(_) | FetchProblem::Broken => "the connection broke",
        },
        SharingProblem::TooLate => "nobody entered the code in time",
        SharingProblem::Denied => "you said no at GitHub",
        SharingProblem::SignedOut => "please sign in again",
        SharingProblem::Refused(status) => return format!("GitHub refused it with {status}"),
        SharingProblem::Unconfirmed => "GitHub did not confirm it",
        SharingProblem::TooLong => "it is longer than GitHub takes",
        SharingProblem::Driver => "EvolOS cannot send this driver",
        SharingProblem::OldDevice => "EvolOS cannot send this text",
    }
    .into()
}
