//! What stands in the net, how the filters work, and what the net says about it.

use super::*;
use crate::net::{arrange::What, words};
use evolos_elements::paint::Rect;
use evolos_protocol::{ControlProblem, WORKDAYS};

const AREA: Rect = Rect::new(0, 100, 1366, 460);

fn whats(view: &mut Automation) -> Vec<What> {
    view.view(&mut Fonts::new(), SIZE);
    let all = view.net.arrange(AREA);
    all.spots.iter().map(|spot| spot.what).collect()
}

fn count(view: &mut Automation, is_it: fn(&What) -> bool) -> usize {
    whats(view).iter().filter(|what| is_it(what)).count()
}

#[test]
fn the_view_opens_with_the_net() {
    let mut view = home();
    assert!(view.is_net_shown());
    for text in [
        "22:00",
        "every day",
        "Button",
        "Garden",
        "Kitchen",
        "Lights",
        "Lamp",
    ] {
        assert!(says(&mut view, text), "{text}");
    }
    assert!(
        !says(&mut view, "Search by name"),
        "the list is another page"
    );
    act(&mut view, Step::Things);
    assert!(says(&mut view, "Search by name, room or device"));
    act(&mut view, Step::ToNet);
    assert!(says(&mut view, "New automation"));
    // The next time, it begins with the net again.
    act(&mut view, Step::Things);
    view.act(Action::Close);
    assert!(view.is_net_shown());
}

#[test]
fn a_net_without_automations_invites_to_make_one() {
    let mut view = empty_home();
    assert!(says(&mut view, "Make your first automation"));
    assert!(says(&mut view, "Kitchen"), "the rooms are there");
    assert!(stops(&mut view).contains(&Step::New));
}

#[test]
fn what_is_selected_stands_there_as_a_sentence() {
    let mut view = home();
    node(&mut view, &Key::Time(22 * 60, EVERY_DAY));
    assert!(says(
        &mut view,
        "Every day at 22:00, EvolOS turns Lights off."
    ));
    let steps = stops(&mut view);
    for step in [
        Step::Change,
        Step::Try,
        Step::Runs(false),
        Step::AskToRemove(true),
    ] {
        assert!(steps.contains(&step), "{step:?}");
    }
    assert_eq!(view.selected_plan(), Some(1));
    // The same click takes it back.
    node(&mut view, &Key::Time(22 * 60, EVERY_DAY));
    assert_eq!(view.selected_plan(), None);
    assert!(!says(
        &mut view,
        "Every day at 22:00, EvolOS turns Lights off."
    ));
}

#[test]
fn several_automations_are_rows_to_pick_one() {
    let mut view = home();
    learn(
        &mut view,
        3,
        &plan(at(18 * 60), lights().id, PlanDoes::TurnsOn),
    );
    node(&mut view, &Key::Output(lights().id));
    assert_eq!(view.selected_plan(), None);
    assert!(says(&mut view, "2 automations with this: Lights"));
    for number in [1, 3] {
        assert!(stops(&mut view).contains(&Step::Pick(Source::Plan(number))));
    }
    act(&mut view, Step::Pick(Source::Plan(3)));
    assert_eq!(view.selected_plan(), Some(3));
    act(&mut view, Step::Back);
    assert!(says(&mut view, "2 automations with this: Lights"));
}

#[test]
fn the_filters_work_together() {
    let mut view = home();
    // The kinds that exist, and no others.
    for (text, is_there) in [
        ("Times", true),
        ("Contacts", true),
        ("Values", false),
        ("Heat", false),
    ] {
        assert_eq!(
            texts(&mut view, SIZE).iter().any(|one| one == text),
            is_there,
            "{text}"
        );
    }
    act(&mut view, Step::Starts(Some(Kind::Times)));
    assert!(!says(&mut view, "Button") && says(&mut view, "22:00"));
    node(&mut view, &Key::Room("kitchen".into()));
    assert!(says(&mut view, "Nothing happens by itself here."));
    act(&mut view, Step::Starts(None));
    assert!(says(&mut view, "Button") && !says(&mut view, "22:00"));
    act(&mut view, Step::Everywhere);
    assert!(says(&mut view, "22:00"));
}

/// The labels above the middle column, and which one is chosen.
fn middle(view: &mut Automation) -> Vec<(String, bool)> {
    view.view(&mut Fonts::new(), SIZE);
    let [_, middle, _] = view.filters();
    let middle = middle.into_iter();
    middle.map(|pill| (pill.label, pill.is_chosen)).collect()
}

