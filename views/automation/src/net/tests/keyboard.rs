//! Everything in the net by keyboard alone, and from another computer.

use super::*;
use evolos_protocol::PlanDoes;
use evolos_setup::Marked;

fn focus(view: &Automation) -> Option<Step> {
    match view.focus {
        Some(Action::Net(step)) => Some(step),
        _ => None,
    }
}

/// Goes on with the Tab key until it is there.
fn reach(view: &mut Automation, wanted: Step) {
    view.view(&mut Fonts::new(), SIZE);
    for _ in 0..200 {
        if focus(view) == Some(wanted) {
            return;
        }
        press(view, keys::TAB);
    }
    panic!("{wanted:?} is not there: {:?}", stops(view));
}

fn choose(view: &mut Automation, wanted: Step) {
    reach(view, wanted);
    press(view, keys::ENTER);
}

/// Each stop is there once, or the Tab key would go in circles.
fn has_no_circle(view: &mut Automation) {
    view.view(&mut Fonts::new(), SIZE);
    let all: Vec<Action> = view.stops.iter().map(|stop| stop.action).collect();
    for (place, one) in all.iter().enumerate() {
        assert!(!all[..place].contains(one), "{one:?} twice in {all:?}");
    }
}

/// A single time goes by itself once it has worked, or somebody removes it elsewhere.
#[test]
fn escape_closes_the_view_when_what_was_chosen_is_gone() {
    let start = PlanStart::Once {
        day: 20_819,
        minute: 60,
    };
    let once = plan(start, lamp().id, PlanDoes::TurnsOn);
    let gone = |view: &mut Automation, number| {
        view.event(AutomationEvent::PlanGone(number));
        // Nobody has looked since then.
        assert_eq!(press(view, keys::ESCAPE), Some(Action::Close));
    };
    // The one that a person has just saved is chosen.
    let mut view = home();
    act(&mut view, Step::New);
    draft(&mut view, DraftStep::Begins(Kind::Times));
    let output = number(&view, &lamp().id);
    draft(&mut view, DraftStep::Output(output));
    draft(&mut view, DraftStep::Save);
    let (id, _, plan) = sent(&mut view);
    learn(&mut view, 9, &plan);
    view.event(AutomationEvent::Chosen { id });
    view.view(&mut Fonts::new(), SIZE);
    assert_eq!(view.selected_plan(), Some(9));
    gone(&mut view, 9);

    // The same with its time in the net.
    let mut view = home();
    learn(&mut view, 9, &once);
    node(&mut view, &Key::Once(20_819, 60));
    assert_eq!(view.selected_plan(), Some(9));
    gone(&mut view, 9);

    // Automation starts again and tells of it once more.
    let mut view = home();
    node(&mut view, &Key::Time(22 * 60, EVERY_DAY));
    view.lost();
    view.connected();
    view.event(AutomationEvent::Devices(DevicesState::Active));
    learn_net(&mut view, 1, &Net::default());
    view.event(AutomationEvent::Thing(lights()));
    learn(&mut view, 1, &evening());
    assert_eq!(view.selected_plan(), Some(1), "it is still chosen");
    let back = Some(Action::Net(Step::Back));
    assert_eq!(press(&mut view, keys::ESCAPE), back);
    assert_eq!(press(&mut view, keys::ESCAPE), Some(Action::Close));
}

