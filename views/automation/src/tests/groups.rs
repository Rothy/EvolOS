//! Groups: what they say, how a person makes and changes one, and what cannot go wrong.

mod alerts;
mod choice;
mod net;
mod random;
mod switch;

use evolos_protocol::{Group, KnownGroup, Member, Parts, Sensor, Tells, Watched, in_parts};

use super::{cards::sensor, *};
use crate::groups::{GroupStep, Pick};

const NOW: Duration = Duration::from_secs(20_000);

fn from(owner: u8, name: &str) -> ThingId {
    ThingId {
        owner: [owner; 16],
        name: name.into(),
    }
}

pub(crate) fn output(owner: u8, name: &str, room: &str, on: Option<bool>) -> Thing {
    Thing {
        id: from(owner, name),
        from: format!("Board {owner}"),
        ..thing(name, Some(room), on)
    }
}

/// On is closed, as with a magnet at a window.
pub(crate) fn window(owner: u8, room: &str, on: Option<bool>) -> Thing {
    Thing {
        kind: ThingKind::Contact,
        may_switch: false,
        ..output(owner, "window", room, on)
    }
}

/// Nobody knows by its name what it is.
fn contact(owner: u8, room: &str, on: Option<bool>) -> Thing {
    let mut one = window(owner, room, on);
    one.id.name = "in1".into();
    one
}

pub(crate) fn group(
    name: &str,
    members: impl IntoIterator<Item = Member>,
    tells: Option<Tells>,
) -> Group {
    let mut members: Vec<Member> = members.into_iter().collect();
    members.sort();
    Group {
        name: name.into(),
        members,
        tells,
        turned: Vec::new(),
    }
}

pub(crate) fn tell(view: &mut Automation, number: u32, group: &Group, watched: Watched) {
    let known = KnownGroup {
        number,
        group: group.clone(),
        watched,
    };
    for (data, last) in in_parts(&known) {
        view.event(AutomationEvent::Group { data, last });
    }
}

pub(crate) fn members<'a>(things: impl IntoIterator<Item = &'a Thing>) -> Vec<Member> {
    let ids = things.into_iter().map(|one| one.id.clone());
    ids.map(Member::Thing).collect()
}

/// A home with these things, all of them in group 7.
pub(crate) fn home(things: &[Thing], tells: Option<Tells>, watched: Watched) -> Automation {
    let mut view = with(things.iter().cloned());
    view.tick(NOW);
    let group = group("Windows, Downstairs", members(things), tells);
    tell(&mut view, 7, &group, watched);
    view
}

fn steps(view: &mut Automation) -> Vec<GroupStep> {
    view.view(&mut Fonts::new(), SIZE);
    let steps = view.stops.iter().filter_map(|stop| match stop.action {
        Action::Group(step) => Some(step),
        _ => None,
    });
    steps.collect()
}

pub(crate) fn step(view: &mut Automation, step: GroupStep) {
    view.act(Action::Group(step));
}

/// The only group that is on its way to be saved.
fn sent(view: &mut Automation) -> (u32, Option<u32>, Group) {
    let mut parts = Parts::default();
    let mut found = None;
    for effect in view.take_effects() {
        let AutomationRequest::SaveGroup {
            id,
            number,
            data,
            last,
        } = effect
        else {
            panic!("{effect:?}");
        };
        assert!(found.is_none(), "one group");
        found = parts
            .add::<Group>(&data, last)
            .map(|group| (id, number, group.unwrap()));
    }
    found.expect("a group")
}

fn number(view: &Automation, id: &ThingId) -> u32 {
    view.things.number_of(id).unwrap()
}

