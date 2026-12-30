//! What a model may do with the net: it looks, and it proposes. It never saves anything.

use super::*;
use crate::NoPlan;
use evolos_actions::{PlanWish, StartWish};
use evolos_protocol::Side;

fn wish(start: StartWish, target: &str) -> PlanWish {
    PlanWish {
        start,
        between: None,
        target: target.into(),
        does: PlanDoes::TurnsOn,
    }
}

fn daily() -> StartWish {
    StartWish::At {
        minute: 60,
        days: EVERY_DAY,
    }
}

fn pressed(name: &str) -> StartWish {
    StartWish::Contact {
        name: name.into(),
        on: true,
    }
}

fn target(view: &Automation) -> Option<Target> {
    view.net.draft.as_ref()?.target.clone()
}

#[test]
fn a_proposal_is_shown_and_never_saved() {
    let mut view = home();
    act(&mut view, Step::Things);
    let mut wish = wish(pressed("Button"), "Lamp");
    wish.between = Some((60, 120));
    assert_eq!(view.propose(&wish, None), Ok(()));
    assert!(view.is_net_shown());
    assert!(says(&mut view, "from 01:00 to 02:00") && says(&mut view, "Save"));
    assert_eq!(view.take_effects(), []);
    assert_eq!(view.nets.plans_of(1).count(), 2);
    assert_eq!(
        view.selected_name().as_deref(),
        Some("button, turns on, lamp")
    );
    draft(&mut view, DraftStep::Save);
    assert_eq!(sent(&mut view).2.between, Some((60, 120)));
}

#[test]
fn a_name_is_found_as_people_say_it() {
    let mut view = home();
    let board = |owner, name: &str, room: &str| {
        AutomationEvent::Thing(output(owner, name, room, Some(false)))
    };
    view.event(board(20, "lamp", "Bath"));
    view.event(board(21, "desk lamp", "Office"));
    view.event(board(22, "Desk Fan", "Office"));
    let output = |owner, name: &str| Some(Target::Output(output(owner, name, "", None).id));
    for (name, found) in [
        ("lights", output(2, "lights")),
        ("LIGHTS", output(2, "lights")),
        ("lig", output(2, "lights")),
        ("fan", output(22, "Desk Fan")),
        ("lamp (Bath)", output(20, "lamp")),
        ("bath lamp", output(20, "lamp")),
        ("lamp of Board 20", output(20, "lamp")),
        ("desk lamp", output(21, "desk lamp")),
        ("all lights", Some(Target::Group(7))),
    ] {
        assert_eq!(view.propose(&wish(daily(), name), None), Ok(()), "{name}");
        assert_eq!(target(&view), found, "{name}");
    }
    let no = |view: &mut Automation, wish: &PlanWish| view.propose(wish, None).unwrap_err();
    draft(&mut view, DraftStep::Cancel);
    assert_eq!(
        no(&mut view, &wish(daily(), "lamp")),
        NoPlan::Several("lamp".into())
    );
    assert_eq!(
        no(&mut view, &wish(daily(), "desk")),
        NoPlan::Several("desk".into())
    );
    assert_eq!(
        no(&mut view, &wish(daily(), "sauna")),
        NoPlan::Unknown("sauna".into())
    );
    assert_eq!(
        no(&mut view, &wish(daily(), " ")),
        NoPlan::Unknown(" ".into())
    );
    assert_eq!(
        no(&mut view, &wish(daily(), "boiler")),
        NoPlan::Unfit("boiler".into())
    );
    assert_eq!(
        no(&mut view, &wish(daily(), "button")),
        NoPlan::Unfit("button".into())
    );
    assert_eq!(
        no(&mut view, &wish(pressed("lights"), "lights")),
        NoPlan::Unfit("lights".into())
    );
    assert!(view.net.draft.is_none());
    // The room that the person looks at decides.
    node(&mut view, &Key::Room("bath".into()));
    assert_eq!(view.propose(&wish(daily(), "lamp"), None), Ok(()));
    assert_eq!(target(&view), output(20, "lamp"));
}

