//! What a person hears by itself, and what not.

use evolos_protocol::{Sensor, Watched};

use super::{cards::*, *};

const NOW: Duration = Duration::from_secs(10_000);

fn since(minutes: u64) -> Duration {
    NOW - Duration::from_secs(minutes * 60)
}

fn title(view: &Automation) -> String {
    view.alert().map(|alert| alert.title).unwrap_or_default()
}

#[test]
fn a_wrong_value_comes_first_and_silence_is_one_alert() {
    let silent = |owner| freezer(owner, Watched::Silent { since: since(40) });
    let warm = freezer(1, Watched::Alert { since: since(25) });
    let mut view = measuring((2..7).map(silent).chain([warm.clone()]));
    assert_eq!(title(&view), "The freezer is getting warm: Board 1");
    assert!(
        view.alert()
            .unwrap()
            .text
            .starts_with("This began 25 minutes ago. Is its door")
    );
    view.see_alert();
    assert_eq!(title(&view), "5 sensors send no new values");
    view.see_alert();
    assert_eq!(view.alert(), None);

    // The same again is no news. After it was over, it is.
    view.event(AutomationEvent::Sensor(warm.clone()));
    assert_eq!(view.alert(), None);
    view.event(AutomationEvent::Sensor(freezer(1, Watched::Well)));
    view.event(AutomationEvent::Sensor(warm));
    assert_eq!(title(&view), "The freezer is getting warm: Board 1");
}

#[test]
fn a_lost_network_is_one_alert_and_only_after_a_while() {
    let away = |owner| freezer(owner, Watched::Away { since: since(29) });
    let mut view = measuring((1..=40).map(away));
    assert_eq!(view.alert(), None);
    view.tick(NOW + Duration::from_secs(60));
    assert_eq!(title(&view), "EvolOS does not reach your devices");
    view.event(AutomationEvent::Sensor(freezer(
        41,
        Watched::Alert { since: since(20) },
    )));
    assert_eq!(title(&view), "The freezer is getting warm: Board 41");
    view.see_alert();
    view.see_alert();
    assert_eq!(view.alert(), None, "two alerts and not 41");
}

fn warm(value: i32) -> AutomationEvent {
    AutomationEvent::Sensor(Sensor {
        thousandths: Some(value),
        ..freezer(1, Watched::Alert { since: since(25) })
    })
}

#[test]
fn what_was_seen_comes_back_if_it_gets_worse() {
    let mut view = measuring([]);
    view.event(warm(-11_000));
    view.see_alert();
    view.event(warm(-6_100));
    assert_eq!(view.alert(), None);
    view.event(warm(-6_000));
    assert!(view.alert().is_some(), "five degrees more");
    view.see_alert();
    view.event(warm(-9_000));
    view.event(warm(-5_000));
    assert_eq!(view.alert(), None, "not worse than when it was seen");
}

#[test]
fn what_was_seen_comes_back_every_day_while_it_lasts() {
    let mut view = measuring([]);
    let day = Duration::from_secs(24 * 60 * 60);
    view.event(warm(-11_000));
    view.see_alert();
    view.tick(NOW + day - Duration::from_secs(1));
    assert_eq!(view.alert(), None);
    view.tick(NOW + day);
    assert!(view.alert().is_some());
    view.see_alert();
    assert_eq!(view.alert(), None);
}

#[test]
fn a_freezer_that_was_warm_at_night_is_told_in_the_morning() {
    let mut view = measuring([]);
    view.event(warm(5_000));
    view.tick(NOW + Duration::from_secs(9 * 60 * 60 + 35 * 60));
    view.event(AutomationEvent::Sensor(freezer(1, Watched::Well)));
    assert_eq!(title(&view), "The freezer was too warm: Board 1");
    let text = view.alert().unwrap().text;
    assert!(text.starts_with("It lasted 10 hours. "), "{text}");
    view.tick(NOW + Duration::from_secs(12 * 60 * 60));
    let text = view.alert().unwrap().text;
    assert!(text.contains("ended 2 hours ago"), "{text}");
    view.see_alert();
    assert_eq!(view.alert(), None);

    // Whoever has seen it while it was warm knows it already.
    view.event(warm(5_000));
    view.see_alert();
    view.event(AutomationEvent::Sensor(freezer(1, Watched::Well)));
    assert_eq!(view.alert(), None);
}

