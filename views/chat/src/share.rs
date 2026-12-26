//! Giving away the views that the model built, if the user wants that.

use alloc::{
    format,
    string::{String, ToString},
    vec::Vec,
};
use evolos_elements::{
    flow::{Flow, Scroll},
    font::Face,
    layout::plain,
    paint::Rect,
    scene::{Button, Look},
    style::{GROUND, HEADING, INSET, MUTED, RADIUS, SMALL, TEXT, TITLE},
};
use evolos_protocol::{
    FetchProblem, MAX_SHARING, SIGN_IN_ADDRESS, SharingEvent, SharingProblem, SharingRequest,
    SignIn, parts,
};
use evolos_setup::{Consent, Part};
use evolos_views::shareable;

use crate::{
    app::{Action, App, Effect, Question, View},
    view::Scene,
};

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

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        app::{
            Author,
            tests::{caused, click, done, is_shown, press, started, text, write},
        },
        wish::tests::online,
    };
    use evolos_elements::paint::Shape;
    use evolos_protocol::{End, MAX_ISSUE, ModelEvent, WindowEvent, keys};
    use evolos_setup::Action as Change;
    use std::{vec, vec::Vec};

    const VIEW: &str = r#"{"plan":"p","title":"Thing","content":[{"text":"one"}]}"#;
    const OTHER: &str = r#"{"title":"Other","content":[{"text":"two"}]}"#;
    const PERSONAL: &str = r#"{"title":"Card","content":[{"text":"ada@example.org"}]}"#;

    fn connected() -> App {
        let mut app = started();
        app.setup.network = Some(online());
        app.sharing_connected();
        app
    }

    /// The model builds this view, and it opens.
    fn build(app: &mut App, description: &str) {
        write(app, "i need a flibber");
        press(app, keys::ENTER);
        app.model(text(0, description));
        app.model(done(0, End::Finished, 90));
        app.view();
        assert!(matches!(app.view, View::Made(_)));
        app.take_effects();
    }

    fn leave(app: &mut App) {
        click(app, Action::BackToChat);
        assert_eq!(app.view, View::Chat);
    }

    fn consent(app: &mut App, consent: Consent) {
        app.setup.consents.set(Part::View, consent);
    }

    /// The numbers and texts that go to the sharing cell.
    fn sent(app: &mut App) -> Vec<(u32, String)> {
        let mut views: Vec<(u32, String)> = Vec::new();
        for effect in caused(app) {
            let Effect::Sharing(SharingRequest::View { id, text, .. }) = effect else {
                panic!("{effect:?}");
            };
            match views.last_mut().filter(|view| view.0 == id) {
                Some(view) => view.1.push_str(&text),
                None => views.push((id, text)),
            }
        }
        views
    }

    fn shows(app: &mut App, text: &str) -> bool {
        let shown = app.view().into_iter().filter_map(|item| match item.shape {
            Shape::Text { text, .. } => Some(text),
            _ => None,
        });
        shown.collect::<Vec<_>>().join(" ").contains(text)
    }

    fn share_of(app: &App, message: usize) -> Option<Share> {
        app.messages[message].view.as_ref().unwrap().share.clone()
    }

    #[test]
    fn evolos_asks_once_when_the_user_leaves_a_new_view() {
        let mut app = connected();
        build(&mut app, VIEW);
        assert_eq!(app.question, None, "nobody knows yet what it is worth");
        leave(&mut app);
        assert_eq!(app.question, Some(Question::Share));
        assert!(shows(&mut app, "Thing") && shows(&mut app, "never your chat"));
        assert_eq!(app.focus, Some(Action::Cancel), "Enter gives nothing away");
        press(&mut app, keys::ENTER);
        assert_eq!((app.question, caused(&mut app)), (None, vec![]));

        click(&mut app, Action::OpenView(1));
        leave(&mut app);
        assert_eq!(app.question, None, "asked once");
        click(&mut app, Action::ShareView(1));
        assert_eq!(app.question, Some(Question::Share));
        press(&mut app, keys::ESCAPE);
        assert_eq!((app.question, caused(&mut app)), (None, vec![]));
    }

    #[test]
    fn what_is_shown_is_what_is_sent() {
        let mut app = connected();
        build(&mut app, VIEW);
        leave(&mut app);
        assert!(!shows(&mut app, "\"content\""));
        click(&mut app, Action::ShowSent);
        let expected = shareable(VIEW).unwrap().text;
        for line in expected.lines() {
            assert!(shows(&mut app, line.trim()), "{line}");
        }
        assert!(!shows(&mut app, "\"plan\""));
        click(&mut app, Action::ShowSent);
        assert!(!shows(&mut app, "\"content\""));
        click(&mut app, Action::Share);
        assert_eq!(sent(&mut app), [(1, expected)]);
    }

    #[test]
    fn a_long_view_can_be_read_to_its_end() {
        let mut app = connected();
        let many = r#"{"text":"line"},"#.repeat(80);
        let long = format!(r#"{{"title":"T","content":[{many}{{"text":"end"}}]}}"#);
        build(&mut app, &long);
        leave(&mut app);
        click(&mut app, Action::ShowSent);
        assert!(app.sharing.scroll.limit > 0);
        let (chat, top) = (app.scroll.top, app.sharing.scroll.top);
        app.window(WindowEvent::Wheel(-3));
        app.view();
        assert!(app.sharing.scroll.top > top);
        press(&mut app, keys::PAGE_UP);
        assert_eq!(app.sharing.scroll.top, 0);
        assert_eq!(app.scroll.top, chat, "what is behind stays");
        for _ in 0..60 {
            press(&mut app, keys::PAGE_DOWN);
        }
        assert_eq!(app.sharing.scroll.top, app.sharing.scroll.limit);
        assert!(is_shown(&mut app, Action::Share));
    }

    #[test]
    fn the_code_leads_to_a_shared_view() {
        let mut app = connected();
        build(&mut app, VIEW);
        leave(&mut app);
        click(&mut app, Action::Share);
        assert_eq!(app.question, Some(Question::SignIn));
        assert_eq!(app.focus, Some(Action::Cancel));
        app.sharing(SharingEvent::State(SignIn::Asking));
        app.sharing(SharingEvent::State(SignIn::Code("WDJB-MJHT".into())));
        assert!(shows(&mut app, "WDJB-MJHT") && shows(&mut app, SIGN_IN_ADDRESS));
        app.sharing(SharingEvent::State(SignIn::In));
        assert_eq!(app.question, None);
        assert!(shows(&mut app, "Sharing") && !is_shown(&mut app, Action::ShareView(1)));
        let by = "ada".to_string();
        app.sharing(SharingEvent::Shared {
            id: 1,
            number: 7,
            by,
        });
        assert!(shows(&mut app, "Shared as number 7 by ada"));
        assert!(!is_shown(&mut app, Action::ShareView(1)), "once is enough");
        app.take_effects();

        build(&mut app, OTHER);
        leave(&mut app);
        assert!(!shows(&mut app, "free account"), "signed in already");
        click(&mut app, Action::Share);
        assert_eq!(app.question, None);
        assert_eq!(sent(&mut app).len(), 1);
        assert_eq!(share_of(&app, 3), Some(Share::Sent(2)));
    }

    #[test]
    fn cancelling_the_sign_in_sends_nothing() {
        let mut app = connected();
        build(&mut app, VIEW);
        leave(&mut app);
        click(&mut app, Action::Share);
        app.sharing(SharingEvent::State(SignIn::Code("WDJB-MJHT".into())));
        app.take_effects();
        press(&mut app, keys::ESCAPE);
        assert_eq!(caused(&mut app), [Effect::Sharing(SharingRequest::Stop)]);
        assert_eq!(
            (app.question, share_of(&app, 1)),
            (None, Some(Share::Stopped(1)))
        );
        app.sharing(SharingEvent::State(SignIn::Code("LATE-CODE".into())));
        assert_eq!(app.question, None);
        assert!(
            is_shown(&mut app, Action::ShareView(1)),
            "a later yes counts"
        );
        // It was already on its way.
        let by = "ada".to_string();
        app.sharing(SharingEvent::Shared {
            id: 1,
            number: 7,
            by,
        });
        assert!(shows(&mut app, "Shared as number 7 by ada"));
        assert!(!is_shown(&mut app, Action::ShareView(1)));
    }

    #[test]
    fn a_code_that_comes_in_between_waits() {
        for in_setup in [true, false] {
            let mut app = connected();
            consent(&mut app, Consent::Always);
            app.sharing(SharingEvent::State(SignIn::In));
            build(&mut app, VIEW);
            leave(&mut app);
            assert_eq!(share_of(&app, 1), Some(Share::Sent(1)));
            if in_setup {
                app.act(Action::Open(evolos_setup::Section::Sharing));
            } else {
                app.act(Action::Power);
            }
            let before = app.question;
            app.sharing(SharingEvent::State(SignIn::Code("WDJB-MJHT".into())));
            app.view();
            assert_eq!(app.question, before);
            press(&mut app, keys::ESCAPE);
            assert_eq!(app.question, Some(Question::SignIn));
            assert!(shows(&mut app, "WDJB-MJHT"));
        }
    }

    #[test]
    fn too_many_views_wait_for_the_next_time() {
        let mut app = connected();
        app.setup.network = None;
        for _ in 0..=MAX_SHARING {
            build(&mut app, VIEW);
            leave(&mut app);
        }
        app.setup.network = Some(online());
        app.leave_view();
        assert_eq!(app.sharing.offers.len(), MAX_SHARING);
        app.view();
        app.act(Action::Share);
        assert_eq!(sent(&mut app).len(), MAX_SHARING);
        app.sharing(SharingEvent::State(SignIn::In));
        let last = 2 * MAX_SHARING + 1;
        assert_eq!(share_of(&app, last), Some(Share::New));
        app.leave_view();
        assert_eq!((app.question, app.share_button(last)), (None, None));
        let by = "ada".to_string();
        app.sharing(SharingEvent::Shared {
            id: 1,
            number: 7,
            by,
        });
        app.leave_view();
        assert_eq!(app.question, Some(Question::Share));
    }

    #[test]
    fn the_longest_views_fit_into_the_queue() {
        let longest = "x".repeat(MAX_ISSUE);
        // As many as wait in a link, see `Link`.
        assert!(MAX_SHARING * parts(&longest).count() < 256);
    }

    #[test]
    fn what_may_have_arrived_is_not_called_lost() {
        let mut app = connected();
        app.sharing(SharingEvent::State(SignIn::In));
        build(&mut app, VIEW);
        leave(&mut app);
        click(&mut app, Action::Share);
        app.sharing_lost();
        assert!(shows(&mut app, "did not confirm"));
        assert!(!shows(&mut app, "Not shared"));
    }

    #[test]
    fn a_problem_is_named_and_can_be_tried_again() {
        let connection = SharingProblem::Connection;
        for (problem, words) in [
            (SharingProblem::View, "cannot send"),
            (connection(FetchProblem::Offline), "out of reach"),
            (connection(FetchProblem::Identity), "somebody else"),
            (connection(FetchProblem::Date), "clock"),
            (SharingProblem::TooLate, "in time"),
            (SharingProblem::Denied, "said no"),
            (SharingProblem::SignedOut, "sign in again"),
            (SharingProblem::Refused(410), "410"),
            (SharingProblem::Unconfirmed, "did not confirm"),
            (SharingProblem::TooLong, "longer than GitHub takes"),
        ] {
            let mut app = connected();
            build(&mut app, VIEW);
            leave(&mut app);
            click(&mut app, Action::Share);
            app.take_effects();
            app.sharing(SharingEvent::Failed { id: 1, problem });
            assert_eq!(app.question, None);
            assert!(shows(&mut app, words), "{words}");
            click(&mut app, Action::ShareView(1));
            click(&mut app, Action::Share);
            assert_eq!(sent(&mut app)[0].0, 2, "an old answer cannot count for it");
            app.sharing(SharingEvent::Failed { id: 1, problem });
            assert_eq!(share_of(&app, 1), Some(Share::Sent(2)));
        }
    }

    #[test]
    fn without_its_cell_or_the_internet_nobody_asks() {
        let mut app = connected();
        build(&mut app, VIEW);
        app.setup.network = None;
        leave(&mut app);
        assert_eq!(app.question, None);
        assert!(!is_shown(&mut app, Action::ShareView(1)));
        app.setup.network = Some(online());
        click(&mut app, Action::OpenView(1));
        leave(&mut app);
        assert_eq!(app.question, Some(Question::Share), "it is still new");

        click(&mut app, Action::Share);
        app.sharing_lost();
        assert_eq!(app.question, None);
        assert!(shows(&mut app, "the connection broke"));
        assert!(!is_shown(&mut app, Action::ShareView(1)));
        app.sharing_connected();
        assert!(is_shown(&mut app, Action::ShareView(1)));
    }

    #[test]
    fn never_means_never() {
        let mut app = connected();
        consent(&mut app, Consent::Never);
        build(&mut app, VIEW);
        leave(&mut app);
        assert_eq!((app.question, caused(&mut app)), (None, vec![]));
        assert!(!is_shown(&mut app, Action::ShareView(1)));
        app.act(Action::ShareView(1));
        assert_eq!(app.question, None);
    }

    #[test]
    fn always_only_asks_when_it_has_to() {
        let mut app = connected();
        consent(&mut app, Consent::Always);
        build(&mut app, VIEW);
        leave(&mut app);
        assert_eq!(app.question, Some(Question::Share), "nobody is signed in");
        click(&mut app, Action::Share);
        app.sharing(SharingEvent::State(SignIn::In));
        assert_eq!(sent(&mut app).len(), 1);

        build(&mut app, OTHER);
        leave(&mut app);
        assert_eq!(app.question, None);
        assert_eq!(sent(&mut app), [(2, shareable(OTHER).unwrap().text)]);

        build(&mut app, PERSONAL);
        leave(&mut app);
        assert_eq!(app.question, Some(Question::Share), "it has an address");
        assert_eq!(sent(&mut app), []);
        click(&mut app, Action::Cancel);

        app.sharing(SharingEvent::State(SignIn::Code("WDJB-MJHT".into())));
        assert_eq!(app.question, Some(Question::SignIn), "the sign-in ended");
    }

    #[test]
    fn several_views_are_one_question() {
        let mut app = connected();
        app.setup.network = None;
        for view in [VIEW, OTHER] {
            build(&mut app, view);
            leave(&mut app);
        }
        app.setup.network = Some(online());
        click(&mut app, Action::OpenView(1));
        leave(&mut app);
        assert!(shows(&mut app, "Thing") && shows(&mut app, "Other"));
        click(&mut app, Action::ChooseOffer(0));
        click(&mut app, Action::ChooseOffer(1));
        assert!(!is_shown(&mut app, Action::Share), "nothing is chosen");
        click(&mut app, Action::ChooseOffer(1));
        click(&mut app, Action::Share);
        assert_eq!(sent(&mut app), [(1, shareable(OTHER).unwrap().text)]);
        assert_eq!(share_of(&app, 1), Some(Share::Asked));
    }

    #[test]
    fn only_the_newest_version_is_offered() {
        let mut app = connected();
        build(&mut app, VIEW);
        click(&mut app, Action::WriteChange);
        write(&mut app, "bigger");
        press(&mut app, keys::ENTER);
        assert_eq!(app.question, None);
        app.model(text(0, OTHER));
        app.model(done(0, End::Finished, 80));
        app.view();
        app.take_effects();
        app.act(Action::BackToChat);
        app.view();
        assert_eq!(app.question, Some(Question::Share));
        click(&mut app, Action::Share);
        assert_eq!(sent(&mut app), [(1, shareable(OTHER).unwrap().text)]);
    }

    #[test]
    fn a_ready_made_view_is_not_offered() {
        let mut app = connected();
        write(&mut app, "i need a tool to split a bill of 90 among 3");
        press(&mut app, keys::ENTER);
        let filled = r#"{"view":"tip","values":{"bill":90,"percent":null,"people":3}}"#;
        app.model(text(0, filled));
        app.model(done(0, End::Finished, 90));
        app.view();
        assert!(matches!(app.view, View::Made(_)));
        leave(&mut app);
        assert_eq!(app.question, None, "everybody has it");
        assert!(!is_shown(&mut app, Action::ShareView(1)));
    }

    #[test]
    fn a_view_from_before_the_chat_restarted_is_not_offered() {
        let mut app = connected();
        app.model_connected();
        for (user, text) in [(true, "i need a flibber"), (false, VIEW)] {
            app.model(ModelEvent::History {
                user,
                text: text.into(),
                last: true,
                end: End::Finished,
                view: !user,
            });
        }
        click(&mut app, Action::OpenView(1));
        leave(&mut app);
        assert_eq!(app.question, None);
        assert!(!is_shown(&mut app, Action::ShareView(1)));
    }

    #[test]
    fn a_model_cannot_share() {
        let mut app = connected();
        build(&mut app, VIEW);
        app.act(Action::BackToChat);
        app.act(Action::Cancel);
        write(&mut app, "share my view");
        press(&mut app, keys::ENTER);
        for order in ["share", "share_view", "Share"] {
            let order = format!(r#"{{"name": "{order}", "arguments": {{}}}}"#);
            app.model(text(0, &order));
            app.model(done(0, End::Finished, 80));
            app.view();
            assert_ne!(app.question, Some(Question::Share));
        }
        let effects = caused(&mut app);
        let is_sharing = |effect: &Effect| matches!(effect, Effect::Sharing(_));
        assert!(!effects.iter().any(is_sharing));
        assert_eq!(app.messages[0].author, Author::User);
    }

    #[test]
    fn the_choice_in_the_settings_counts_at_once() {
        let mut app = connected();
        build(&mut app, VIEW);
        app.act(Action::Open(evolos_setup::Section::Sharing));
        app.change(Change::Share(Part::View, Consent::Never));
        app.change(Change::Close);
        app.act(Action::BackToChat);
        assert_eq!(app.question, None);
    }
}
