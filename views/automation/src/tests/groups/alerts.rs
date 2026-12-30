//! What a person hears of a group by itself.

use super::{super::cards::freezer, *};

fn title(view: &Automation) -> String {
    view.alert().map(|alert| alert.title).unwrap_or_default()
}

fn text(view: &Automation) -> String {
    view.alert().map(|alert| alert.text).unwrap_or_default()
}

fn minutes(minutes: u64) -> Duration {
    Duration::from_secs(minutes * 60)
}

/// Four windows, of which these are open, as this view has known for an hour.
fn open(rooms: &[&str], tells: Tells, watched: Watched) -> Automation {
    let all = ["Kitchen", "Bath", "Hall", "Office"];
    let windows = (1..).zip(all);
    let windows = windows.map(|(at, room)| window(at, room, Some(!rooms.contains(&room))));
    let windows: Vec<Thing> = windows.collect();
    let mut view = home(&windows, Some(tells), watched);
    view.tick(NOW + minutes(60));
    view
}

fn set(view: &mut Automation, room: &str, is_open: bool) {
    let all = ["Kitchen", "Bath", "Hall", "Office"];
    let owner = all.iter().position(|one| *one == room).unwrap() as u8 + 1;
    view.event(AutomationEvent::Thing(window(owner, room, Some(!is_open))));
}

#[test]
fn an_alert_says_what_is_open_since_when_and_what_to_do() {
    let since = NOW + minutes(35);
    let watched = Watched::Alert { since };
    let view = open(&["Kitchen", "Bath"], Tells::AfterAWhile, watched);
    assert_eq!(title(&view), "2 windows are open: Windows, Downstairs");
    assert_eq!(
        text(&view),
        "Open now: Bath, Kitchen. The first one has been open for 25 minutes. Close what should \
         not be open."
    );
    let view = open(&["Bath"], Tells::AfterAWhile, watched);
    assert_eq!(title(&view), "A window is open: Windows, Downstairs");
    assert!(text(&view).starts_with("Open for 25 minutes: Bath. "));
    for watched in [Watched::Well, Watched::Beyond { since }] {
        assert_eq!(open(&["Bath"], Tells::AfterAWhile, watched).alert(), None);
    }
}

#[test]
fn it_comes_again_if_more_are_open_or_after_a_day() {
    let since = NOW;
    let mut view = open(&["Kitchen"], Tells::AtOnce, Watched::Alert { since });
    view.see_alert();
    assert_eq!(view.alert(), None);
    assert!(view.may_alert(), "time alone can bring it again");
    set(&mut view, "Hall", true);
    assert_eq!(title(&view), "2 windows are open: Windows, Downstairs");
    view.see_alert();
    set(&mut view, "Hall", false);
    set(&mut view, "Office", true);
    assert_eq!(view.alert(), None, "not more than when it was seen");
    view.tick(NOW + minutes(60 + 24 * 60) - Duration::from_secs(1));
    assert_eq!(view.alert(), None);
    view.tick(NOW + minutes(60 + 24 * 60));
    assert!(view.alert().is_some());
    // Once all were closed, the next one is something new.
    view.see_alert();
    let group = view.groups.get(7).unwrap().group.clone();
    tell(&mut view, 7, &group, Watched::Well);
    tell(&mut view, 7, &group, Watched::Alert { since });
    assert!(view.alert().is_some());
}

/// The person wanted to hear of it after 15 minutes, also of the second one.
#[test]
fn another_open_window_has_its_15_minutes_too() {
    let watched = Watched::Alert { since: NOW };
    let mut view = open(&["Kitchen"], Tells::AfterAWhile, watched);
    view.see_alert();
    set(&mut view, "Hall", true);
    assert_eq!(view.alert(), None, "it has just opened");
    view.tick(NOW + minutes(60 + 14));
    assert_eq!(view.alert(), None);
    view.tick(NOW + minutes(60 + 15));
    assert_eq!(title(&view), "2 windows are open: Windows, Downstairs");
    // Whoever has read that two are open knows of both.
    let mut view = open(&["Kitchen"], Tells::AfterAWhile, watched);
    set(&mut view, "Hall", true);
    view.see_alert();
    view.tick(NOW + minutes(60 + 20));
    assert_eq!(view.alert(), None);
}

#[test]
fn silence_is_no_closed_window() {
    let since = NOW;
    let mut view = open(&[], Tells::AtOnce, Watched::Silent { since });
    let away = Thing {
        is_reached: false,
        ..window(2, "Bath", Some(true))
    };
    view.event(AutomationEvent::Thing(away));
    assert_eq!(
        title(&view),
        "Nobody knows whether all is closed: Windows, Downstairs"
    );
    assert!(text(&view).starts_with("EvolOS does not hear of these: Bath."));
    let group = view.groups.get(7).unwrap().group.clone();
    tell(&mut view, 8, &group, Watched::Silent { since });
    assert_eq!(title(&view), "2 groups have contacts that are not reached");
    view.see_alert();
    assert_eq!(view.alert(), None, "one alert for both");
    tell(&mut view, 8, &group, Watched::Gone);
    assert_eq!(title(&view), "Something is missing: Windows, Downstairs");
    view.see_alert();
    view.tick(NOW + minutes(60 * 100));
    assert_ne!(
        title(&view),
        "Something is missing: Windows, Downstairs",
        "told once"
    );
}

