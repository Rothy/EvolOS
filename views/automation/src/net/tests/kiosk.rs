//! Where a view is shown, and the view alone on a screen.

use super::{
    sights::{rooms, save, see, there},
    *,
};
use evolos_protocol::{Harm, RoomPart, RoomView, Shown};

use crate::NoSight;

const KIOSK: [Step; 4] = [
    Step::Assign(Shown::Never),
    Step::Assign(Shown::Automatic),
    Step::AskForKiosk,
    Step::Assign(Shown::Forced),
];

/// At the page for the view with the lamps.
fn at_screens() -> Automation {
    let mut view = rooms();
    see(&mut view, "only the lamps").unwrap();
    act(&mut view, Step::Keep);
    save(&mut view, 4);
    act(&mut view, Step::Screens);
    view.set_own_screen(Shown::Automatic, false);
    view
}

fn in_kiosk() -> Automation {
    let mut view = at_screens();
    view.set_kiosk(Some(4));
    view
}

fn actions(view: &mut Automation) -> Vec<Action> {
    view.view_kiosk(&mut Fonts::new(), SIZE);
    view.stops.iter().map(|stop| stop.action).collect()
}

#[test]
fn a_person_says_where_a_view_is_shown() {
    let mut view = at_screens();
    assert!(says(&mut view, "Where should this view be shown?"));
    assert!(says(&mut view, "This EvolOS") && says(&mut view, "It is in the menu"));
    let offered = |view: &mut Automation| {
        let stops = stops(view);
        KIOSK.map(|step| stops.contains(&step))
    };
    assert_eq!(offered(&mut view), [true, true, true, false]);
    // Nothing starts before the person has read what it means.
    act(&mut view, Step::AskForKiosk);
    assert_eq!(offered(&mut view), [true, true, true, true]);
    assert!(says(&mut view, "EvolOS starts into this view"));
    assert!(says(&mut view, "hold the screen for three seconds"));
    assert!(!says(&mut view, "passphrase"));
    view.set_own_screen(Shown::Automatic, true);
    assert!(says(&mut view, "EvolOS asks for the passphrase"));
    act(&mut view, Step::Assign(Shown::Never));
    view.set_own_screen(Shown::Never, true);
    assert!(says(&mut view, "It is not in the menu here."));
    press(&mut view, keys::ESCAPE);
    assert_eq!(there(&mut view), ["Sink lamp", "Hall lamp"]);
}

#[test]
fn a_sentence_opens_the_page_and_keeps_the_view_first() {
    for (text, name) in [
        ("only the lamps in kiosk mode", ""),
        ("save it as Hall, in kiosk mode", "Hall"),
        ("Kiosk-Modus", "Overview"),
    ] {
        let mut view = rooms();
        see(&mut view, text).expect(text);
        assert!(says(&mut view, "Saving the view..."), "{text}");
        let (number, new) = save(&mut view, 7);
        assert_eq!((number, &new.name[..]), (None, name), "{text}");
        assert!(says(&mut view, "This EvolOS"), "{text}");
        assert_eq!(view.view_on_screens(), Some(7));
        // It is kept already.
        act(&mut view, Step::Back);
        see(&mut view, "kiosk mode").unwrap();
        assert!(view.take_effects().is_empty(), "{text}");
        assert!(says(&mut view, "This EvolOS"));
    }
    let mut view = rooms();
    let unknown = Err(NoSight::Unknown("sauna".into()));
    assert_eq!(see(&mut view, "sauna in kiosk mode"), unknown);
    assert!(!says(&mut view, "This EvolOS") && view.take_effects().is_empty());
}

/// A view that somebody else called like this stays as it is.
#[test]
fn another_overview_is_not_overwritten() {
    let mut view = rooms();
    see(&mut view, "only the lamps, save it as Overview").unwrap();
    save(&mut view, 4);
    see(&mut view, "everything, kiosk mode").unwrap();
    let (number, new) = save(&mut view, 5);
    assert_eq!((number, &new.name[..]), (None, ""));
}

