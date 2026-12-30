//! The card of a sensor, and the one question on it.

use evolos_protocol::{Limit, Proof, Sensor, Side, Use, Watched};

use super::*;

const NOW: Duration = Duration::from_secs(10_000);
const FREEZER: Limit = Limit {
    side: Side::Above,
    at: -12_000,
    well: -14_000,
    lasts: 1200,
};

pub fn sensor(owner: u8, what: &str, thousandths: i32) -> Sensor {
    let is_asked = what == "temperature";
    Sensor {
        id: ThingId {
            owner: [owner; 16],
            name: format!("5F:{what}"),
        },
        what: what.into(),
        unit: if is_asked { "°C" } else { "%" }.into(),
        thousandths: Some(thousandths),
        from: format!("Board {owner}"),
        room: None,
        is_asked,
        what_for: None,
        limit: None,
        watched: Watched::Well,
        proof: None,
        is_quiet: false,
    }
}

pub fn freezer(owner: u8, watched: Watched) -> Sensor {
    Sensor {
        what_for: Some(Use::Freezer),
        limit: Some(FREEZER),
        watched,
        ..sensor(owner, "temperature", -18_000)
    }
}

pub fn measuring(sensors: impl IntoIterator<Item = Sensor>) -> Automation {
    let mut view = with([]);
    view.tick(NOW);
    for one in sensors {
        view.event(AutomationEvent::Sensor(one));
    }
    view
}

/// What can be selected on the cards.
pub fn actions(view: &mut Automation) -> Vec<Action> {
    view.view(&mut Fonts::new(), SIZE);
    let actions = view.stops.iter().map(|stop| stop.action);
    let is_card = |one: &Action| {
        matches!(
            one,
            Action::Choose(..)
                | Action::Change(_)
                | Action::Prove(_)
                | Action::End(_)
                | Action::Quiet(..)
        )
    };
    actions.filter(is_card).collect()
}

fn choose(view: &mut Automation, wanted: Use) -> u32 {
    let is_it = |one: &Action| matches!(one, Action::Choose(_, what_for) if *what_for == wanted);
    let action = actions(view).into_iter().find(is_it).unwrap();
    view.act(action);
    match view.take_effects()[..] {
        [AutomationRequest::Choose { id, what_for, .. }] => {
            assert_eq!(what_for, Some(wanted));
            id
        }
        ref other => panic!("{other:?}"),
    }
}

#[test]
fn a_board_with_many_values_asks_once() {
    let all = ["temperature", "humidity", "light"].map(|what| sensor(1, what, 21_400));
    let mut view = measuring(all);
    assert_eq!(actions(&mut view).len(), 5, "five answers to one question");
    for text in [
        "Board 1",
        "21.4 °C",
        "What is this for?",
        "humidity 21.4 %, light 21.4 %",
    ] {
        assert!(says(&mut view, text), "{text}");
    }
    assert!(!says(&mut view, "No devices yet"));
    assert!(
        !says(&mut view, "The outputs and contacts"),
        "there are none"
    );
}

#[test]
fn nothing_is_promised_before_it_is_saved() {
    let mut view = measuring([sensor(1, "temperature", 21_400)]);
    let id = choose(&mut view, Use::Freezer);
    assert!(view.is_waiting() && actions(&mut view).is_empty());
    assert!(says(&mut view, "Saving") && !says(&mut view, "EvolOS tells you"));

    view.event(AutomationEvent::NotChosen { id });
    assert!(says(&mut view, "EvolOS could not save this") && !view.is_waiting());

    let id = choose(&mut view, Use::Freezer);
    let settling = freezer(1, Watched::Settling { since: NOW });
    view.event(AutomationEvent::Sensor(Sensor {
        proof: Some(Proof::Waiting),
        ..settling.clone()
    }));
    view.event(AutomationEvent::Chosen { id });
    assert!(says(&mut view, "Freezer: Board 1"));
    let promise = "EvolOS tells you before the freezer thaws: above -12 °C for 20 minutes.";
    assert!(says(&mut view, promise));
    assert!(says(&mut view, "only while it is on"));
    view.event(AutomationEvent::Sensor(settling));
    assert!(says(&mut view, "begins to watch once it is cold there"));
    assert!(!says(&mut view, promise), "not yet");
    assert!(!says(&mut view, "could not save"));
}

