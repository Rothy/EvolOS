//! What a model may do with the net: it looks, and it proposes. It never saves anything.

use super::*;
use crate::{Meant, NoPlan, Return, Runs};
use evolos_actions::{OneDay, PlanWish, StartWish};
use evolos_protocol::{Side, Tells};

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
    assert_eq!(view.propose(&wish, Meant::New), Ok(()));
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
        assert_eq!(
            view.propose(&wish(daily(), name), Meant::New),
            Ok(()),
            "{name}"
        );
        assert_eq!(target(&view), found, "{name}");
    }
    let no = |view: &mut Automation, wish: &PlanWish| view.propose(wish, Meant::New).unwrap_err();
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
    assert_eq!(view.propose(&wish(daily(), "lamp"), Meant::New), Ok(()));
    assert_eq!(target(&view), output(20, "lamp"));
}

#[test]
fn what_opens_depends_on_how_it_is_connected() {
    let mut view = home();
    let opens = |opens| StartWish::Opening {
        name: "the window in the kitchen".into(),
        opens,
    };
    let start = |view: &mut Automation, is_open| {
        assert_eq!(
            view.propose(&wish(opens(is_open), "lamp"), Meant::New),
            Ok(())
        );
        let verb = if is_open { "opens" } else { "closes" };
        assert!(says(view, verb), "{verb}");
        let draft = view.net.draft.as_ref().unwrap();
        let Some(PlanStart::Contact { thing, on }) = draft.start.clone() else {
            panic!("{:?}", draft.start);
        };
        assert_eq!(thing, window(4, "Kitchen", None).id);
        draft_is_dropped(view);
        on
    };
    assert!(!start(&mut view, true), "off is open, as most of them are");
    assert!(start(&mut view, false));
    let mut group = group(
        "Windows",
        [Member::Thing(window(4, "Kitchen", None).id)],
        Some(Tells::AtOnce),
    );
    group.turned = vec![window(4, "Kitchen", None).id];
    tell(&mut view, 9, &group, Watched::Well);
    assert!(start(&mut view, true), "this one is the other way round");
    assert!(!start(&mut view, false));
    // Nothing that is measured or switched opens.
    let lamp = StartWish::Opening {
        name: "lamp".into(),
        opens: true,
    };
    let no = view.propose(&wish(lamp, "lamp"), Meant::New);
    assert_eq!(no, Err(NoPlan::Unfit("lamp".into())));
}

fn draft_is_dropped(view: &mut Automation) {
    draft(view, DraftStep::Cancel);
    assert!(view.net.draft.is_none());
}

#[test]
fn a_part_of_a_name_is_asked_about_and_never_guessed() {
    let mut view = home();
    let contact = |owner, name: &str| {
        let mut one = window(owner, "Hall", Some(true));
        one.id.name = name.into();
        AutomationEvent::Thing(one)
    };
    let opens = |name: &str| StartWish::Opening {
        name: name.into(),
        opens: true,
    };
    let found = |view: &mut Automation, name: &str| {
        let done = view.propose(&wish(opens(name), "lamp"), Meant::New);
        done.map(|()| {
            let draft = view.net.draft.as_ref().unwrap();
            let Some(PlanStart::Contact { thing, .. }) = draft.start.clone() else {
                panic!("{:?}", draft.start);
            };
            draft_is_dropped(view);
            thing.name
        })
    };
    view.event(contact(20, "Doorbell"));
    view.event(contact(21, "Front door"));
    assert_eq!(found(&mut view, "door"), Ok("Front door".into()));
    assert_eq!(found(&mut view, "doorb"), Ok("Doorbell".into()));
    view.event(contact(22, "Türklingel"));
    assert_eq!(found(&mut view, "Tür"), Ok("Türklingel".into()));
    view.event(contact(23, "Haustür"));
    assert_eq!(found(&mut view, "Tür"), Err(NoPlan::Several("Tür".into())));
    assert_eq!(found(&mut view, "Haustür"), Ok("Haustür".into()));
    assert_eq!(found(&mut view, "do"), Err(NoPlan::Unknown("do".into())));
}