#[test]
fn a_group_says_in_one_sentence_how_it_goes() {
    let rooms = ["Kitchen", "Bath", "Cellar", "Hall", "Office", "Attic"];
    let all = |open: &[usize]| -> Vec<Thing> {
        let rooms = (0..).zip(rooms);
        let windows = rooms.map(|(at, room)| window(at as u8, room, Some(!open.contains(&at))));
        windows.collect()
    };
    for (open, text) in [
        (&[][..], "All 6 are closed."),
        (&[1], "1 of 6 is open: Bath."),
        (&[0, 1], "2 of 6 are open: Bath, Kitchen."),
        (
            &[0, 1, 2, 3, 4],
            "5 of 6 are open: Bath, Cellar, Hall and 2 more.",
        ),
        (&[0, 1, 2, 3, 4, 5], "All 6 are open."),
    ] {
        let mut view = home(&all(open), Some(Tells::AtOnce), Watched::Well);
        assert!(says(&mut view, text), "{text}");
    }
    // Nobody said yet that these are windows, or that they are not.
    for tells in [None, Some(Tells::Never)] {
        let mut contacts = all(&[0]);
        for one in &mut contacts {
            one.id.name = "in1".into();
        }
        let mut view = home(&contacts, tells, Watched::Well);
        assert!(says(
            &mut view,
            "5 of 6 contacts are on: Attic, Bath, Cellar and 2 more."
        ));
        assert!(!says(&mut view, "open: ") && !says(&mut view, "are closed"));
    }
    let mut view = home(&all(&[])[..1], Some(Tells::AtOnce), Watched::Well);
    assert!(says(&mut view, "It is closed."));
}

#[test]
fn outputs_and_values_have_a_sentence_too() {
    let lamps = [Some(true), Some(false), Some(true), Some(true), Some(false)];
    let lamps = (1..)
        .zip(lamps)
        .map(|(at, on)| output(at, "lamp", "Hall", on));
    let lamps: Vec<Thing> = lamps.collect();
    let mut view = home(&lamps, None, Watched::Well);
    assert!(says(&mut view, "3 of 5 are on."));
    assert!(
        !says(&mut view, "When should EvolOS tell you?"),
        "no contacts"
    );

    let mut all = lamps.clone();
    all.push(window(9, "Hall", Some(true)));
    let mut view = home(&all, Some(Tells::AtOnce), Watched::Well);
    assert!(says(&mut view, "It is closed. 3 of 5 outputs are on."));

    let mut view = with([]);
    let values = [(1, 18_000), (2, 21_449), (3, 20_000)];
    for (owner, value) in values {
        view.event(AutomationEvent::Sensor(sensor(owner, "temperature", value)));
    }
    view.event(AutomationEvent::Sensor(sensor(1, "humidity", 40_000)));
    let ids = values.map(|(owner, _)| Member::Thing(from(owner, "5F:temperature")));
    tell(&mut view, 1, &group("Warm", ids, None), Watched::Well);
    assert!(says(&mut view, "Measured: 18 to 21.4 °C."));
    let device = [Member::Device([1; 16])];
    tell(&mut view, 1, &group("Board", device, None), Watched::Well);
    assert!(says(
        &mut view,
        "Measured: temperature 18 °C, humidity 40 %."
    ));
}

#[test]
fn what_is_not_known_is_never_called_closed() {
    let away = Thing {
        is_reached: false,
        ..window(2, "Bath", Some(true))
    };
    let old = Thing {
        measured: Some(NOW - Duration::from_secs(31 * 60)),
        ..window(3, "Cellar", Some(true))
    };
    let all = [
        window(1, "Kitchen", Some(true)),
        away,
        old,
        window(4, "Hall", None),
    ];
    let mut view = home(&all, Some(Tells::AtOnce), Watched::Well);
    let gone = Member::Thing(from(9, "window"));
    let mut group = group("Windows", members(&all), Some(Tells::AtOnce));
    group.members.push(gone);
    tell(&mut view, 7, &group, Watched::Well);
    assert!(says(&mut view, "1 of 4 is closed."));
    assert!(says(&mut view, "1 is not reached: Bath."));
    assert!(says(&mut view, "2 have no measurement now: Cellar, Hall."));
    assert!(says(&mut view, "1 is missing."));
    // Those that are left are not all.
    for (count, text) in [
        (1, "The one that is there is closed."),
        (2, "The 2 that are there are closed."),
    ] {
        let all = [
            window(1, "Kitchen", Some(true)),
            window(2, "Bath", Some(true)),
        ];
        let mut view = home(&all[..count], Some(Tells::AtOnce), Watched::Well);
        let mut group = group.clone();
        group.members = members(&all[..count]);
        group.members.push(Member::Thing(from(9, "window")));
        tell(&mut view, 7, &group, Watched::Gone);
        assert!(says(&mut view, text), "{text}");
    }
    // Without any news, there is no sentence that sounds well.
    let mut view = home(&all[1..2], Some(Tells::AtOnce), Watched::Well);
    assert!(!says(&mut view, "closed.") && says(&mut view, "1 is not reached: Bath."));
    let silent = Sensor {
        watched: Watched::Silent { since: NOW },
        ..sensor(1, "temperature", 21_000)
    };
    let mut view = with([]);
    let id = Member::Thing(silent.id.clone());
    view.event(AutomationEvent::Sensor(silent));
    tell(
        &mut view,
        7,
        &self::group("Warm", [id], None),
        Watched::Well,
    );
    assert!(says(
        &mut view,
        "1 sends no new values: temperature of Board 1."
    ));
}