#[test]
fn a_lost_network_is_one_alert_for_sensors_and_groups() {
    let away = Watched::Away { since: NOW };
    let mut view = open(&["Kitchen"], Tells::AtOnce, away);
    view.event(AutomationEvent::Sensor(freezer(9, away)));
    assert_eq!(title(&view), "EvolOS does not reach your devices");
    view.see_alert();
    assert_eq!(view.alert(), None);
}

#[test]
fn what_is_more_urgent_comes_first() {
    let since = NOW;
    let mut view = open(&["Kitchen"], Tells::AtOnce, Watched::Alert { since });
    view.event(AutomationEvent::Sensor(freezer(
        8,
        Watched::Silent { since },
    )));
    view.event(AutomationEvent::Sensor(freezer(
        9,
        Watched::Alert { since },
    )));
    let mut titles = Vec::new();
    while let Some(alert) = view.alert() {
        titles.push(alert.title);
        view.see_alert();
    }
    assert_eq!(
        titles,
        [
            "The freezer is getting warm: Board 9",
            "A window is open: Windows, Downstairs",
            "No new values: Freezer (Board 8)",
        ]
    );
}

#[test]
fn an_alert_leads_to_its_group() {
    let mut view = open(&["Kitchen"], Tells::AtOnce, Watched::Alert { since: NOW });
    for owner in 10..20 {
        view.event(AutomationEvent::Sensor(sensor(
            owner,
            "temperature",
            21_000,
        )));
    }
    let is_seen = |view: &mut Automation| {
        view.view(&mut Fonts::new(), SIZE);
        let mut hits = view.hits.iter();
        hits.any(|(_, action)| *action == Action::Group(GroupStep::Change(7)))
    };
    assert!(
        !is_seen(&mut view),
        "the questions of the sensors are above it"
    );
    view.see_alert();
    view.show_alerts();
    assert!(is_seen(&mut view));
}

#[test]
fn a_group_that_is_removed_takes_its_alert_along() {
    let mut view = open(&["Kitchen"], Tells::AtOnce, Watched::Alert { since: NOW });
    view.event(AutomationEvent::GroupGone(7));
    assert!(view.alert().is_none() && !view.may_alert());
    // The cell says that one is open, and this view has not heard which one.
    let nothing = group("Doors", [], Some(Tells::AtOnce));
    tell(&mut view, 7, &nothing, Watched::Alert { since: NOW });
    assert_eq!(title(&view), "One is open: Doors");
}

/// While a contact is open, the cell says nothing about what is missing or silent.
#[test]
fn what_was_read_does_not_come_again_after_each_window() {
    let since = NOW;
    for watched in [Watched::Gone, Watched::Silent { since }] {
        let mut view = open(&[], Tells::AtOnce, watched);
        let group = view.groups.get(7).unwrap().group.clone();
        assert!(view.alert().is_some());
        view.see_alert();
        for _ in 0..3 {
            tell(&mut view, 7, &group, Watched::Alert { since });
            assert!(title(&view).contains("open"));
            view.see_alert();
            tell(&mut view, 7, &group, watched);
            assert_eq!(view.alert(), None, "{watched:?}");
        }
        for well in [Watched::Well, Watched::Beyond { since }] {
            tell(&mut view, 7, &group, well);
            tell(&mut view, 7, &group, watched);
            assert!(view.alert().is_some(), "this is something new");
            view.see_alert();
        }
    }
}

/// The kitchen is open and then not reached, and after that the bath opens.
#[test]
fn the_time_is_only_said_of_the_one_that_is_open_for_so_long() {
    let since = NOW + minutes(40);
    let mut view = open(&["Kitchen"], Tells::AtOnce, Watched::Alert { since });
    let away = Thing {
        is_reached: false,
        ..window(1, "Kitchen", Some(false))
    };
    view.event(AutomationEvent::Thing(away));
    assert_eq!(
        title(&view),
        "One was open, and nobody knows whether it still is: Windows, Downstairs"
    );
    assert_eq!(
        text(&view),
        "Close what should not be open. 1 is not reached: Kitchen."
    );
    set(&mut view, "Bath", true);
    assert_eq!(
        text(&view),
        "Open now: Bath. Close it if it should not be open. 1 is not reached: Kitchen."
    );
    set(&mut view, "Hall", true);
    assert_eq!(
        text(&view),
        "Open now: Bath, Hall. Close what should not be open. 1 is not reached: Kitchen."
    );
    assert!(!says(&mut view, "20 minutes") && !says(&mut view, "just opened"));
    // The one that is open for so long is reached, and another one is not.
    let mut view = open(&["Bath"], Tells::AtOnce, Watched::Alert { since });
    let away = Thing {
        is_reached: false,
        ..window(1, "Kitchen", Some(true))
    };
    view.event(AutomationEvent::Thing(away));
    assert!(text(&view).starts_with("Open for 20 minutes: Bath. "));
}

#[test]
fn an_alert_that_was_read_while_the_window_was_away_stays_read() {
    let mut view = open(&["Kitchen"], Tells::AtOnce, Watched::Alert { since: NOW });
    let kitchen = window(1, "Kitchen", Some(false));
    let away = Thing {
        is_reached: false,
        ..kitchen.clone()
    };
    view.event(AutomationEvent::Thing(away));
    view.see_alert();
    view.event(AutomationEvent::Thing(kitchen));
    assert_eq!(view.alert(), None);
    set(&mut view, "Bath", true);
    assert!(view.alert().is_some(), "one more");
}