#[test]
fn the_middle_filter_names_the_net_and_then_the_room() {
    let mut view = home();
    assert_eq!(middle(&mut view), [("All".into(), true)]);
    node(&mut view, &Key::Room("garden".into()));
    let both = [("All".into(), false), ("Garden".into(), true)];
    assert_eq!(middle(&mut view), both);
    act(&mut view, Step::Everywhere);
    assert_eq!(middle(&mut view), [("All".into(), true)]);
}

#[test]
fn a_node_has_a_capital_letter_and_a_brand_keeps_its_own() {
    for (name, shown) in [
        (
            "temperature of Kitchen board",
            "Temperature of Kitchen board",
        ),
        ("übergang", "Übergang"),
        ("eBike charger", "eBike charger"),
        ("22:00", "22:00"),
        ("", ""),
    ] {
        assert_eq!(words::capital(name), shown);
    }
}

#[test]
fn a_chosen_room_says_how_it_is_and_what_is_there() {
    let mut view = home();
    assert!(!says(&mut view, "Window"));
    node(&mut view, &Key::Room("kitchen".into()));
    for text in ["Nothing is on", "All is closed", "Window", "nothing yet"] {
        assert!(says(&mut view, text), "{text}");
    }
    view.event(AutomationEvent::Thing(window(4, "Kitchen", Some(false))));
    assert!(says(&mut view, "Open: Window"));
    // What has no automation yet can begin one.
    let key = Key::Contact(window(4, "Kitchen", None).id);
    node(&mut view, &key);
    assert!(says(
        &mut view,
        "Nothing happens by itself with this yet: Window."
    ));
}

#[test]
fn too_many_stand_there_as_one_with_a_count() {
    let mut view = home();
    for minute in 0..20 {
        let of = plan(at(minute), lights().id, PlanDoes::TurnsOff);
        learn(&mut view, 10 + u32::from(minute), &of);
    }
    let is_kind = |what: &What| matches!(what, What::Starts(_));
    assert_eq!(count(&mut view, is_kind), 2, "times and contacts");
    assert!(says(&mut view, "21"));
    let bundle = view.net.arrange(AREA).spots[0].id;
    act(&mut view, Step::Node(bundle));
    assert_eq!(view.net.starts, Some(Kind::Times));
    // All of them are in one room, so nothing else can hold them together.
    assert_eq!(count(&mut view, |what| matches!(what, What::Start(_))), 21);
}

#[test]
fn with_a_type_the_rooms_hold_them_together() {
    let mut view = home();
    for number in 0..30_u8 {
        let mut one = window(
            100 + number,
            ["Bath", "Office", "Attic"][usize::from(number % 3)],
            None,
        );
        one.id.name = format!("button {number}");
        view.event(AutomationEvent::Thing(one.clone()));
        let start = PlanStart::Contact {
            thing: one.id,
            on: true,
        };
        learn(
            &mut view,
            100 + u32::from(number),
            &plan(start, lights().id, PlanDoes::Turns),
        );
    }
    act(&mut view, Step::Starts(Some(Kind::Contacts)));
    let is_room = |what: &What| matches!(what, What::StartRoom(_));
    assert_eq!(count(&mut view, is_room), 4);
    assert!(says(&mut view, "Attic") && says(&mut view, "10"));
    let all = view.net.arrange(AREA);
    let first = all
        .spots
        .iter()
        .find(|spot| is_room(&spot.what))
        .unwrap()
        .id;
    act(&mut view, Step::Node(first));
    assert!(view.net.place.is_some());
    assert_eq!(count(&mut view, |what| matches!(what, What::Start(_))), 10);
}

/// Nothing lies on something else, whatever the size of the window is.
#[test]
fn everything_has_its_place() {
    let mut view = home();
    for number in 0..20_u8 {
        let room = format!("Room {number}");
        let one = output(100 + number, "thing", &room, Some(true));
        view.event(AutomationEvent::Thing(one.clone()));
        if number % 2 == 0 {
            let of = plan(at(u16::from(number)), one.id, PlanDoes::TurnsOn);
            learn(&mut view, 100 + u32::from(number), &of);
        }
    }
    view.view(&mut Fonts::new(), SIZE);
    for height in [120, 300, 460, 900] {
        for width in [760, 1366, 1920] {
            let all = view.net.arrange(Rect::new(0, 100, width, height));
            for (number, one) in all.spots.iter().enumerate() {
                for other in &all.spots[number + 1..] {
                    let (x, y) = (one.at.0 - other.at.0, one.at.1 - other.at.1);
                    let far = one.radius + other.radius;
                    assert!(x * x + y * y >= far * far, "{one:?} {other:?}");
                }
            }
        }
    }
}