#[test]
fn things_with_the_same_room_are_told_apart() {
    let mut left = window(1, "Kitchen", Some(false));
    left.id.name = "left window".into();
    let right = window(1, "Kitchen", Some(false));
    let other = window(2, "Kitchen", Some(false));
    let all = [left, right, other, window(3, "Bath", Some(false))];
    let mut view = home(&all[..], Some(Tells::AtOnce), Watched::Well);
    assert!(says(&mut view, "All 4 are open."));
    let known = view.groups.get(7).unwrap().group.clone();
    let names = view.how(&known).names_of_open();
    assert_eq!(names, "Bath, left window, window of Board 1 and 1 more");
}

#[test]
fn one_question_and_then_the_contacts_are_shown() {
    let all = [
        window(1, "Kitchen", Some(true)),
        window(2, "Bath", Some(true)),
    ];
    let mut view = home(&all, None, Watched::Well);
    assert!(says(&mut view, "When should EvolOS tell you?"));
    let tells = |view: &mut Automation| {
        let steps = steps(view).into_iter();
        let tells = steps.filter(|one| matches!(one, GroupStep::Tell(..)));
        tells.collect::<Vec<_>>()
    };
    let answers = tells(&mut view);
    let wanted = [Tells::AfterAWhile, Tells::AtOnce, Tells::Never];
    assert_eq!(answers, wanted.map(|one| GroupStep::Tell(7, one)));
    step(&mut view, answers[0]);
    let (id, number, group) = sent(&mut view);
    assert_eq!((number, group.tells), (Some(7), Some(Tells::AfterAWhile)));
    assert_eq!(group.members, members(&all));
    assert!(tells(&mut view).is_empty() && says(&mut view, "Saving") && view.is_waiting());
    step(&mut view, answers[2]);
    assert_eq!(view.take_effects(), [], "one answer after the other");

    view.event(AutomationEvent::NotChosen { id });
    assert!(says(&mut view, "EvolOS could not save this") && !view.is_waiting());
    step(&mut view, answers[0]);
    let (id, ..) = sent(&mut view);
    tell(&mut view, 7, &group, Watched::Well);
    view.event(AutomationEvent::Chosen { id });
    assert!(!says(&mut view, "could not save") && !says(&mut view, "When should"));
    assert!(says(
        &mut view,
        "EvolOS tells you once one is open for 15 minutes."
    ));
    assert!(
        says(&mut view, "It is the other way round"),
        "it shows them at once"
    );
    step(&mut view, answers[2]);
    assert_eq!(view.take_effects(), [], "a late click on the question");
}

#[test]
fn a_contact_can_be_turned_round() {
    let all = [
        window(1, "Kitchen", Some(true)),
        window(2, "Bath", Some(true)),
    ];
    let mut view = home(&all, Some(Tells::AtOnce), Watched::Well);
    step(&mut view, GroupStep::Show(7));
    let turns = |view: &mut Automation| {
        let steps = steps(view).into_iter();
        let turns = steps.filter(|one| matches!(one, GroupStep::Turn(..)));
        turns.collect::<Vec<_>>()
    };
    let before = turns(&mut view);
    assert_eq!(before.len(), 2);
    let kitchen = GroupStep::Turn(7, number(&view, &all[0].id));
    assert!(before.contains(&kitchen));
    step(&mut view, kitchen);
    let (id, _, group) = sent(&mut view);
    assert_eq!(group.turned, [all[0].id.clone()]);
    assert!(turns(&mut view).is_empty(), "one after the other");
    tell(&mut view, 7, &group, Watched::Well);
    view.event(AutomationEvent::Chosen { id });
    assert!(says(&mut view, "1 of 2 is open: Kitchen."));
    step(&mut view, kitchen);
    assert_eq!(sent(&mut view).2.turned, [], "and back");

    // EvolOS does not know that these are windows, so nothing is wrong either.
    let all = [
        contact(1, "Kitchen", Some(true)),
        contact(2, "Bath", Some(true)),
    ];
    let mut view = home(&all, Some(Tells::Never), Watched::Well);
    step(&mut view, GroupStep::Show(7));
    assert!(turns(&mut view).is_empty());
    step(&mut view, kitchen);
    assert_eq!(view.take_effects(), []);
}

