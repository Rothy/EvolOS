//! Giving away the views that the model built, if the user wants that.

mod page;
#[cfg(test)]
mod tests;

use alloc::{
    format,
    string::{String, ToString},
    vec::Vec,
};
use evolos_elements::flow::Scroll;
use evolos_protocol::{
    FetchProblem, MAX_SHARING, SharingEvent, SharingProblem, SharingRequest, SignIn, parts,
};
use evolos_setup::{Consent, Part};
use evolos_views::shareable;

use crate::app::{Action, App, Effect, Question, View};

/// How far a view is on its way to everybody.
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

/// A view in the question.
struct Offer {
    message: usize,
    title: String,
    /// Exactly what is sent.
    text: String,
    is_chosen: bool,
}

#[derive(Default)]
pub(crate) struct Sharing {
    /// Its cell runs.
    is_there: bool,
    sign_in: SignIn,
    offers: Vec<Offer>,
    shows_text: bool,
    pub scroll: Scroll,
    /// Sent so far.
    count: u32,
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
    /// shares without asking. It waits until the user is in the chat.
    pub(crate) fn open_sign_in(&mut self) {
        let has_code = matches!(self.sharing.sign_in, SignIn::Code(_));
        if has_code && self.is_sending() && self.question.is_none() && self.view == View::Chat {
            self.sharing.scroll = Scroll::default();
            self.question = Some(Question::SignIn);
            self.focus = Some(Action::Cancel);
        }
    }

    fn sending(&self) -> usize {
        let views = self.messages.iter().filter_map(|it| it.view.as_ref());
        views
            .filter(|view| matches!(view.share, Some(Share::Sent(_))))
            .count()
    }

    fn is_sending(&self) -> bool {
        self.sending() > 0
    }

    fn sent(&mut self, id: u32, result: &Share) {
        let ways = [Share::Sent(id), Share::Stopped(id)];
        let views = self.messages.iter_mut().filter_map(|it| it.view.as_mut());
        for share in views.filter_map(|view| view.share.as_mut()) {
            if ways.contains(share) {
                *share = result.clone();
            }
        }
    }

    fn end_sending(&mut self, result: impl Fn(u32) -> Share) {
        let views = self.messages.iter_mut().filter_map(|it| it.view.as_mut());
        for share in views.filter_map(|view| view.share.as_mut()) {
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
        self.sharing.is_there
            && self.setup.is_online()
            && self.setup.consents.of(Part::View) != Consent::Never
    }

    /// The user goes from a view to the chat, and knows now what it is worth.
    pub(crate) fn leave_view(&mut self) {
        self.show(View::Chat);
        if self.question.is_some() || !self.can_share() {
            return;
        }
        let is_signed_in = self.sharing.sign_in == SignIn::In;
        let is_always = self.setup.consents.of(Part::View) == Consent::Always;
        let mut offers = Vec::new();
        for message in 0..self.messages.len() {
            // The rest keeps its flag for the next time.
            if self.sending() + offers.len() >= MAX_SHARING {
                break;
            }
            if !self.is_new_and_known(message) {
                continue;
            }
            match self.offer(message) {
                Some((offer, false)) if is_always && is_signed_in => self.give_away(offer),
                Some((offer, _)) => offers.push(offer),
                None => {}
            }
        }
        self.ask_to_share(offers);
    }

    pub(crate) fn share_view(&mut self, message: usize) {
        if self.share_button(message).is_some() {
            let offer = self.offer(message).map(|(offer, _)| offer);
            self.ask_to_share(offer.into_iter().collect());
        }
    }

    /// Also tells whether it looks personal. Marks the view, so that nobody
    /// asks a second time.
    fn offer(&mut self, message: usize) -> Option<(Offer, bool)> {
        let answer = self.messages.get_mut(message)?;
        let view = answer.view.as_mut()?;
        view.share.as_ref()?;
        let Some(ready) = shareable(&answer.text) else {
            view.share = None;
            return None;
        };
        view.share = Some(Share::Asked);
        let offer = Offer {
            message,
            title: view.title("View"),
            text: ready.text,
            is_chosen: true,
        };
        Some((offer, ready.looks_personal))
    }

    fn ask_to_share(&mut self, offers: Vec<Offer>) {
        if offers.is_empty() {
            return;
        }
        self.sharing.offers = offers;
        self.sharing.shows_text = false;
        self.sharing.scroll = Scroll::default();
        self.question = Some(Question::Share);
        self.focus = Some(Action::Cancel);
    }

    /// The user agreed to what the question shows.
    pub(crate) fn share(&mut self) {
        let offers = core::mem::take(&mut self.sharing.offers);
        for offer in offers.into_iter().filter(|offer| offer.is_chosen) {
            self.give_away(offer);
        }
        self.sharing.scroll = Scroll::default();
        self.question = Some(Question::SignIn);
        self.focus = Some(Action::Cancel);
        self.close_sign_in();
    }

    fn give_away(&mut self, offer: Offer) {
        self.sharing.count = self.sharing.count.wrapping_add(1);
        let id = self.sharing.count;
        let mut rest = parts(&offer.text).peekable();
        while let Some(part) = rest.next() {
            self.effects.push(Effect::Sharing(SharingRequest::View {
                id,
                text: part.to_string(),
                last: rest.peek().is_none(),
            }));
        }
        if let Some(view) = &mut self.messages[offer.message].view {
            view.share = Some(Share::Sent(id));
        }
    }

    pub(crate) fn choose_offer(&mut self, index: usize) {
        if let Some(offer) = self.sharing.offers.get_mut(index) {
            offer.is_chosen = !offer.is_chosen;
        }
    }

    pub(crate) fn show_sent(&mut self) {
        self.sharing.shows_text = !self.sharing.shows_text;
    }

    /// What the card of a view offers, if it can be shared.
    pub(crate) fn share_button(&self, message: usize) -> Option<(Action, &'static str)> {
        let view = self.messages.get(message)?.view.as_ref()?;
        let label = match view.share.as_ref()? {
            Share::New | Share::Asked | Share::Stopped(_) => "Share",
            Share::Failed(_) => "Share again",
            Share::Sent(_) | Share::Shared { .. } => return None,
        };
        let is_possible = self.can_share() && self.sending() < MAX_SHARING;
        is_possible.then_some((Action::ShareView(message), label))
    }
}

impl Share {
    /// For the card of the view.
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
    }
    .into()
}