#[test]
fn many_rooms_without_automations_wait_behind_a_button() {
    let mut view = home();
    for number in 0..20_u8 {
        let room = format!("Room {number}");
        view.event(AutomationEvent::Thing(output(
            100 + number,
            "thing",
            &room,
            None,
        )));
    }
    assert!(says(&mut view, "23 more rooms"));
    act(&mut view, Step::MoreRooms);
    assert!(says(&mut view, "Room 19"));
    act(&mut view, Step::Back);
    assert!(!says(&mut view, "Room 19"));
}

#[test]
fn what_is_broken_says_so_in_words() {
    for (state, short, long) in [
        (
            PlanState::TargetAway,
            "not reached",
            "EvolOS does not reach the device that it switches",
        ),
        (
            PlanState::TargetGone,
            "does not exist any more",
            "Select \"Change\" and choose",
        ),
        (
            PlanState::NoTime,
            "the time is not known",
            "choose your time zone in Setup",
        ),
        (
            PlanState::NotInNet,
            "not in this net any more",
            "Put it back with",
        ),
        (
            PlanState::MayHarm,
            "may do harm",
            "Nobody said that this can do no harm",
        ),
        (
            PlanState::NotAllowed,
            "EvolOS may not switch this",
            "The page of the device says why",
        ),
    ] {
        let mut view = home();
        learn_with(&mut view, 1, &evening(), state, None);
        assert!(says(&mut view, short), "{short}");
        let place = view.net.model.place(&Key::Room("garden".into())).unwrap();
        assert!(view.net.model.places[place].is_red, "{state:?}");
        node(&mut view, &Key::Output(lights().id));
        assert!(says(&mut view, long), "{long}");
    }
    let mut view = home();
    let last = LastRun {
        at: NOW - Duration::from_secs(3600),
        result: Some(Err(ControlProblem::Unreachable)),
    };
    learn_with(&mut view, 1, &evening(), PlanState::Ready, Some(last));
    assert!(says(&mut view, "did not work last time"));
}

#[test]
fn what_a_device_does_by_itself_says_so_and_is_no_fault() {
    let mut view = home();
    learn_with(&mut view, 1, &evening(), PlanState::OnDevice, None);
    let place = view.net.model.place(&Key::Room("garden".into())).unwrap();
    assert!(!view.net.model.places[place].is_red);
    node(&mut view, &Key::Output(lights().id));
    assert!(says(&mut view, "also while EvolOS is off"));

    learn_with(&mut view, 1, &evening(), PlanState::NotTaken, None);
    let place = view.net.model.place(&Key::Room("garden".into())).unwrap();
    assert!(!view.net.model.places[place].is_red);
    assert!(says(&mut view, "Until then, it goes on as before."));
}

#[test]
fn it_says_when_it_worked_and_when_it_starts_next() {
    let mut view = home();
    // Thursday, 1 January 1970, 12:00.
    view.set_clock(Some(12 * 3_600_000));
    let last = LastRun {
        at: NOW - Duration::from_secs(3600),
        result: Some(Ok(())),
    };
    learn_with(&mut view, 1, &evening(), PlanState::Ready, Some(last));
    node(&mut view, &Key::Output(lights().id));
    assert!(says(
        &mut view,
        "It last worked today at 11:00. It starts next today at 22:00."
    ));
    for (minute, days, text) in [
        (11 * 60, EVERY_DAY, "tomorrow at 11:00"),
        (11 * 60, WORKDAYS, "tomorrow at 11:00"),
        (11 * 60, 0b1, "on Monday at 11:00"),
        (12 * 60, 0b1000, "on Thursday at 12:00"),
    ] {
        let mut view = home();
        view.set_clock(Some(12 * 3_600_000));
        let start = PlanStart::At { minute, days };
        learn(&mut view, 1, &plan(start, lights().id, PlanDoes::TurnsOn));
        node(&mut view, &Key::Output(lights().id));
        assert!(says(&mut view, text), "{text}");
    }
}