#[test]
fn an_answer_that_never_comes_is_not_saved() {
    let all = [window(1, "Kitchen", Some(true))];
    let mut view = home(&all, None, Watched::Well);
    step(&mut view, GroupStep::Tell(7, Tells::AtOnce));
    view.take_effects();
    view.tick(NOW + Duration::from_secs(89));
    assert!(view.is_waiting());
    view.tick(NOW + Duration::from_secs(90));
    assert!(!view.is_waiting() && says(&mut view, "EvolOS could not save this"));
    // It was saved after all.
    let group = group("Windows", members(&all), Some(Tells::AtOnce));
    tell(&mut view, 7, &group, Watched::Well);
    assert!(!says(&mut view, "EvolOS could not save this"));
}

#[test]
fn nothing_is_promised_that_is_not_kept() {
    let all = [window(1, "Kitchen", Some(true))];
    let since = NOW - Duration::from_secs(40 * 60);
    for (watched, is_kept, text) in [
        (Watched::Well, true, "All"),
        (
            Watched::Alert { since },
            true,
            "One has been open for 40 minutes.",
        ),
        (
            Watched::Silent { since },
            false,
            "nobody knows whether it is open",
        ),
        (Watched::Away { since }, false, "it cannot watch this"),
        (Watched::Gone, false, "does not exist any more"),
    ] {
        let mut view = home(&all, Some(Tells::AtOnce), watched);
        let promises = says(&mut view, "EvolOS tells you as soon as one is open");
        assert_eq!(promises, is_kept, "{watched:?}");
        assert!(text == "All" || says(&mut view, text), "{text}");
    }
}

#[test]
fn a_copy_shows_the_groups_and_changes_nothing() {
    let all = [window(1, "Kitchen", None), output(2, "lamp", "Hall", None)];
    let mut view = home(&all, None, Watched::Well);
    assert!(says(&mut view, "New group") && says(&mut view, "Change"));
    view.event(AutomationEvent::Devices(DevicesState::Passive));
    assert!(says(&mut view, "Windows, Downstairs") && says(&mut view, "With the active manager"));
    assert!(!says(&mut view, "New group") && !says(&mut view, "When should"));
    assert_eq!(steps(&mut view), [GroupStep::Show(7)]);
    for one in [
        GroupStep::New,
        GroupStep::Change(7),
        GroupStep::Tell(7, Tells::AtOnce),
    ] {
        step(&mut view, one);
    }
    assert!(view.take_effects().is_empty() && view.groups.choice.is_none());
    // Before everything is told, nothing is called missing.
    view.event(AutomationEvent::Devices(DevicesState::Missing));
    assert!(says(
        &mut view,
        "EvolOS does not know yet how it goes here."
    ));
}

#[test]
fn nonsense_from_a_cell_is_dropped() {
    let one = window(1, "Kitchen", Some(true));
    let mut view = home(std::slice::from_ref(&one), None, Watched::Well);
    let good = members([&one]);
    let bad = [
        group("", good.clone(), None),
        group("\n\t", good.clone(), None),
        group(&"x".repeat(65), good.clone(), None),
        group(
            "Many",
            (0..=300u32).map(|at| Member::Thing(id(&at.to_string()))),
            None,
        ),
    ];
    for bad in bad {
        tell(&mut view, 8, &bad, Watched::Well);
        assert_eq!(view.groups.len(), 1);
    }
    assert!(says(
        &mut view,
        "There are more groups than this list can show"
    ));
    view.event(AutomationEvent::Group {
        data: vec![0xFF; 40],
        last: true,
    });
    for _ in 0..100 {
        let data = vec![1; 1024];
        view.event(AutomationEvent::Group { data, last: false });
    }
    assert!(says(&mut view, "Windows, Downstairs"));
    view.connected();
    view.event(AutomationEvent::Devices(DevicesState::Active));
    view.event(AutomationEvent::Thing(one.clone()));
    for number in 0..60 {
        let name = format!("a\u{7}bc {number}");
        tell(
            &mut view,
            number,
            &group(&name, good.clone(), None),
            Watched::Well,
        );
    }
    assert_eq!(view.groups.len(), 50);
    assert_eq!(view.groups.get(3).unwrap().group.name, "abc 3");
    // 300 members in all groups together.
    view.connected();
    let all = |count: usize| (0..count).map(|at| Member::Device([at as u8; 16]));
    let twice = all(100).chain(all(100));
    let twice = Group {
        members: twice.collect(),
        ..group("Twice", [], None)
    };
    for number in 0..4 {
        tell(&mut view, number, &twice, Watched::Well);
    }
    assert_eq!(view.groups.len(), 3);
}

