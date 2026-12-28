//! The ready-made views at hand: those of this version of EvolOS, and newer
//! ones from the internet.

use alloc::{string::String, vec::Vec};
use evolos_catalog::{Added, Catalog, LONGEST};
use evolos_protocol::{FetchEvent, FetchRequest};

/// Built out of `views/catalog/views` after every change there. A catalog with
/// another `VERSION` gets another name, so older versions of EvolOS keep this.
const NEWEST: &str = "https://raw.githubusercontent.com/Rothy/EvolOS/catalog/views.json";
/// Setup fetches over the same connection and counts from one.
const IDS: u32 = 1 << 31;

#[derive(Default)]
pub(crate) struct Shelf {
    catalog: Option<Catalog>,
    can_fetch: bool,
    /// What came so far.
    arrived: Option<Vec<u8>>,
    fetches: u32,
    is_newest: bool,
}

impl Shelf {
    pub fn catalog(&mut self) -> &Catalog {
        self.catalog.get_or_insert_with(Catalog::built_in)
    }

    pub fn fetcher_connected(&mut self) {
        self.can_fetch = true;
        self.arrived = None;
    }

    pub fn fetcher_lost(&mut self) {
        self.can_fetch = false;
        self.arrived = None;
    }

    /// The fetcher does something else now. The next wish asks again.
    pub fn displaced(&mut self) {
        self.arrived = None;
    }

    pub fn is_loading(&self) -> bool {
        self.arrived.is_some()
    }

    /// Asks for the newest catalog, once.
    pub fn refresh(&mut self) -> Option<FetchRequest> {
        if !self.can_fetch || self.is_newest || self.is_loading() {
            return None;
        }
        self.arrived = Some(Vec::new());
        self.fetches = self.fetches.wrapping_add(1);
        Some(FetchRequest::Get {
            id: self.id(),
            address: NEWEST.into(),
        })
    }

    fn id(&self) -> u32 {
        IDS | self.fetches
    }