#[test]
fn what_needs_a_person_stands_above_the_net() {
    let mut view = home();
    assert!(
        !stops(&mut view)[1..]
            .iter()
            .filter(|one| **one == Step::Things)
            .nth(1)
            .is_some()
    );
    view.event(AutomationEvent::Sensor(sensor(9, "temperature", 21_000)));
    assert!(says(
        &mut view,
        "EvolOS wants to know what a sensor is for."
    ));
    // In a net without that sensor, nobody is asked.
    let other = Net {
        name: "Garden".into(),
        joins: evolos_protocol::Joins::Nothing,
        ..Net::default()
    };
    learn_net(&mut view, 2, &other);
    act(&mut view, Step::Net(2));
    assert!(!says(&mut view, "what a sensor is for"));
    act(&mut view, Step::Net(1));
    view.event(AutomationEvent::Unreadable(true));
    assert!(says(
        &mut view,
        "cannot read what Automation has saved. There is 1 more message."
    ));
    view.event(AutomationEvent::Devices(DevicesState::Missing));
    assert!(says(&mut view, "Your devices have not answered yet"));
    assert!(says(&mut view, "There are 2 more messages."));
    view.event(AutomationEvent::Devices(DevicesState::Passive));
    assert!(says(
        &mut view,
        "Your automations run on another computer of your unit."
    ));
    let mut view = home();
    let since = NOW - Duration::from_secs(60);
    view.event(AutomationEvent::Sensor(crate::tests::cards::freezer(
        9,
        Watched::Alert { since },
    )));
    let title = view.alert().unwrap().title;
    assert!(says(&mut view, &title), "{title}");
    // Whoever has seen it still finds the way.
    view.see_alert();
    assert!(says(&mut view, &title));
    view.show_alerts();
    assert!(!view.is_net_shown());
}

#[test]
fn a_small_window_shows_the_sentences_below_their_rooms() {
    let mut view = home();
    for size in [(640, 480), (400, 700), (320, 200), (1366, 400)] {
        let all = texts(&mut view, size).join(" ");
        assert!(all.contains("Things"), "{size:?} {all}");
    }
    let all = texts(&mut view, (640, 900)).join(" ");
    for text in [
        "Garden",
        "Every day at 22:00, EvolOS turns Lights off.",
        "New automation",
    ] {
        assert!(all.contains(text), "{text}: {all}");
    }
    view.act(Action::Net(Step::Pick(Source::Plan(1))));
    let all = texts(&mut view, (640, 900)).join(" ");
    assert!(
        all.contains("Try it now") && all.contains("Change"),
        "{all}"
    );
    assert_eq!(view.foot(), 0);
}

#[test]
fn the_program_knows_how_high_the_bar_is() {
    let mut view = home();
    // At rest, the net has the room.
    let least = view.foot();
    assert!(least > 0 && least < 90, "{least}");
    node(&mut view, &Key::Output(lamp().id));
    let usual = view.foot();
    assert!(usual > 100 && usual < 300, "{usual}");
    node(&mut view, &Key::Output(lights().id));
    assert_eq!(view.foot(), usual, "it stands still from one to the next");
    act(&mut view, Step::New);
    draft(&mut view, DraftStep::Begins(Kind::Times));
    assert!(view.foot() > usual);
    act(&mut view, Step::Things);
    assert_eq!(view.foot(), 0);
}

#[test]
fn five_hundred_devices_are_no_problem() {
    let mut view = home();
    for number in 0..500_u32 {
        let room = format!("Room {}", number / 20);
        let mut one = output(0, &format!("lamp {number}"), &room, Some(true));
        one.id.owner[..4].copy_from_slice(&number.to_le_bytes());
        view.event(AutomationEvent::Thing(one.clone()));
        if number < 190 {
            let of = plan(at(number as u16), one.id, PlanDoes::TurnsOn);
            learn(&mut view, 100 + number, &of);
        }
    }
    let mut fonts = Fonts::new();
    let items = view.view(&mut fonts, SIZE).len();
    assert!(items < 3000, "{items}");
    assert!(view.stops.len() < 100, "{}", view.stops.len());
    act(&mut view, Step::New);
    draft(&mut view, DraftStep::Open(Part::Target));
    let items = view.view(&mut fonts, SIZE).len();
    assert!(items < 3000, "only what can be seen is drawn: {items}");
}