#[test]
fn every_open_question_is_another_one() {
    let all = [
        window(1, "Kitchen", Some(true)),
        window(2, "Bath", Some(true)),
    ];
    let mut view = home(&all, None, Watched::Well);
    let mut keys = vec![None, view.question_key()];
    assert!(view.asks_by_itself(), "it also asks after a restart");
    // One that comes before it.
    let group = group("A", members(&all[..1]), None);
    tell(&mut view, 9, &group, Watched::Well);
    keys.push(view.question_key());
    step(&mut view, GroupStep::New);
    keys.push(view.question_key());
    assert!(!view.asks_by_itself(), "the person wanted it");
    step(&mut view, GroupStep::Pick(Pick::Thing(1)));
    assert_eq!(view.question_key(), keys[3], "the person did this");
    // The places in the list are others now.
    view.event(AutomationEvent::Thing(window(3, "Attic", Some(true))));
    keys.push(view.question_key());
    step(&mut view, GroupStep::Cancel);
    step(&mut view, GroupStep::Change(9));
    keys.push(view.question_key());
    step(&mut view, GroupStep::AskToRemove(true));
    keys.push(view.question_key());
    let different: BTreeSet<_> = keys.iter().collect();
    assert_eq!(different.len(), keys.len(), "{keys:?}");
    view.lost();
    assert_eq!(view.question_key(), None, "nobody sees a question");
}

#[test]
fn everything_about_a_group_fits_on_every_screen() {
    let away = Thing {
        is_reached: false,
        ..window(2, "Bath", Some(true))
    };
    let all = [
        window(1, "Kitchen", Some(false)),
        away,
        output(3, "lamp", "Hall", Some(true)),
        output(4, "lamp", "Bath", Some(false)),
    ];
    let mut view = home(&all, Some(Tells::AfterAWhile), Watched::Well);
    step(&mut view, GroupStep::Show(7));
    let mut fonts = Fonts::new();
    for width in [320, 400, 640, 940, 960, 1366] {
        view.view(&mut fonts, (width, 4000));
        for stop in &view.stops {
            let area = stop.area;
            assert!(area.x >= 0 && area.right() <= width, "{width}: {stop:?}");
        }
        for (at, one) in view.stops.iter().enumerate() {
            let overlaps = |other: &evolos_elements::flow::Stop<Action>| {
                !one.area.intersection(other.area).is_empty()
            };
            let other = view.stops[at + 1..].iter().find(|other| overlaps(other));
            assert_eq!(other, None, "{width}: {one:?}");
        }
    }
}

/// Nobody understands "4 of 6 contacts are on" for a window.
#[test]
fn a_name_can_say_that_it_is_a_window() {
    let mut door = window(2, "Bath", Some(false));
    door.id.name = "door".into();
    let all = [window(1, "Kitchen", Some(true)), door];
    for tells in [None, Some(Tells::Never)] {
        let mut view = home(&all, tells, Watched::Well);
        assert!(says(&mut view, "1 of 2 is open: Bath."));
        assert_eq!(
            says(&mut view, "When should EvolOS tell you?"),
            tells.is_none()
        );
        assert!(
            !says(&mut view, "This is for windows and doors"),
            "known already"
        );
        step(&mut view, GroupStep::Show(7));
        assert!(says(&mut view, "It is the other way round"));
        let turned = number(&view, &all[0].id);
        step(&mut view, GroupStep::Turn(7, turned));
        let (_, _, group) = sent(&mut view);
        assert_eq!(
            (group.turned, group.tells),
            (vec![all[0].id.clone()], tells)
        );
    }
    // One of them can be anything.
    let mixed = [all[0].clone(), contact(3, "Hall", Some(true))];
    let mut view = home(&mixed, None, Watched::Well);
    assert!(says(&mut view, "All 2 contacts are on."));
    assert!(says(&mut view, "This is for windows and doors"));
}

