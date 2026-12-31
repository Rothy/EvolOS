//! An alert finds a person wherever they are in EvolOS.

use core::time::Duration;

use super::{tests::*, *};
use crate::app::{View, tests::*};
use evolos_protocol::{
    DevicesState, Limit, Sensor, Side, ThingId, Use, Watched, WindowEvent, keys,
};

const TITLE: &str = "The freezer is getting warm: Board";

pub(crate) fn freezer(watched: Watched) -> AutomationEvent {
    AutomationEvent::Sensor(Sensor {
        id: ThingId {
            owner: [9; 16],
            name: "5F:temperature".into(),
        },
        what: "temperature".into(),
        unit: "°C".into(),
        thousandths: Some(-9_000),
        from: "Board".into(),
        room: None,
        is_asked: true,
        what_for: Some(Use::Freezer),
        limit: Some(Limit {
            side: Side::Above,
            at: -12_000,
            well: -14_000,
            lasts: 1200,
        }),
        watched,
        proof: None,
        is_quiet: false,
    })
}

const WARM: Watched = Watched::Alert {
    since: Duration::ZERO,
};

/// Before anything is wrong.
pub(crate) fn at_rest(view: Action) -> App {
    let mut app = at_home();
    if view == Action::OpenAutomation {
        to_things(&mut app);
    } else {
        app.act(view);
    }
    app
}

pub(crate) fn warms(app: &mut App) {
    app.automation(freezer(WARM));
    app.view();
}

pub(crate) fn alarmed(view: Action) -> App {
    let mut app = at_rest(view);
    warms(&mut app);
    app
}

fn has(app: &App, action: Action) -> bool {
    app.hits.iter().any(|(_, one)| *one == action)
}

fn click(app: &mut App, action: Action) {
    let (area, _) = *app.hits.iter().rfind(|(_, one)| *one == action).unwrap();
    let (x, y) = (area.x as u32 + 5, area.y as u32 + 5);
    for pressed in [false, true, false] {
        app.window(WindowEvent::Pointer { x, y, pressed });
    }
    app.view();
}

#[test]
fn it_is_above_every_view_and_leads_to_its_card() {
    for view in [Action::OpenChat, Action::OpenDevices] {
        let mut app = alarmed(view);
        assert_eq!(app.alert_to_show().unwrap().title, TITLE);
        assert!(has(&app, Action::ShowAlert) && has(&app, Action::SeeAlert));
        click(&mut app, Action::ShowAlert);
        assert_eq!(app.view, View::Automation);
        app.act(Action::OpenChat);
        app.view();
        assert!(!has(&app, Action::ShowAlert), "the person has seen it");
    }
}

/// A task about the same thing is the first one in its list.
#[test]
fn it_does_not_hide_the_beginning_of_a_view() {
    for view in [
        Action::OpenDevices,
        Action::OpenAutomation,
        Action::OpenTasks,
    ] {
        let app = alarmed(view);
        let (area, _) = *app
            .hits
            .iter()
            .rfind(|(_, one)| *one == Action::ShowAlert)
            .unwrap();
        assert!(area.y > app.size.1 / 2, "{view:?}: {area:?}");
        assert!(
            area.bottom() < app.places().view.bottom(),
            "{view:?}: {area:?}"
        );
    }
}

#[test]
fn it_goes_once_somebody_has_seen_it_or_it_is_over() {
    let mut app = alarmed(Action::OpenDevices);
    click(&mut app, Action::SeeAlert);
    assert!(app.view == View::Devices && !has(&app, Action::SeeAlert));

    let mut app = alarmed(Action::OpenChat);
    app.automation(freezer(Watched::Well));
    app.view();
    let title = app.alert_to_show().unwrap().title;
    assert_eq!(title, "The freezer was too warm: Board");
    click(&mut app, Action::SeeAlert);
    assert_eq!(app.alert_to_show(), None);
}

#[test]
fn a_search_cannot_hide_it() {
    let mut app = alarmed(Action::OpenAutomation);
    press(&mut app, keys::TAB);
    write(&mut app, "xyz");
    app.view();
    click(&mut app, Action::ShowAlert);
    assert!(app.view == View::Automation && !has(&app, Action::ShowAlert));
}

/// Nothing happens in the chat, and nobody has set the clock.
#[test]
fn it_comes_also_if_only_time_passes() {
    let mut app = at_home();
    app.act(Action::OpenChat);
    app.automation(freezer(Watched::Away {
        since: Duration::ZERO,
    }));
    assert!(app.rest().is_some());
}

#[test]
fn a_question_comes_first() {
    let mut app = at_home();
    app.act(Action::OpenChat);
    app.automation(freezer(WARM));
    app.act(Action::Power);
    app.view();
    assert!(app.question.is_some() && !has(&app, Action::SeeAlert));
    app.act(Action::Cancel);
    app.act(Action::OpenChat);
    app.view();
    assert!(has(&app, Action::SeeAlert));
}

#[test]
fn the_keyboard_reaches_it() {
    let mut app = alarmed(Action::OpenChat);
    for _ in 0..40 {
        if app.focus == Some(Action::SeeAlert) {
            break;
        }
        press(&mut app, keys::TAB);
        app.view();
    }
    assert_eq!(app.focus, Some(Action::SeeAlert));
    press(&mut app, keys::ENTER);
    app.view();
    assert!(!has(&app, Action::SeeAlert));
}

#[test]
fn without_devices_nothing_old_is_shown() {
    let mut app = alarmed(Action::OpenChat);
    app.automation(AutomationEvent::Devices(DevicesState::Missing));
    assert!(app.alert_to_show().is_some(), "it is still true");
    app.automation_lost();
    assert_eq!(app.alert_to_show(), None);
}