#[test]
fn an_answer_that_never_comes_is_a_failure() {
    let mut view = measuring([sensor(1, "temperature", 21_400)]);
    choose(&mut view, Use::Room);
    view.tick(NOW + Duration::from_secs(89));
    assert!(view.is_waiting());
    view.tick(NOW + Duration::from_secs(90));
    assert!(!view.is_waiting() && says(&mut view, "EvolOS could not save this"));
}

#[test]
fn a_person_can_change_their_mind_and_change_it_back() {
    let mut view = measuring([freezer(1, Watched::Well)]);
    let change = actions(&mut view)[1];
    assert!(matches!(change, Action::Change(_)));
    view.act(change);
    assert!(says(&mut view, "What is this for?"));
    view.act(change);
    assert!(says(&mut view, "EvolOS tells you before the freezer thaws"));
    view.act(change);
    let id = choose(&mut view, Use::Other);
    view.event(AutomationEvent::Sensor(Sensor {
        what_for: Some(Use::Other),
        ..sensor(1, "temperature", 21_400)
    }));
    view.event(AutomationEvent::Chosen { id });
    assert!(!says(&mut view, "What is this for?"), "nobody asks again");
    assert!(!says(&mut view, "EvolOS tells you"));
}

#[test]
fn an_answer_that_was_saved_after_all_is_no_failure() {
    let mut view = measuring([sensor(1, "temperature", 21_400)]);
    choose(&mut view, Use::Freezer);
    view.tick(NOW + Duration::from_secs(90));
    assert!(says(&mut view, "EvolOS could not save this"));
    view.event(AutomationEvent::Sensor(freezer(1, Watched::Well)));
    assert!(!says(&mut view, "EvolOS could not save this"));
}

#[test]
fn a_sensor_that_moved_can_be_let_go() {
    let mut view = measuring([freezer(1, Watched::Silent { since: NOW })]);
    let find = |view: &mut Automation, is_it: fn(&Action) -> bool| {
        let action = actions(view).into_iter().find(is_it).unwrap();
        view.act(action);
    };
    find(&mut view, |one| matches!(one, Action::Change(_)));
    find(&mut view, |one| matches!(one, Action::End(_)));
    let effects = view.take_effects();
    assert!(
        matches!(
            effects[..],
            [AutomationRequest::Choose { what_for: None, .. }]
        ),
        "{effects:?}"
    );
}

#[test]
fn nothing_is_promised_that_is_not_kept() {
    for watched in [
        Watched::Settling { since: NOW },
        Watched::Silent { since: NOW },
        Watched::Away { since: NOW },
        Watched::Unproven,
        Watched::Gone,
    ] {
        let mut view = measuring([freezer(1, watched)]);
        assert!(!says(&mut view, "EvolOS tells you"), "{watched:?}");
    }
}

#[test]
fn an_old_value_says_how_old_it_is() {
    let since = NOW - Duration::from_secs(2 * 60 * 60);
    let old = |what| Sensor {
        watched: Watched::Silent { since },
        ..sensor(1, what, 21_000)
    };
    let mut view = measuring([old("temperature"), old("humidity")]);
    assert!(says(&mut view, "Measured 2 hours ago"));
    assert!(says(&mut view, "humidity 21 % (2 hours ago)"));
}

#[test]
fn a_copy_shows_values_and_asks_nothing() {
    let mut view = measuring([sensor(1, "temperature", 21_000)]);
    view.event(AutomationEvent::Devices(DevicesState::Passive));
    assert!(says(&mut view, "21 °C") && !says(&mut view, "What is this for?"));
}