#[test]
fn a_value_can_start_something() {
    let mut view = home();
    let start = |name: &str| StartWish::Value {
        name: name.into(),
        side: Side::Above,
        at: 25_000,
    };
    for name in [
        "temperature",
        "temperature of Board 6",
        "temperature (Office)",
    ] {
        assert_eq!(
            view.propose(&wish(start(name), "lamp"), None),
            Ok(()),
            "{name}"
        );
        assert!(says(&mut view, "rises above") && says(&mut view, "25 °C"));
    }
    let unfit = view.propose(&wish(start("button"), "lamp"), None);
    assert_eq!(unfit, Err(NoPlan::Unfit("button".into())));
}

#[test]
fn only_the_plan_that_was_meant_is_changed() {
    let mut view = home();
    // The person has selected something else by now.
    node(&mut view, &Key::Output(lamp().id));
    assert_eq!(view.selected_plan(), Some(2));
    assert_eq!(view.propose(&wish(daily(), "lights"), Some(1)), Ok(()));
    draft(&mut view, DraftStep::Save);
    assert_eq!(sent(&mut view).1, Some(1));
    // And nothing changes while that is saved.
    let other = view.propose(&wish(daily(), "lamp"), None);
    assert_eq!(other, Err(NoPlan::NotNow));

    let mut view = home();
    view.event(AutomationEvent::PlanGone(1));
    let gone = view.propose(&wish(daily(), "lights"), Some(1));
    assert_eq!(gone, Err(NoPlan::NotNow));
    assert!(!view.propose_to_remove(1) && view.propose_to_remove(2));
    assert!(says(&mut view, "Remove this automation?"));
    assert_eq!(view.take_effects(), []);
    view.event(AutomationEvent::PlanGone(2));
    assert!(!says(&mut view, "Remove this automation?"));
    view.event(AutomationEvent::Devices(DevicesState::Passive));
    assert_eq!(
        view.propose(&wish(daily(), "lamp"), None),
        Err(NoPlan::NotNow)
    );
}

/// A question whether to remove something does not cost what a person has begun.
#[test]
fn a_draft_waits_behind_a_question() {
    let mut view = home();
    act(&mut view, Step::New);
    draft(&mut view, DraftStep::Begins(Kind::Times));
    assert!(view.propose_to_remove(2));
    assert!(says(&mut view, "Remove this automation?") && !says(&mut view, "Save"));
    act(&mut view, Step::AskToRemove(false));
    assert!(says(&mut view, "Save") && says(&mut view, "08:00"));
}

#[test]
fn what_is_selected_has_a_short_name() {
    let mut view = home();
    assert_eq!(view.selected_name(), None);
    node(&mut view, &Key::Room("garden".into()));
    assert_eq!(view.selected_name().as_deref(), Some("Garden"));
    node(&mut view, &Key::Output(lights().id));
    assert_eq!(
        view.selected_name().as_deref(),
        Some("22:00, turns off, lights")
    );
    // The room belongs to its name, because there are two of them.
    let long = output(30, "a very long lamp", "Attic below the roof", None);
    let other = output(32, "a very long lamp", "Cellar", None);
    let mut contact = window(31, "Hall", None);
    contact.id.name = "a very very long button".into();
    for one in [long.clone(), other, contact.clone()] {
        view.event(AutomationEvent::Thing(one));
    }
    let start = PlanStart::Contact {
        thing: contact.id,
        on: true,
    };
    learn(
        &mut view,
        9,
        &plan(start, long.id.clone(), PlanDoes::TurnsOn),
    );
    act(&mut view, Step::Everywhere);
    node(&mut view, &Key::Output(long.id));
    let name = view.selected_name().unwrap();
    assert!(
        name.chars().count() <= 60 && name.ends_with("..."),
        "{name}"
    );
}

#[test]
fn the_time_zone_comes_first_on_each_channel() {
    let mut view = Automation::default();
    view.set_zone("Europe/Berlin");
    assert_eq!(view.take_effects(), [], "nobody is there yet");
    let berlin = || AutomationRequest::Zone("Europe/Berlin".into());
    view.connected();
    assert_eq!(view.take_effects(), [berlin()]);
    view.set_zone("Europe/Berlin");
    assert_eq!(view.take_effects(), []);
    view.set_zone("Asia/Tokyo");
    assert_eq!(
        view.take_effects(),
        [AutomationRequest::Zone("Asia/Tokyo".into())]
    );
    view.lost();
    view.set_zone("Europe/Berlin");
    view.connected();
    assert_eq!(view.take_effects(), [berlin()]);
}