#[test]
fn an_automation_is_made_by_keyboard_alone() {
    let mut view = home();
    choose(&mut view, Step::New);
    has_no_circle(&mut view);
    node(&mut view, &Key::Room("garden".into()));
    has_no_circle(&mut view);
    act(&mut view, Step::Everywhere);
    choose(&mut view, Step::Draft(DraftStep::Begins(Kind::Times)));
    // It waits for the time at once.
    assert_eq!(focus(&view), Some(Step::Draft(DraftStep::Dial(Dial::Hour))));
    write(&mut view, "2130");
    press(&mut view, keys::UP);
    has_no_circle(&mut view);
    press(&mut view, keys::ENTER);
    assert_eq!(
        focus(&view),
        Some(Step::Draft(DraftStep::Open(Part::Target)))
    );
    let lamp = number(&view, &lamp().id);
    has_no_circle(&mut view);
    choose(&mut view, Step::Draft(DraftStep::Output(lamp)));
    assert_eq!(focus(&view), Some(Step::Draft(DraftStep::Save)));
    press(&mut view, keys::ENTER);
    let (id, _, plan) = sent(&mut view);
    assert_eq!(plan.start, at(21 * 60 + 35));
    learn(&mut view, 9, &plan);
    view.event(AutomationEvent::Chosen { id });
    view.view(&mut Fonts::new(), SIZE);
    assert_eq!(
        focus(&view),
        Some(Step::Change),
        "and it goes on from there"
    );
}

#[test]
fn a_space_presses_and_only_writes_in_a_name() {
    let mut view = home();
    reach(&mut view, Step::New);
    assert!(!view.is_space_a_letter());
    press(&mut view, keys::SPACE);
    assert!(view.net.draft.is_some());
    act(&mut view, Step::NewNet);
    view.focus = Some(Action::Net(Step::Edit(crate::net::EditStep::Name)));
    assert!(view.is_space_a_letter());
    view.focus = None;
    assert!(!view.is_space_a_letter(), "no letter goes anywhere here");
}

#[test]
fn the_arrows_go_where_they_point() {
    let mut view = home();
    press(&mut view, keys::DOWN);
    let first = focus(&view).unwrap();
    assert!(matches!(first, Step::Node(_)), "{first:?}");
    let place = |view: &Automation| {
        let stop = view
            .stops
            .iter()
            .find(|stop| Some(stop.action) == view.focus);
        let area = stop.unwrap().area;
        (area.x + area.width / 2, area.y + area.height / 2)
    };
    let left = place(&view);
    press(&mut view, keys::RIGHT);
    assert!(place(&view).0 > left.0);
    press(&mut view, keys::LEFT);
    assert!(place(&view).0 < SIZE.0 / 2);
}

#[test]
fn escape_closes_what_was_opened_last() {
    let mut view = home();
    let room = Key::Room("garden".into());
    act(&mut view, Step::Starts(Some(Kind::Times)));
    node(&mut view, &room);
    node(&mut view, &Key::Output(lights().id));
    act(&mut view, Step::AskToRemove(true));
    let state = |view: &Automation| {
        let net = &view.net;
        (
            net.asked.is_some(),
            net.selected.is_some(),
            net.place.is_some(),
            net.starts.is_some(),
        )
    };
    assert_eq!(state(&view), (true, true, true, true));
    for expected in [
        (false, true, true, true),
        (false, false, true, true),
        (false, false, false, true),
        (false, false, false, false),
    ] {
        assert_eq!(
            press(&mut view, keys::ESCAPE),
            Some(Action::Net(Step::Back))
        );
        assert_eq!(state(&view), expected);
    }
    act(&mut view, Step::New);
    press(&mut view, keys::ESCAPE);
    assert!(view.net.draft.is_some(), "only the choices are closed");
    press(&mut view, keys::ESCAPE);
    assert!(view.net.draft.is_none());
    act(&mut view, Step::Things);
    press(&mut view, keys::ESCAPE);
    assert!(view.is_net_shown());
    act(&mut view, Step::NewNet);
    press(&mut view, keys::ESCAPE);
    assert_eq!(view.net.page, Page::Net);
    assert_eq!(press(&mut view, keys::ESCAPE), Some(Action::Close));
}