#[test]
fn a_value_needs_the_unit_that_was_said() {
    let mut view = home();
    let above = |unit| StartWish::Value {
        name: "office".into(),
        side: Side::Above,
        at: 60_000,
        unit,
    };
    let propose = |view: &mut Automation, unit| {
        let done = view.propose(&wish(above(unit), "lamp"), Meant::New);
        done.map(|()| draft_is_dropped(view))
    };
    assert_eq!(propose(&mut view, ""), Ok(()));
    let no = Err(NoPlan::Unfit("office".into()));
    assert_eq!(propose(&mut view, "%"), no, "it is a thermometer");
    let mut damp = sensor(7, "humidity", 48_000);
    damp.room = Some("Office".into());
    view.event(AutomationEvent::Sensor(damp));
    assert_eq!(propose(&mut view, "%"), Ok(()));
    assert_eq!(propose(&mut view, "°C"), Ok(()));
    assert_eq!(
        propose(&mut view, ""),
        Err(NoPlan::Several("office".into()))
    );
}

#[test]
fn a_proposal_is_where_its_lamp_is() {
    let mut view = home();
    let mut lost = output(20, "string", "", Some(false));
    lost.room = None;
    view.event(AutomationEvent::Thing(lost));
    let place = |view: &mut Automation| {
        view.refresh_net();
        let model = &view.net.model;
        let mut drafts = model.paths.iter();
        let draft = drafts.find(|path| path.source == Source::Draft).unwrap();
        model.places[draft.place].name.clone()
    };
    assert_eq!(view.propose(&wish(daily(), "string"), Meant::New), Ok(()));
    assert_eq!(place(&mut view), "Without a room");
    draft_is_dropped(&mut view);
    assert_eq!(view.propose(&wish(daily(), "lamp"), Meant::New), Ok(()));
    assert_eq!(place(&mut view), "Kitchen");
    draft_is_dropped(&mut view);
    act(&mut view, Step::New);
    assert_eq!(place(&mut view), "...", "nothing is chosen yet");
}

#[test]
fn a_value_can_start_something() {
    let mut view = home();
    let start = |name: &str| StartWish::Value {
        name: name.into(),
        side: Side::Above,
        at: 25_000,
        unit: "°C",
    };
    for name in [
        "temperature",
        "temperature of Board 6",
        "temperature (Office)",
    ] {
        assert_eq!(
            view.propose(&wish(start(name), "lamp"), Meant::New),
            Ok(()),
            "{name}"
        );
        assert!(says(&mut view, "rises above") && says(&mut view, "25 °C"));
    }
    let unfit = view.propose(&wish(start("button"), "lamp"), Meant::New);
    assert_eq!(unfit, Err(NoPlan::Unfit("button".into())));
}