#[test]
fn whatever_is_not_watched_any_more_is_told_once() {
    let hours = |hours: u64| Duration::from_secs(hours * 60 * 60);
    for (watched, wanted) in [
        (
            Watched::Gone,
            "Nobody watches this any more: Freezer (Board 1)",
        ),
        (
            Watched::Unproven,
            "Nobody knows how old this value is: Freezer (Board 1)",
        ),
        (
            Watched::Settling { since: NOW },
            "It is still not cold: Freezer (Board 1)",
        ),
    ] {
        let mut view = measuring([freezer(1, watched)]);
        view.tick(NOW + hours(11));
        let is_early = matches!(watched, Watched::Settling { .. });
        assert_eq!(view.alert().is_none(), is_early);
        view.tick(NOW + hours(12));
        assert_eq!(title(&view), wanted);
        view.see_alert();
        view.tick(NOW + hours(100));
        assert_eq!(view.alert(), None);
    }
}

#[test]
fn a_search_does_not_hide_the_card_of_an_alert() {
    let mut view = measuring([freezer(1, Watched::Gone)]);
    write(&mut view, "xyz");
    assert!(!says(&mut view, "Board 1"));
    view.show_alerts();
    assert!(says(&mut view, "Remove this card"));
    view.act(Action::Net(crate::net::Step::Open));
    assert!(!says(&mut view, "Remove this card"), "this is the net");
    view.show_alerts();
    assert!(says(&mut view, "Remove this card"));
}

#[test]
fn nobody_hears_what_they_do_not_want_to_hear() {
    let mut quiet = freezer(1, Watched::Alert { since: since(25) });
    quiet.is_quiet = true;
    let mut view = measuring([
        quiet,
        freezer(2, Watched::Beyond { since: since(5) }),
        freezer(3, Watched::Settling { since: NOW }),
        sensor(4, "temperature", 21_000),
    ]);
    assert_eq!(view.alert(), None);
    assert!(
        says(&mut view, "The freezer is getting warm"),
        "the card does"
    );
}

#[test]
fn alerts_can_be_turned_off_and_on() {
    let mut view = measuring([freezer(1, Watched::Well)]);
    let is_it = |one: &Action| matches!(one, Action::Quiet(..));
    let action = actions(&mut view).into_iter().find(is_it).unwrap();
    assert!(matches!(action, Action::Quiet(_, true)));
    view.act(action);
    let effects = view.take_effects();
    assert!(matches!(
        effects[..],
        [AutomationRequest::Quiet { is_quiet: true, .. }]
    ));
    let mut quiet = freezer(1, Watched::Well);
    quiet.is_quiet = true;
    view.event(AutomationEvent::Sensor(quiet));
    assert!(says(&mut view, "You turned the alerts off"));
    assert!(!says(&mut view, "EvolOS tells you before"));
    let action = actions(&mut view).into_iter().find(is_it).unwrap();
    assert!(matches!(action, Action::Quiet(_, false)));
}

#[test]
fn an_automation_without_its_device_can_be_ended() {
    let mut view = measuring([freezer(1, Watched::Gone)]);
    assert!(says(&mut view, "Its device was removed"));
    let all = actions(&mut view);
    assert!(matches!(all[..], [Action::End(_)]), "{all:?}");
    view.act(all[0]);
    let effects = view.take_effects();
    let [
        AutomationRequest::Choose {
            id, what_for: None, ..
        },
    ] = effects[..]
    else {
        panic!("{effects:?}");
    };
    view.event(AutomationEvent::SensorGone(freezer(1, Watched::Gone).id));
    view.event(AutomationEvent::Chosen { id });
    assert!(!view.is_waiting() && says(&mut view, "No devices yet"));
}