#[test]
fn the_search_leads_to_what_it_found() {
    let mut view = home();
    for number in 0..20_u8 {
        let name = format!("socket {number}");
        view.event(AutomationEvent::Thing(output(
            100 + number,
            &name,
            "Attic",
            None,
        )));
    }
    choose(&mut view, Step::New);
    choose(&mut view, Step::Draft(DraftStep::Begins(Kind::Contacts)));
    let button = number(&view, &button().id);
    choose(&mut view, Step::Draft(DraftStep::Contact(button)));
    reach(&mut view, Step::Draft(DraftStep::Search));
    write(&mut view, "attic 17");
    press(&mut view, keys::ENTER);
    let wanted = output(117, "socket 17", "Attic", None).id;
    let wanted = number(&view, &wanted);
    assert_eq!(focus(&view), Some(Step::Draft(DraftStep::Output(wanted))));
    // Who writes means the search, wherever they are.
    write(&mut view, " x");
    assert_eq!(focus(&view), Some(Step::Draft(DraftStep::Search)));
    assert!(says(&mut view, "Nothing fits. Change the search."));
    press(&mut view, keys::BACKSPACE);
    press(&mut view, keys::ENTER);
    press(&mut view, keys::ENTER);
    assert_eq!(focus(&view), Some(Step::Draft(DraftStep::Save)));
}

/// A column that is longer than the screen follows the keyboard.
#[test]
fn the_keyboard_reaches_what_is_scrolled_away() {
    let mut view = home();
    for minute in 0..60 {
        let of = plan(at(minute), lights().id, PlanDoes::TurnsOff);
        learn(&mut view, 10 + u32::from(minute), &of);
    }
    act(&mut view, Step::Starts(Some(Kind::Times)));
    let last = Key::Time(22 * 60, EVERY_DAY).id();
    reach(&mut view, Step::Node(last));
    let stop = view
        .stops
        .iter()
        .find(|stop| Some(stop.action) == view.focus);
    let stop = stop.unwrap();
    assert!(!stop.area.intersection(stop.clip).is_empty(), "{stop:?}");
}

#[test]
fn a_mark_says_what_a_click_would_do() {
    let mut view = home();
    let lights_node = Action::Net(Step::Node(Key::Output(lights().id).id()));
    let before = view.mark(lights_node);
    view.act(lights_node);
    assert!(
        view.mark(lights_node).is_about_another(before),
        "it takes it back now"
    );
    // The buttons are at the same place for each automation.
    let buttons = [
        Step::Change,
        Step::Try,
        Step::Runs(false),
        Step::AskToRemove(true),
        Step::Remove,
    ]
    .map(Action::Net);
    let before = buttons.map(|action| view.mark(action));
    node(&mut view, &Key::Output(lamp().id));
    for (action, before) in buttons.into_iter().zip(before) {
        assert!(view.mark(action).is_about_another(before), "{action:?}");
    }
    // Somebody else changes it below the button.
    let before = buttons.map(|action| view.mark(action));
    let mut other = view.nets.plan(2).unwrap().plan.clone();
    other.does = PlanDoes::TurnsOff;
    learn(&mut view, 2, &other);
    view.view(&mut Fonts::new(), SIZE);
    for (action, before) in buttons.into_iter().zip(before) {
        assert!(view.mark(action).is_about_another(before), "{action:?}");
    }
}

#[test]
fn a_draft_and_a_removal_are_questions() {
    let mut view = home();
    assert_eq!(view.question_key(), None);
    act(&mut view, Step::New);
    let new = view.question_key();
    assert!(new.is_some() && !view.asks_by_itself());
    draft(&mut view, DraftStep::Begins(Kind::Times));
    assert_eq!(view.question_key(), new, "it is still the same one");
    draft(&mut view, DraftStep::Cancel);
    view.propose_to_remove(1);
    let remove = view.question_key();
    assert!(remove.is_some() && remove != new);
    act(&mut view, Step::AskToRemove(false));
    assert_eq!(view.question_key(), None);
    act(&mut view, Step::NewNet);
    assert!(view.question_key().is_some());
}