#[test]
fn only_the_plan_that_was_meant_is_changed() {
    let mut view = home();
    // The person has selected something else by now.
    node(&mut view, &Key::Output(lamp().id));
    assert_eq!(view.selected_plan(), Some(2));
    assert_eq!(
        view.propose(&wish(daily(), "lights"), Meant::Plan(1)),
        Ok(())
    );
    draft(&mut view, DraftStep::Save);
    assert_eq!(sent(&mut view).1, Some(1));
    // And nothing changes while that is saved.
    let other = view.propose(&wish(daily(), "lamp"), Meant::New);
    assert_eq!(other, Err(NoPlan::Saving));

    let mut view = home();
    view.event(AutomationEvent::PlanGone(1));
    let gone = view.propose(&wish(daily(), "lights"), Meant::Plan(1));
    assert_eq!(gone, Err(NoPlan::Gone));
    assert!(!view.propose_to_remove(1) && view.propose_to_remove(2));
    assert!(says(&mut view, "Remove this automation?"));
    assert_eq!(view.take_effects(), []);
    view.event(AutomationEvent::PlanGone(2));
    assert!(!says(&mut view, "Remove this automation?"));
    view.event(AutomationEvent::Devices(DevicesState::Passive));
    assert_eq!(
        view.propose(&wish(daily(), "lamp"), Meant::New),
        Err(NoPlan::Elsewhere(None))
    );
    view.set_runs(Runs::Elsewhere {
        on: "Kitchen".into(),
        back: Return::Now,
    });
    assert_eq!(
        view.propose(&wish(daily(), "lamp"), Meant::New),
        Err(NoPlan::Elsewhere(Some("Kitchen".into())))
    );
    view.set_runs(Runs::Here);
    view.event(AutomationEvent::Devices(DevicesState::Missing));
    assert_eq!(
        view.propose(&wish(daily(), "lamp"), Meant::New),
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

/// The answer of a model can come while somebody presses a key for something else.
#[test]
fn no_key_saves_a_proposal_by_accident() {
    let mut view = home();
    press(&mut view, keys::TAB);
    assert!(view.focus.is_some());
    assert_eq!(view.propose(&wish(daily(), "lamp"), Meant::New), Ok(()));
    view.view(&mut Fonts::new(), SIZE);
    for key in [keys::ENTER, keys::SPACE, keys::ENTER] {
        assert_eq!(press(&mut view, key), None);
    }
    assert_eq!(view.take_effects(), []);
    press(&mut view, keys::TAB);
    assert_eq!(view.focus, Some(Action::Net(Step::Draft(DraftStep::Save))));
    act(&mut view, Step::Draft(DraftStep::Save));
    sent(&mut view);

    let mut view = home();
    node(&mut view, &Key::Output(lamp().id));
    act(&mut view, Step::AskToRemove(true));
    view.focus = Some(Action::Net(Step::Remove));
    assert!(view.propose_to_remove(1));
    view.view(&mut Fonts::new(), SIZE);
    assert_eq!(press(&mut view, keys::ENTER), None);
    press(&mut view, keys::TAB);
    assert_eq!(
        view.focus,
        Some(Action::Net(Step::AskToRemove(false))),
        "it leads to the answer that keeps it"
    );
}

#[test]
fn a_single_time_is_the_next_one_that_fits() {
    // Friday, 1 January 2027, 22:30:20 on the wall.
    const FRIDAY: u32 = 20_819;
    let wall = (u64::from(FRIDAY) * 86_400 + 1350 * 60 + 20) * 1000;
    let mut view = home();
    let soon = wish(StartWish::Soon(10), "lamp");
    assert_eq!(view.propose(&soon, Meant::New), Err(NoPlan::NoTime));
    view.set_clock(Some(wall));
    let once = |minute, day| StartWish::Once { minute, day };
    for (start, day, minute) in [
        // Never less than the person said.
        (StartWish::Soon(10), 0, 1361),
        (StartWish::Soon(120), 1, 31),
        (once(1380, OneDay::Ahead(0)), 0, 1380),
        (once(420, OneDay::Ahead(1)), 1, 420),
        (once(420, OneDay::Next(0)), 3, 420),
        (once(1380, OneDay::Next(4)), 0, 1380),
        (once(420, OneDay::Next(4)), 7, 420),
    ] {
        assert_eq!(
            view.propose(&wish(start.clone(), "lamp"), Meant::New),
            Ok(())
        );
        let day = FRIDAY + day;
        let expected = Some(PlanStart::Once { day, minute });
        assert_eq!(
            view.net.draft.as_ref().unwrap().start,
            expected,
            "{start:?}"
        );
    }
    let mut view = home();
    view.set_clock(Some(wall));
    let over = wish(once(1350, OneDay::Ahead(0)), "lamp");
    assert_eq!(view.propose(&over, Meant::New), Err(NoPlan::Over));
}

#[test]
fn sunset_needs_a_place_and_a_single_one_becomes_its_time() {
    // Friday, 1 January 2027, 12:30 on the wall.
    const FRIDAY: u32 = 20_819;
    let sunset = StartWish::Sun {
        sets: true,
        after: -30,
        days: EVERY_DAY,
    };
    let mut view = home();
    view.set_clock(Some((u64::from(FRIDAY) * 1440 + 750) * 60_000));
    let propose = |view: &mut Automation, start: &StartWish| {
        view.propose(&wish(start.clone(), "lamp"), Meant::New)
            .map(|()| view.net.draft.as_ref().unwrap().start.clone().unwrap())
    };
    let once = |sets, day| StartWish::SunOnce {
        sets,
        after: 0,
        day,
    };
    let today = once(true, OneDay::Ahead(0));
    // UTC is a time, but no place.
    for zone in [None, Some("UTC")] {
        if let Some(zone) = zone {
            view.set_zone(zone);
        }
        for start in [&sunset, &today] {
            assert_eq!(propose(&mut view, start), Err(NoPlan::NoPlace));
        }
    }
    view.set_zone("Europe/Berlin");
    let expected = PlanStart::Sun {
        sets: true,
        after: -30,
        days: EVERY_DAY,
    };
    assert_eq!(propose(&mut view, &sunset), Ok(expected));
    assert!(says(&mut view, "30 minutes before sunset"));
    let at = |day, minute| Ok(PlanStart::Once { day, minute });
    assert_eq!(propose(&mut view, &today), at(FRIDAY, 963));
    let sunrise = once(false, OneDay::Ahead(0));
    assert_eq!(propose(&mut view, &sunrise), Err(NoPlan::Over));
    for (day, ahead) in [(OneDay::Next(4), 0), (OneDay::Next(0), 3)] {
        let found = propose(&mut view, &once(true, day));
        assert!(
            matches!(found, Ok(PlanStart::Once { day, .. }) if day == FRIDAY + ahead),
            "{found:?}"
        );
    }
}

/// "Ten minutes later" is about what the person sees.
#[test]
fn a_sentence_changes_the_proposal_that_is_open() {
    let later = |minute| StartWish::At {
        minute,
        days: EVERY_DAY,
    };
    let mut view = home();
    assert_eq!(view.meant(), None);
    assert_eq!(view.propose(&wish(daily(), "lamp"), Meant::New), Ok(()));
    assert_eq!(view.meant(), Some(Meant::Draft));
    let changed = view.propose(&wish(later(70), "lamp"), Meant::Draft);
    assert_eq!(changed, Ok(()));
    // Nobody has done anything with it by hand, so another one can take its place.
    assert_eq!(view.propose(&wish(later(80), "lights"), Meant::New), Ok(()));
    draft(&mut view, DraftStep::Save);
    let (_, number, plan) = sent(&mut view);
    assert_eq!(
        (number, plan),
        (None, super::plan(at(80), lights().id, PlanDoes::TurnsOn))
    );

    let mut view = home();
    node(&mut view, &Key::Output(lights().id));
    assert_eq!(view.meant(), Some(Meant::Plan(1)));
    act(&mut view, Step::Change);
    draft(&mut view, DraftStep::Turn(Dial::Hour, true));
    let new = view.propose(&wish(daily(), "lamp"), Meant::New);
    assert_eq!(new, Err(NoPlan::Unsaved), "the change would be lost");
    let same = view.propose(&wish(later(70), "lights"), Meant::Draft);
    assert_eq!(same, Ok(()));
    let new = view.propose(&wish(daily(), "lamp"), Meant::New);
    assert_eq!(new, Err(NoPlan::Unsaved), "it still belongs to a saved one");
    draft(&mut view, DraftStep::Save);
    let (_, number, plan) = sent(&mut view);
    assert_eq!((number, plan.start), (Some(1), at(70)));

    let mut view = home();
    let gone = view.propose(&wish(daily(), "lamp"), Meant::Draft);
    assert_eq!(gone, Err(NoPlan::Gone));
}

#[test]
fn a_room_from_an_earlier_visit_decides_nothing() {
    let mut view = home();
    let other = output(20, "lamp", "Bath", Some(false));
    view.event(AutomationEvent::Thing(other));
    node(&mut view, &Key::Room("bath".into()));
    view.look_away();
    assert_eq!(
        view.propose(&wish(daily(), "lamp"), Meant::New),
        Err(NoPlan::Several("lamp".into()))
    );
}