#[test]
fn what_needs_a_person_is_at_the_top() {
    let since = NOW - Duration::from_secs(1500);
    let mut view = measuring([
        freezer(1, Watched::Well),
        sensor(2, "temperature", 21_000),
        freezer(3, Watched::Silent { since }),
        freezer(4, Watched::Alert { since }),
        sensor(5, "humidity", 40_000),
    ]);
    let all = texts(&mut view, (1366, 3000)).join(" ");
    let place = |board: &str| all.find(board).unwrap();
    let places = ["Board 4", "Board 3", "Board 2", "Board 1", "Board 5"].map(place);
    assert!(places.is_sorted(), "{places:?}");
    assert!(says(
        &mut view,
        "This began 25 minutes ago. Is its door closed"
    ));
    assert!(says(&mut view, "The last value came 25 minutes ago."));
}

#[test]
fn a_test_says_what_to_do_and_what_came_of_it() {
    let mut view = measuring([freezer(1, Watched::Settling { since: NOW })]);
    let prove = actions(&mut view)[0];
    view.act(prove);
    let effects = view.take_effects();
    assert!(matches!(effects[..], [AutomationRequest::Prove(_)]));
    for (proof, text) in [
        (Proof::Waiting, "Hold the sensor in your hand"),
        (Proof::Works, "It works"),
        (Proof::NotProven, "The value did not rise"),
    ] {
        view.event(AutomationEvent::Sensor(Sensor {
            proof: Some(proof),
            ..freezer(1, Watched::Settling { since: NOW })
        }));
        assert!(says(&mut view, text), "{text}");
        let in_place = says(&mut view, "Put the sensor in its place");
        assert_eq!(in_place, proof != Proof::Waiting, "one thing at a time");
        let can_test = actions(&mut view).contains(&prove);
        assert_eq!(can_test, proof != Proof::Waiting);
    }
}

#[test]
fn without_the_devices_nothing_can_be_chosen() {
    let mut view = measuring([sensor(1, "temperature", 21_000)]);
    view.event(AutomationEvent::Devices(DevicesState::Missing));
    assert!(actions(&mut view).is_empty());
    choose_nothing(&mut view);
    view.event(AutomationEvent::Devices(DevicesState::Active));
    assert_eq!(actions(&mut view).len(), 5);
    view.lost();
    assert!(!says(&mut view, "What is this for?"));
}

fn choose_nothing(view: &mut Automation) {
    assert!(says(view, "Device management has not told everything yet"));
    assert!(view.take_effects().is_empty());
}

#[test]
fn the_search_finds_a_card_and_the_keyboard_uses_it() {
    let mut view = measuring([freezer(1, Watched::Well), sensor(2, "temperature", 5_000)]);
    write(&mut view, "freezer");
    assert!(says(&mut view, "Board 1") && !says(&mut view, "Board 2"));
    view.view(&mut Fonts::new(), SIZE);
    press(&mut view, keys::ENTER);
    press(&mut view, keys::ENTER);
    assert!(matches!(
        view.take_effects()[..],
        [AutomationRequest::Prove(_)]
    ));
}

#[test]
fn a_sensor_that_is_gone_takes_its_card_along() {
    let mut view = measuring([sensor(1, "temperature", 21_000)]);
    let id = choose(&mut view, Use::Room);
    let gone = sensor(1, "temperature", 0).id;
    view.event(AutomationEvent::SensorGone(gone));
    view.event(AutomationEvent::Chosen { id });
    assert!(!view.is_waiting() && says(&mut view, "No devices yet"));
}

#[test]
fn numbers_are_written_as_people_write_them() {
    for (thousandths, text) in [
        (-18_000, "-18 °C"),
        (-40, "0 °C"),
        (21_449, "21.4 °C"),
        (-1_260, "-1.3 °C"),
        (i32::MIN, "-2147483.6 °C"),
    ] {
        let mut view = measuring([sensor(1, "temperature", thousandths)]);
        assert!(texts(&mut view, SIZE).join(" ").contains(text), "{text}");
    }
}