#[test]
fn a_view_that_was_not_saved_says_so() {
    let mut view = rooms();
    see(&mut view, "kiosk mode").unwrap();
    let Some(AutomationRequest::SaveView { id, .. }) = view.take_effects().pop() else {
        panic!("nothing was sent");
    };
    view.event(AutomationEvent::NotChosen { id });
    assert!(says(&mut view, "The view was not saved."));
    assert!(!stops(&mut view).iter().any(|step| KIOSK.contains(step)));
}

#[test]
fn kiosk_mode_shows_the_view_and_nothing_that_leads_away() {
    let mut view = in_kiosk();
    assert_eq!(there(&mut view), ["Sink lamp", "Hall lamp"]);
    let all = actions(&mut view);
    assert!(all.iter().any(|one| matches!(one, Action::Switch(..))));
    for action in all {
        assert!(view.is_for_kiosk(action), "{action:?}");
    }
    for text in ["Remove this view", "Where it is shown", "Close"] {
        assert!(!says(&mut view, text), "{text}");
    }
    for action in [
        Action::Close,
        Action::Net(Step::ToNet),
        Action::Net(Step::Things),
        Action::Net(Step::Show(None)),
        Action::Net(Step::Back),
        Action::Net(Step::Drop),
    ] {
        assert!(!view.is_for_kiosk(action), "{action:?}");
    }
    view.set_kiosk(None);
    view.open_room_view(4);
    assert!(says(&mut view, "Where it is shown"));
}

/// The next person wants to see the whole view.
#[test]
fn a_room_goes_when_nobody_is_there() {
    let mut view = in_kiosk();
    assert!(!view.is_away_in_kiosk());
    let room = actions(&mut view)
        .into_iter()
        .find(|one| matches!(one, Action::Net(Step::Node(_))));
    view.act(room.expect("a room"));
    assert!(view.is_away_in_kiosk() && there(&mut view).len() == 1);
    assert!(view.is_for_kiosk(Action::Net(Step::Back)));
    view.set_kiosk(Some(4));
    assert_eq!(there(&mut view).len(), 1, "it is still the same view");
    view.begin_kiosk_anew();
    assert!(!view.is_away_in_kiosk() && there(&mut view).len() == 2);
}

#[test]
fn only_harmless_things_can_be_switched_in_kiosk_mode() {
    let mut view = rooms();
    view.event(AutomationEvent::Thing(Thing {
        harm: Harm::Unknown,
        ..output(1, "sink lamp", "Kitchen", Some(false))
    }));
    act(&mut view, Step::Keep);
    save(&mut view, 4);
    let switches = |view: &mut Automation| {
        let all = actions(view).into_iter();
        all.filter(|one| matches!(one, Action::Switch(..))).count()
    };
    let lamp = Action::Switch(number(&view, &output(1, "sink lamp", "", None).id), true);
    view.view(&mut Fonts::new(), SIZE);
    assert!(view.stops.iter().any(|stop| stop.action == lamp));
    view.set_kiosk(Some(4));
    assert!(switches(&mut view) > 0 && !actions(&mut view).contains(&lamp));
    assert!(says(&mut view, "Sink lamp"), "it is still shown");
}

/// After a power cut, the screen is faster than the things.
#[test]
fn before_the_view_is_there_the_screen_says_that_it_comes() {
    let mut view = Automation::default();
    view.set_kiosk(Some(4));
    assert!(actions(&mut view).is_empty());
    let mut view = rooms();
    view.set_kiosk(Some(4));
    assert!(actions(&mut view).is_empty(), "not everything instead");
    let lamps = RoomView {
        net: 1,
        only: [RoomPart::Lamps].into(),
        ..RoomView::default()
    };
    let event = AutomationEvent::View {
        number: 4,
        view: lamps,
    };
    view.event(event);
    view.set_kiosk(Some(4));
    assert!(!actions(&mut view).is_empty());
    assert_eq!(there(&mut view), ["Sink lamp", "Hall lamp"]);
}