    /// Whether the catalog just became newer, and what to tell the fetcher.
    pub fn fetched(&mut self, event: &FetchEvent) -> (bool, Option<FetchRequest>) {
        let (FetchEvent::Found { id, .. }
        | FetchEvent::Data { id, .. }
        | FetchEvent::Done { id }
        | FetchEvent::Failed { id, .. }) = event;
        let own = self.id();
        let Some(arrived) = self.arrived.as_mut().filter(|_| *id == own) else {
            return (false, None);
        };
        match event {
            FetchEvent::Found { size, .. } if *size <= LONGEST as u64 => {}
            FetchEvent::Data { data, .. } if arrived.len() + data.len() <= LONGEST => {
                arrived.extend_from_slice(data);
            }
            FetchEvent::Found { .. } | FetchEvent::Data { .. } => {
                self.arrived = None;
                return (false, Some(FetchRequest::Stop));
            }
            FetchEvent::Failed { .. } => self.arrived = None,
            FetchEvent::Done { .. } => {
                let text = self
                    .arrived
                    .take()
                    .and_then(|it| String::from_utf8(it).ok());
                self.catalog();
                let added = match (&mut self.catalog, text) {
                    (Some(catalog), Some(text)) => catalog.add(&text),
                    _ => Added::No,
                };
                self.is_newest = added != Added::No;
                return (added == Added::Yes, None);
            }
        }
        (false, None)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::app::{
        Action, App, Effect, View,
        tests::{caused, click, done, is_shown, press, ready, started, text, write},
    };
    use crate::made::Origin;
    use crate::wish::tests::{online, time};
    use evolos_elements::paint::Shape;
    use evolos_protocol::{End, FetchProblem, ModelEvent, ModelRequest, keys};
    use evolos_setup::Effect as Request;
    use evolos_views::Offers;
    use std::{vec, vec::Vec};

    const TIP: &str = r#"{"view":"tip","values":{"bill":90,"percent":null,"people":3}}"#;
    const NONE: &str = r#"{"view":"none"}"#;
    const NEWER: &str = r#"{"version":1,"views":{
        "flibber": {
            "about": "Counts each flibber",
            "words": ["flibber"],
            "fill in": {"count": "how many"},
            "view": {
                "title": "Flibber",
                "values": {"count": 1},
                "content": [{"counter": "count", "label": "Flibbers"}, {"big": "= {count}"}]
            }
        },
        "later": {"about": "Needs a newer EvolOS", "more": 1}
    }}"#;

    fn send(app: &mut App, text: &str) {
        write(app, text);
        press(app, keys::ENTER);
    }

    /// What the model may choose from, and the other requests.
    fn asked(app: &mut App) -> (Option<Offers>, Vec<ModelRequest>) {
        let mut form = String::new();
        let mut others = Vec::new();
        for effect in app.take_effects() {
            match effect {
                Effect::Model(ModelRequest::Form { text, .. }) => form += &text,
                Effect::Model(request) => others.push(request),
                _ => {}
            }
        }
        (Offers::read(&form), others)
    }

    fn answer(app: &mut App, choice: &str) {
        app.model(text(0, choice));
        app.model(done(0, End::Finished, 90));
        app.view();
    }

    fn shows(app: &mut App, part: &str) -> bool {
        let shown = app.view().into_iter().filter_map(|item| match item.shape {
            Shape::Text { text, .. } => Some(text),
            _ => None,
        });
        shown.collect::<Vec<_>>().join(" ").contains(part)
    }

    fn fetches(app: &mut App) -> Vec<FetchRequest> {
        let fetches = caused(app).into_iter().filter_map(|effect| match effect {
            Effect::Setup(Request::Fetch(request)) => Some(request),
            _ => None,
        });
        fetches.collect()
    }

    fn ids(offers: Option<Offers>) -> Vec<String> {
        let offers = offers.expect("offers");
        offers.views.into_iter().map(|one| one.id).collect()
    }

    #[test]
    fn the_model_fills_in_a_ready_made_view() {
        let mut app = started();
        app.setup.clock.event(time());
        send(&mut app, "i need a tip splitter");
        let (offers, others) = asked(&mut app);
        let offers = offers.unwrap();
        assert_eq!(offers.today, app.setup.clock.today().unwrap());
        assert_eq!(others.len(), 2, "{others:?}");
        assert_eq!(ids(Some(offers))[0], "tip");
        app.model(text(0, &TIP[..20]));
        assert!(shows(&mut app, "Filling in a ready-made view") && !shows(&mut app, "{"));
        app.model(text(0, &TIP[20..]));
        app.model(done(0, End::Finished, 90));
        assert_eq!(app.view, View::Made(Origin::Message(1)));
        assert!(shows(&mut app, "A ready-made view") && shows(&mut app, "33.00 each"));

        click(&mut app, Action::OpenChange);
        send(&mut app, "two more people");
        let (offers, others) = asked(&mut app);
        let offers = offers.unwrap();
        assert!(offers.is_open && offers.question().contains("now 90"));
        assert!(matches!(others[1], ModelRequest::Open { .. }));
        let more = r#"{"view":"open","values":{"bill":null,"percent":null,"people":5}}"#;
        answer(&mut app, more);
        assert_eq!(app.view, View::Made(Origin::Message(3)));
        assert!(shows(&mut app, "19.80 each"));

        click(&mut app, Action::OpenChange);
        send(&mut app, "make it a game");
        asked(&mut app);
        answer(&mut app, NONE);
        assert_eq!(app.view, View::Made(Origin::Message(3)));
        assert!(shows(&mut app, "do not cover that") && shows(&mut app, "19.80 each"));
        click(&mut app, Action::BuildAnyway);
        let (offers, others) = asked(&mut app);
        assert!(offers.is_none() && others.len() == 3);
        assert_eq!(app.messages.len(), 6);
    }

    #[test]
    fn without_a_fitting_view_the_user_decides() {
        for (choice, reason) in [
            (NONE, "There is no ready-made view for this yet."),
            (r#"{"view":"gone","values":{}}"#, "is not here any more"),
            (r#"{"view":"open","values":{}}"#, "is not here any more"),
        ] {
            let mut app = started();
            send(&mut app, "i need a flibber");
            assert!(ids(asked(&mut app).0).is_empty());
            answer(&mut app, choice);
            assert_eq!(app.view, View::Chat);
            assert!(shows(&mut app, reason) && !shows(&mut app, "{"));
            assert!(is_shown(&mut app, Action::AnswerInstead));
        }
        let mut app = started();
        send(&mut app, "i need a flibber");
        answer(&mut app, NONE);
        assert!(is_shown(&mut app, Action::OpenModels));
        press(&mut app, keys::TAB);
        asked(&mut app);
        click(&mut app, Action::BuildAnyway);
        let (offers, others) = asked(&mut app);
        assert!(offers.is_none() && others.len() == 2 && app.messages.len() == 2);
        answer(&mut app, "no");
        click(&mut app, Action::TryAgain);
        assert!(asked(&mut app).0.is_none(), "it still builds");
    }

    #[test]
    fn a_newer_view_answers_a_waiting_wish() {
        let mut app = started();
        app.setup.network = vec![online()];
        send(&mut app, "i need a flibber");
        assert_eq!(fetches(&mut app), [], "nothing can fetch");
        answer(&mut app, NONE);

        app.fetcher_connected();
        send(&mut app, "i need a flibber");
        let requests = fetches(&mut app);
        let [FetchRequest::Get { id, address }] = &requests[..] else {
            panic!("{requests:?}");
        };
        assert!(address == NEWEST && *id > IDS);
        let id = *id;
        answer(&mut app, NONE);
        assert!(shows(&mut app, "Looking for newer views."));
        let size = NEWER.len() as u64;
        app.fetched(FetchEvent::Found { id, size });
        let (first, rest) = NEWER.as_bytes().split_at(40);
        for data in [first, rest] {
            let of_setup = b"x".to_vec();
            app.fetched(FetchEvent::Data {
                id: 1,
                data: of_setup,
            });
            let data = data.to_vec();
            app.fetched(FetchEvent::Data { id, data });
        }
        app.fetched(FetchEvent::Done { id });
        let (offers, _) = asked(&mut app);
        assert_eq!(ids(offers), ["flibber"]);
        assert_eq!(app.messages.len(), 4);
        answer(&mut app, r#"{"view":"flibber","values":{"count":7}}"#);
        assert!(app.view == View::Made(Origin::Message(3)) && shows(&mut app, "= 7"));
        app.act(Action::BackToChat);
        send(&mut app, "i need a tip splitter");
        assert_eq!(fetches(&mut app), [], "once is enough");
        assert!(app.shelf.catalog().get("tip").is_some());
    }

    #[test]
    fn a_wish_is_only_asked_again_if_something_new_fits() {
        let mut app = started();
        app.setup.network = vec![online()];
        app.fetcher_connected();
        send(&mut app, "i need a tip splitter");
        answer(&mut app, NONE);
        fetches(&mut app);
        let id = app.shelf.id();
        let data = NEWER.into();
        app.fetched(FetchEvent::Data { id, data });
        app.fetched(FetchEvent::Done { id });
        assert!(asked(&mut app).1.is_empty());
        assert!(shows(&mut app, "There is no ready-made view for this yet."));
    }

    #[test]
    fn a_newer_view_waits_until_the_model_chose() {
        let mut app = started();
        app.setup.network = vec![online()];
        app.fetcher_connected();
        send(&mut app, "i need a flibber");
        asked(&mut app);
        let id = app.shelf.id();
        let data = NEWER.into();
        app.fetched(FetchEvent::Data { id, data });
        app.fetched(FetchEvent::Done { id });
        assert!(asked(&mut app).0.is_none(), "the model still chooses");
        answer(&mut app, NONE);
        let (offers, _) = asked(&mut app);
        assert_eq!(ids(offers), ["flibber"]);
        answer(&mut app, NONE);
        assert!(asked(&mut app).0.is_none(), "nothing else is new");
        assert_eq!(app.messages.len(), 2);
    }

    #[test]
    fn a_catalog_for_other_versions_is_fetched_once() {
        let mut app = started();
        app.setup.network = vec![online()];
        app.fetcher_connected();
        send(&mut app, "i need a flibber");
        fetches(&mut app);
        let id = app.shelf.id();
        let data = NEWER.replace("\"version\":1", "\"version\":2").into();
        app.fetched(FetchEvent::Data { id, data });
        app.fetched(FetchEvent::Done { id });
        answer(&mut app, NONE);
        send(&mut app, "i need a flibber");
        assert_eq!(fetches(&mut app), []);
    }

    #[test]
    fn a_change_keeps_what_the_user_did() {
        let mut app = started();
        send(&mut app, "i need a tip splitter");
        answer(&mut app, TIP);
        assert!(shows(&mut app, "33.00 each"));
        // The view opens with the focus on its first field, the bill.
        press(&mut app, keys::BACKSPACE);
        press(&mut app, keys::BACKSPACE);
        write(&mut app, "60");
        assert!(shows(&mut app, "22.00 each"));
        asked(&mut app);
        click(&mut app, Action::OpenChange);
        send(&mut app, "one person less");
        let (offers, _) = asked(&mut app);
        assert!(offers.unwrap().question().contains("now 60"));
        answer(&mut app, r#"{"view":"open","values":{"people":2}}"#);
        assert!(app.view == View::Made(Origin::Message(3)) && shows(&mut app, "33.00 each"));
        assert!(!shows(&mut app, "Adjusted"));
    }

    #[test]
    fn the_user_hears_of_values_that_do_not_fit() {
        let mut app = started();
        send(&mut app, "i need a tip splitter");
        answer(
            &mut app,
            r#"{"view":"tip","values":{"bill":90,"percent":400}}"#,
        );
        assert!(shows(&mut app, "Adjusted to what this view allows: "));
    }

    #[test]
    fn a_failed_fetch_changes_nothing_and_the_next_wish_tries_again() {
        type Fault = fn(&mut App, u32);
        let faults: [Fault; 6] = [
            |app, id| {
                let problem = FetchProblem::Unreachable;
                app.fetched(FetchEvent::Failed { id, problem });
            },
            |app, id| {
                let data = b"<html>".to_vec();
                app.fetched(FetchEvent::Data { id, data });
                app.fetched(FetchEvent::Done { id });
            },
            |app, id| {
                let data = vec![0xff];
                app.fetched(FetchEvent::Data { id, data });
                app.fetched(FetchEvent::Done { id });
            },
            |app, id| {
                let size = LONGEST as u64 + 1;
                app.fetched(FetchEvent::Found { id, size });
                assert_eq!(fetches(app), [FetchRequest::Stop]);
            },
            |app, id| {
                let data = vec![b' '; LONGEST + 1];
                app.fetched(FetchEvent::Data { id, data });
                assert_eq!(fetches(app), [FetchRequest::Stop]);
            },
            |app, _| {
                app.fetcher_lost();
                app.fetcher_connected();
            },
        ];
        for fault in faults {
            let mut app = started();
            app.setup.network = vec![online()];
            app.fetcher_connected();
            send(&mut app, "i need a flibber");
            assert_eq!(fetches(&mut app).len(), 1);
            let id = app.shelf.id();
            fault(&mut app, id);
            assert!(!app.shelf.is_loading());
            answer(&mut app, NONE);
            fetches(&mut app);
            app.fetched(FetchEvent::Done { id });
            send(&mut app, "i need a flibber");
            assert_eq!(fetches(&mut app).len(), 1);
            assert_ne!(app.shelf.id(), id);
        }
    }

    #[test]
    fn a_new_program_fills_in_what_was_chosen_before() {
        let mut app = App::new();
        app.model_connected();
        let more = r#"{"view":"open","values":{"people":5}}"#;
        for (user, text) in [
            (true, "tip"),
            (false, TIP),
            (true, "more"),
            (false, more),
            (true, "a game"),
            (false, NONE),
        ] {
            app.model(ModelEvent::History {
                user,
                text: text.into(),
                last: true,
                end: End::Finished,
                view: !user,
            });
        }
        app.model(ready(0));
        assert!(app.messages[1].text.contains("\"people\":3"));
        let changed = &app.messages[3].text;
        assert!(changed.contains("\"people\":5") && changed.contains("\"bill\":90"));
        assert_eq!(app.messages[5].text, NONE);
    }
}