#[test]
fn nobody_says_all_while_something_is_missing() {
    let (on, off) = (Some(true), Some(false));
    let lamp = |owner, state| output(owner, "lamp", &format!("Room {owner}"), state);
    let shut = |owner, state| window(owner, &format!("Room {owner}"), state);
    let some = |owner, state| contact(owner, &format!("Room {owner}"), state);
    for (things, text) in [
        (vec![lamp(1, off)], "The one that is there is off."),
        (
            vec![lamp(1, on), lamp(2, on)],
            "The 2 that are there are on.",
        ),
        (
            vec![lamp(1, off), lamp(2, off)],
            "The 2 that are there are off.",
        ),
        (vec![shut(1, on)], "The one that is there is closed."),
        (vec![shut(1, off)], "The one that is there is open."),
        (
            vec![shut(1, off), shut(2, off)],
            "The 2 that are there are open.",
        ),
        (vec![some(1, on)], "The contact that is there is on."),
        (
            vec![some(1, off), some(2, off)],
            "The 2 contacts that are there are off.",
        ),
        (
            vec![some(1, on), some(2, on)],
            "The 2 contacts that are there are on.",
        ),
        (
            vec![shut(1, on), lamp(2, off)],
            "The one that is there is closed. The output that is there is off.",
        ),
        (
            vec![shut(1, on), lamp(2, on), lamp(3, on)],
            "The one that is there is closed. The 2 outputs that are there are on.",
        ),
    ] {
        let mut view = home(&things, None, Watched::Well);
        let all = members(&things).into_iter();
        let all = all.chain([Member::Thing(from(9, "lamp"))]);
        tell(&mut view, 7, &group("Mine", all, None), Watched::Well);
        let known = view.groups.get(7).unwrap().group.clone();
        assert_eq!(view.how(&known).sentence(), text);
        assert!(says(&mut view, "1 is missing."));
    }
}

/// The view is drawn while something is saved, and then there are no buttons.
#[test]
fn the_keyboard_keeps_its_place_at_a_group() {
    let all = [
        window(1, "Kitchen", Some(true)),
        window(2, "Bath", Some(true)),
    ];
    let mut view = home(&all, None, Watched::Well);
    let reach = |view: &mut Automation, wanted: GroupStep| {
        for _ in 0..60 {
            if view.focus == Some(Action::Group(wanted)) {
                return;
            }
            press(view, keys::TAB);
        }
        panic!("{wanted:?} is not reached");
    };
    let answer = GroupStep::Tell(7, Tells::AtOnce);
    reach(&mut view, answer);
    for is_saved in [false, true] {
        press(&mut view, keys::ENTER);
        let (id, _, group) = sent(&mut view);
        view.view(&mut Fonts::new(), SIZE);
        assert_eq!(view.focus, Some(Action::Group(answer)), "while it is saved");
        press(&mut view, keys::ENTER);
        assert_eq!(view.take_effects(), [], "it does nothing then");
        if is_saved {
            tell(&mut view, 7, &group, Watched::Well);
            view.event(AutomationEvent::Chosen { id });
        } else {
            view.event(AutomationEvent::NotChosen { id });
        }
        view.view(&mut Fonts::new(), SIZE);
    }
    let hide = Action::Group(GroupStep::Show(7));
    assert_eq!(view.focus, Some(hide), "the question is gone");
    assert_eq!(view.enter(), Some(hide), "and the first Enter works");

    let turn = GroupStep::Turn(7, number(&view, &all[1].id));
    reach(&mut view, turn);
    press(&mut view, keys::ENTER);
    let (id, _, group) = sent(&mut view);
    view.view(&mut Fonts::new(), SIZE);
    assert_eq!(view.focus, Some(Action::Group(turn)));
    tell(&mut view, 7, &group, Watched::Well);
    view.event(AutomationEvent::Chosen { id });
    view.view(&mut Fonts::new(), SIZE);
    assert_eq!(view.focus, Some(Action::Group(turn)));
    press(&mut view, keys::ENTER);
    assert_eq!(sent(&mut view).2.turned, [], "and back");
}
