use std::time::Duration;

use evolos_actions::Layout;
use evolos_device::{Function, Kind, PublicKey, Refusal, Right, Rights};
use evolos_elements::{font::Fonts, paint::Shape};
use evolos_protocol::{
    Contact, DeskState, DeviceInfo, DeviceKind, DeviceProblem, DevicesEvent, DevicesRequest,
    FunctionInfo, Harm, Introduction, IntroductionInfo, IntroductionState, Key, ManagerInfo,
    Offers, Said, Standing, UnitInfo, Update, Updates, keys,
};

use crate::{
    Action, Devices, Field,
    state::Question,
    tests::{SIZE, actions},
};

const BUTTON: PublicKey = PublicKey([1; 32]);
const LAMP: PublicKey = PublicKey([2; 32]);
const GONE: PublicKey = PublicKey([3; 32]);
/// So high that nothing scrolls.
const PAGE: (i32, i32) = (1366, 2400);

fn info(key: PublicKey, name: &str) -> DeviceInfo {
    DeviceInfo {
        key,
        kind: DeviceKind::Embedded,
        offers: Offers { functions: true },
        tags: vec![],
        name: name.into(),
        rights: Rights::ALL,
        is_connected: true,
        is_refused: false,
        address: None,
        last_contact: Some(Duration::ZERO),
        chip: "Fake".into(),
        firmware: "0.8.0".into(),
        functions: 0,
        standing: Standing::Unknown,
        updates: Updates::Manual,
        update: Update::Nothing,
    }
}

fn add(view: &mut Devices, info: DeviceInfo, functions: &[(&str, Kind, Harm)]) {
    let device = info.key;
    view.event(DevicesEvent::Device(info));
    for (index, &(name, kind, harm)) in functions.iter().enumerate() {
        let function = Function {
            name: name.try_into().unwrap(),
            pin: 4 + index as u8,
            kind,
        };
        let about = format!("about {name}");
        let (index, on) = (index as u8, None);
        view.event(DevicesEvent::Function {
            device,
            index,
            function: FunctionInfo {
                function,
                said: Said { about, harm },
                on,
            },
        });
    }
}

const OUTPUT: Kind = Kind::Output {
    active_low: false,
    safe: false,
};
const INPUT: Kind = Kind::Input {
    active_low: false,
    pull: evolos_device::Pull::Up,
};
const OUTPUTS: [(&str, Kind, Harm); 4] = [
    ("door", INPUT, Harm::Unknown),
    ("light", OUTPUT, Harm::Harmless),
    ("heater", OUTPUT, Harm::Possible),
    ("new", OUTPUT, Harm::Unknown),
];

/// The page of a device with a button, and another one with outputs.
fn two() -> Devices {
    let mut view = Devices::default();
    let own = [("button", INPUT, Harm::Unknown)];
    add(&mut view, info(BUTTON, "Hall"), &own);
    add(&mut view, info(LAMP, "Kitchen"), &OUTPUTS);
    view.act(Action::Open(BUTTON));
    view.take_effects();
    view
}

fn introduction(function: &str, name: &str) -> Introduction {
    Introduction {
        asks: BUTTON,
        name: name.into(),
        acts: LAMP,
        function: function.into(),
    }
}

fn told(view: &mut Devices, introduction: &Introduction, state: IntroductionState) {
    let introduction = introduction.clone();
    let info = IntroductionInfo {
        introduction,
        state,
    };
    view.event(DevicesEvent::Introduced(info));
}

fn text(view: &mut Devices, size: (i32, i32)) -> String {
    let items = view.view(&mut Fonts::new(), size);
    let texts = items.into_iter().filter_map(|item| match item.shape {
        Shape::Text { text, .. } => Some(text.to_string()),
        _ => None,
    });
    // A sentence can be on several lines.
    let all: Vec<String> = texts.collect();
    all.join(" ")
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
}

fn press(view: &mut Devices, usage: u8) -> Option<Action> {
    let mut fonts = Fonts::new();
    view.view(&mut fonts, SIZE);
    let key = Key {
        usage,
        ..Key::default()
    };
    let action = view.key(&mut fonts, key, Layout::Us);
    if let Some(action) = action {
        view.act(action);
    }
    action
}

fn introduce(view: &mut Devices) -> (u32, Introduction) {
    view.act(Action::Agree);
    let mut effects = view.take_effects();
    match (effects.pop(), effects.pop()) {
        (Some(DevicesRequest::Introduce { id, introduction }), None) => (id, introduction),
        other => panic!("{other:?}, {}", view.draft.problem),
    }
}

/// Opens the consent for an output of the other device.
fn choose(view: &mut Devices, place: usize) {
    view.act(Action::AskUse);
    view.act(Action::UseDevice(LAMP));
    view.act(Action::UseOutput(place));
}

#[test]
fn a_person_introduces_two_devices() {
    let mut view = two();
    choose(&mut view, 1);
    assert_eq!(view.focus, Some(Action::Cancel), "Enter alone does nothing");
    let shown = text(&mut view, SIZE);
    for part in [
        "Let Hall use light?",
        "switch light of Kitchen by itself, without asking anybody",
        "while EvolOS is off",
        "Nothing happens until Hall has a rule",
        "The output then stays as it is",
    ] {
        assert!(shown.contains(part), "{part} is missing in {shown}");
    }
    let (id, wanted) = introduce(&mut view);
    assert_eq!(wanted, introduction("light", "light"));
    view.act(Action::Agree);
    assert_eq!(view.take_effects(), [], "only once");
    assert!(!actions(&mut view, SIZE).contains(&Action::Agree));

    told(&mut view, &wanted, IntroductionState::Beginning);
    assert_eq!(view.question, Some(Question::Use), "it waits");
    told(&mut view, &wanted, IntroductionState::Known);
    assert!(view.event(DevicesEvent::Done { id }));
    assert_eq!(view.question, None);
    assert_eq!(view.introductions.len(), 1);
    let shown = text(&mut view, PAGE);
    assert!(shown.contains("Hall can use light of Kitchen."), "{shown}");
    assert!(shown.contains("It takes a rule on Hall"), "{shown}");
    view.act(Action::Open(LAMP));
    let shown = text(&mut view, PAGE);
    assert!(shown.contains("Hall can use light of Kitchen."), "{shown}");
}

/// Another computer can say in the meantime that it does harm.
#[test]
fn nobody_agrees_to_an_output_that_is_another_one_now() {
    let mut view = two();
    choose(&mut view, 1);
    assert!(actions(&mut view, SIZE).contains(&Action::Agree));
    let mut outputs = OUTPUTS;
    outputs[1].2 = Harm::Possible;
    add(&mut view, info(LAMP, "Kitchen"), &outputs);
    assert_eq!(view.question, Some(Question::Use), "the rest stays");
    assert!(!actions(&mut view, SIZE).contains(&Action::Agree));
    let reason = "Somebody changed this on another computer in the meantime.";
    assert!(text(&mut view, SIZE).contains(reason));
    view.act(Action::UseOutput(1));
    assert!(text(&mut view, SIZE).contains("You said that this can do harm"));
    introduce(&mut view);
}

#[test]
fn the_keyboard_is_enough() {
    let mut view = two();
    let tab_to = |view: &mut Devices, action| {
        for _ in 0..100 {
            if view.focus == Some(action) {
                return;
            }
            press(view, keys::TAB);
        }
        panic!("{action:?} was not reached");
    };
    for action in [
        Action::AskUse,
        Action::UseDevice(LAMP),
        Action::UseOutput(1),
        Action::Write(Field::Name),
    ] {
        tab_to(&mut view, action);
        press(&mut view, keys::ENTER);
    }
    assert_eq!(view.take_effects(), [], "Enter in the name allows nothing");
    assert_eq!(view.focus, Some(Action::Agree));
    press(&mut view, keys::ENTER);
    let effects = view.take_effects();
    let is_wish = matches!(effects[..], [DevicesRequest::Introduce { .. }]);
    assert!(is_wish, "{effects:?}");
    press(&mut view, keys::ESCAPE);
    assert_eq!((view.question, view.selected), (None, Some(BUTTON)));
}

#[test]
fn what_can_do_harm_is_said_before() {
    let mut texts = Vec::new();
    for (place, wanted) in [
        (1, None),
        (2, Some("You said that this can do harm")),
        (3, Some("Can this do harm?")),
    ] {
        let mut view = two();
        choose(&mut view, place);
        let shown = text(&mut view, SIZE);
        assert_eq!(shown.contains(" harm"), wanted.is_some(), "{shown}");
        assert!(wanted.is_none_or(|wanted| shown.contains(wanted)));
        texts.push(shown);
    }
    let mut view = two();
    view.act(Action::AskUse);
    view.act(Action::UseDevice(LAMP));
    view.act(Action::UseOutput(0));
    assert_eq!(view.draft.problem, "");
    assert!(
        !actions(&mut view, SIZE).contains(&Action::Agree),
        "an input"
    );
}

#[test]
fn a_name_has_to_be_free_on_the_device() {
    let mut view = two();
    let own = [("light", OUTPUT, Harm::Harmless)];
    add(&mut view, info(BUTTON, "Hall"), &own);
    choose(&mut view, 1);
    assert_eq!(view.draft.name.text(), "Kitchen light");
    for (name, problem) in [
        ("LIGHT", "has this name already"),
        ("  ", "Use up to 24"),
        ("a/b", "Use up to 24"),
    ] {
        view.draft.name.set(name);
        view.act(Action::Agree);
        assert!(view.draft.problem.contains(problem), "{name}");
        assert_eq!(view.take_effects(), []);
    }
    view.draft.name.set(" far light ");
    let (_, wanted) = introduce(&mut view);
    assert_eq!(wanted.name, "far light");
    view.act(Action::Cancel);

    // The name of another output that the device uses is taken, too.
    told(&mut view, &wanted, IntroductionState::Known);
    choose(&mut view, 2);
    view.draft.name.set("Far Light");
    view.act(Action::Agree);
    assert!(view.draft.problem.contains("has this name already"));
}

#[test]
fn long_names_still_get_a_suggestion() {
    let long = "a light with a long name";
    assert_eq!(long.len(), 24);
    let mut view = two();
    add(
        &mut view,
        info(BUTTON, "Hall"),
        &[(long, OUTPUT, Harm::Harmless)],
    );
    add(
        &mut view,
        info(LAMP, "Kitchen"),
        &[(long, OUTPUT, Harm::Harmless)],
    );
    choose(&mut view, 0);
    assert_eq!(view.draft.name.text(), "a light with a long na 2");
    let (_, wanted) = introduce(&mut view);
    assert_eq!(wanted.function, long);
}

/// A sentence names only the device, so there must be no doubt what it uses.
#[test]
fn a_sentence_ends_or_repairs_only_what_is_clear() {
    let mut view = two();
    let none = view.only_use(BUTTON, false).unwrap_err();
    assert!(none.contains("works with no other one"), "{none}");

    let light = introduction("light", "light");
    told(&mut view, &light, IntroductionState::Known);
    let number = view.only_use(BUTTON, false).unwrap();
    assert_eq!(view.only_use(LAMP, false), Ok(number), "from both sides");
    assert!(view.only_use(GONE, false).is_err());
    let whole = view.only_use(BUTTON, true).unwrap_err();
    assert!(whole.contains("is lost"), "{whole}");

    let heater = introduction("heater", "heater");
    told(&mut view, &heater, IntroductionState::Lost);
    let several = view.only_use(BUTTON, false).unwrap_err();
    assert!(several.contains("several others"), "{several}");
    let lost = view.only_use(BUTTON, true).unwrap();
    assert_ne!(lost, number);
    assert_eq!(view.introductions[&lost].introduction, heater);
}

/// Each reason has its own text, and nothing is offered that cannot work.
#[test]
fn the_page_says_why_it_is_not_possible() {
    let develop = Rights {
        develop: false,
        ..Rights::ALL
    };
    let version = || "0.9.0".into();
    type Change<'a> = &'a dyn Fn(&mut DeviceInfo);
    let changes: [(&str, Change); 6] = [
        ("Turn on \"Change the setup\" for", &|one| {
            one.rights = develop
        }),
        ("is not connected", &|one| one.is_connected = false),
        ("does not accept EvolOS any more", &|one| {
            (one.is_connected, one.is_refused) = (false, true);
        }),
        ("needs firmware 0.6.4 or newer", &|one| {
            one.firmware = "0.6.3".into();
        }),
        ("gets new firmware now", &|one| {
            let version = version();
            one.update = Update::Starting { version };
        }),
        // Not told: the version comes with the first contact.
        ("", &|one| one.firmware = String::new()),
    ];
    for (reason, change) in changes {
        let is_fine = reason.is_empty();
        let mut view = two();
        let mut hall = info(BUTTON, "Hall");
        change(&mut hall);
        add(&mut view, hall, &[]);
        assert_eq!(actions(&mut view, PAGE).contains(&Action::AskUse), is_fine);
        assert!(text(&mut view, PAGE).contains(reason), "{reason}");
        view.act(Action::AskUse);
        assert_eq!(view.question.is_some(), is_fine, "{reason}");

        // The same at the other device.
        let mut view = two();
        let mut kitchen = info(LAMP, "Kitchen");
        change(&mut kitchen);
        choose(&mut view, 1);
        add(&mut view, kitchen, &OUTPUTS);
        view.act(Action::Agree);
        assert_eq!(view.take_effects().len(), usize::from(is_fine));
        assert!(view.draft.problem.contains(reason), "{reason}");
        view.act(Action::Cancel);
        view.act(Action::AskUse);
        let can = actions(&mut view, SIZE).contains(&Action::UseDevice(LAMP));
        assert_eq!(can, is_fine, "{reason}");
        view.act(Action::UseDevice(LAMP));
        view.act(Action::UseOutput(1));
        assert_eq!(view.draft.name.text().is_empty(), !is_fine, "{reason}");
    }
}

#[test]
fn functions_have_to_be_accepted_first() {
    for key in [BUTTON, LAMP] {
        let mut view = two();
        view.event(DevicesEvent::Changed {
            device: key,
            functions: vec![Function {
                name: "other".try_into().unwrap(),
                pin: 3,
                kind: OUTPUT,
            }],
        });
        if key == BUTTON {
            assert!(text(&mut view, PAGE).contains("Look at the functions of Hall"));
        }
        view.act(Action::AskUse);
        assert!(!actions(&mut view, SIZE).contains(&Action::UseDevice(LAMP)));
    }
}

#[test]
fn a_device_has_room_for_only_a_few() {
    let mut view = two();
    let ending = IntroductionState::Ending {
        asks: false,
        acts: true,
    };
    for (index, state) in [
        IntroductionState::Known,
        IntroductionState::Lost,
        ending,
        IntroductionState::Known,
    ]
    .into_iter()
    .enumerate()
    {
        assert!(
            actions(&mut view, PAGE).contains(&Action::AskUse),
            "{index}"
        );
        let mut one = introduction(&format!("light {index}"), &format!("far {index}"));
        one.acts = PublicKey([20 + index as u8; 32]);
        add(
            &mut view,
            info(one.acts, &format!("Room {index}")),
            &OUTPUTS,
        );
        told(&mut view, &one, state);
    }
    assert!(!actions(&mut view, PAGE).contains(&Action::AskUse));
    assert!(text(&mut view, PAGE).contains("has no room for more"));

    // The other side: four times, by anybody.
    let mut view = two();
    for index in 0..4 {
        view.act(Action::AskUse);
        assert!(actions(&mut view, SIZE).contains(&Action::UseDevice(LAMP)));
        view.act(Action::Cancel);
        let mut one = introduction("light", "far");
        one.asks = PublicKey([20 + index; 32]);
        told(&mut view, &one, IntroductionState::Known);
    }
    view.act(Action::AskUse);
    assert!(!actions(&mut view, SIZE).contains(&Action::UseDevice(LAMP)));
}

#[test]
fn an_output_is_used_only_once() {
    let mut view = two();
    let wanted = introduction("light", "lamp");
    told(&mut view, &wanted, IntroductionState::Known);
    choose(&mut view, 1);
    assert!(text(&mut view, SIZE).contains("Hall can use this already"));
    let shown = actions(&mut view, SIZE);
    assert!(!shown.contains(&Action::UseOutput(1)) && shown.contains(&Action::UseOutput(2)));
    assert!(!shown.contains(&Action::Agree));
}

#[test]
fn the_device_with_the_problem_has_its_name() {
    let problems = [
        (DeviceProblem::Unreachable, "Kitchen is not connected"),
        (DeviceProblem::OldFirmware, "Kitchen needs firmware"),
        (
            DeviceProblem::Missing(Right::Develop),
            "Turn on \"Change the setup\" for Kitchen",
        ),
        (
            DeviceProblem::Refused(Refusal::TooManyPermits),
            "Kitchen can let others use its outputs 4 times",
        ),
        (DeviceProblem::Refused(Refusal::Key), "Kitchen refused this"),
    ];
    let mut view = two();
    choose(&mut view, 1);
    for (problem, wanted) in problems {
        let (id, _) = introduce(&mut view);
        assert!(view.event(DevicesEvent::NotIntroduced {
            id,
            device: Some(LAMP),
            problem,
        }));
        assert_eq!(view.question, Some(Question::Use), "to try it again");
        assert!(
            view.draft.problem.contains(wanted),
            "{}",
            view.draft.problem
        );
    }
    // Whoever has closed the dialog reads it on the page.
    let (id, _) = introduce(&mut view);
    view.act(Action::Cancel);
    let problem = DeviceProblem::Busy;
    let device = None;
    view.event(DevicesEvent::NotIntroduced {
        id,
        device,
        problem: problem.clone(),
    });
    let said = view.all[0].problem.clone().unwrap_or_default();
    assert!(said.contains("two other devices"), "{said}");
    let of_somebody_else = DevicesEvent::NotIntroduced {
        id: 5,
        device,
        problem,
    };
    assert!(!view.event(of_somebody_else));
}

#[test]
fn it_ends_only_after_a_question() {
    let mut view = two();
    let wanted = introduction("heater", "warm");
    told(&mut view, &wanted, IntroductionState::Known);
    for page in [BUTTON, LAMP] {
        view.act(Action::Open(page));
        assert!(actions(&mut view, PAGE).contains(&Action::EndUse(0)));
        view.act(Action::EndUse(0));
        assert_eq!(view.focus, Some(Action::Cancel));
        let shown = text(&mut view, SIZE);
        assert!(shown.contains("The output stays as it is then"), "{shown}");
        let own_rule = "stopped a rule on Kitchen for it, that rule rests until Kitchen starts";
        assert!(shown.contains(own_rule), "{shown}");
        view.act(Action::Cancel);
        assert_eq!(view.take_effects(), []);
    }
    view.act(Action::EndUse(0));
    view.act(Action::Agree);
    let effects = view.take_effects();
    let [DevicesRequest::EndIntroduction { id, introduction }] = &effects[..] else {
        panic!("{effects:?}");
    };
    assert_eq!((introduction, view.question), (&wanted, None));
    let ending = IntroductionState::Ending {
        asks: true,
        acts: false,
    };
    told(&mut view, &wanted, ending);
    assert!(view.event(DevicesEvent::Done { id: *id }));
    let shown = text(&mut view, PAGE);
    assert!(shown.contains("as soon as EvolOS reaches Hall."), "{shown}");
    assert!(!actions(&mut view, PAGE).contains(&Action::EndUse(0)));
    view.act(Action::EndUse(0));
    assert_eq!(view.question, None, "it ends already");
    view.event(DevicesEvent::IntroductionEnded(wanted));
    assert!(view.introductions.is_empty());
}

#[test]
fn what_was_lost_is_set_up_again_as_it_was() {
    let mut view = two();
    let wanted = introduction("light", "lamp");
    told(&mut view, &wanted, IntroductionState::Known);
    view.act(Action::RepairUse(0));
    assert_eq!(view.question, None, "nothing is lost");
    told(&mut view, &wanted, IntroductionState::Lost);
    for page in [BUTTON, LAMP] {
        view.act(Action::Open(page));
        assert!(actions(&mut view, PAGE).contains(&Action::RepairUse(0)));
        view.act(Action::RepairUse(0));
        assert_eq!(view.take_effects(), [], "only after a yes");
        let shown = actions(&mut view, SIZE);
        assert!(!shown.contains(&Action::Write(Field::Name)));
        assert!(!shown.contains(&Action::StepBack));
        let (id, again) = introduce(&mut view);
        assert_eq!(again, wanted);
        view.event(DevicesEvent::Done { id });
        assert_eq!(view.question, None);
    }
    view.act(Action::RepairUse(0));
    view.event(DevicesEvent::IntroductionEnded(wanted));
    assert_eq!(view.question, None, "there is nothing to set up again");
}

#[test]
fn a_removed_device_is_called_that() {
    let mut view = two();
    add(&mut view, info(GONE, "Garage"), &OUTPUTS);
    let mut used = introduction("light", "lamp");
    used.asks = GONE;
    let mut uses = introduction("heater", "warm");
    (uses.asks, uses.acts) = (LAMP, GONE);
    let nobody = Introduction {
        acts: BUTTON,
        ..used.clone()
    };
    for one in [&used, &uses, &nobody] {
        told(&mut view, one, IntroductionState::Known);
    }
    view.act(Action::Open(GONE));
    view.act(Action::Remove);
    let shown = text(&mut view, SIZE);
    assert!(shown.contains("every output stays as it is"), "{shown}");
    let (asks, acts) = (false, true);
    told(&mut view, &used, IntroductionState::Ending { asks, acts });
    view.event(DevicesEvent::Removed(GONE));
    view.act(Action::Open(LAMP));
    let shown = text(&mut view, PAGE);
    for part in [
        "A device that was removed may still use light of Kitchen.",
        "as soon as EvolOS reaches Kitchen.",
        "Kitchen may still use heater of a device that was removed.",
    ] {
        assert!(shown.contains(part), "{part} is missing in {shown}");
    }
    // Once both are gone, no page shows it any more.
    view.event(DevicesEvent::Removed(BUTTON));
    assert_eq!(view.introductions.len(), 2);
    view.act(Action::Remove);
    view.act(Action::Cancel);
    view.lost();
    assert!(view.introductions.is_empty());
}

#[test]
fn the_dialog_notices_that_a_device_was_removed() {
    let mut view = two();
    choose(&mut view, 1);
    view.event(DevicesEvent::Removed(LAMP));
    assert_eq!(view.question, Some(Question::Use));
    assert_eq!(view.draft.problem, "Kitchen was removed from the list.");
    assert!(text(&mut view, SIZE).contains("No other device has an output"));
    view.act(Action::Agree);
    assert_eq!(view.take_effects(), []);
    view.event(DevicesEvent::Removed(BUTTON));
    assert_eq!((view.question, view.selected), (None, None));

    // Without one of these, the question is the short one.
    let mut view = two();
    view.act(Action::Remove);
    assert!(!text(&mut view, SIZE).contains("every output"));
}

#[test]
fn while_nothing_can_be_changed_it_is_only_shown() {
    let mut view = two();
    let wanted = introduction("light", "lamp");
    told(&mut view, &wanted, IntroductionState::Lost);
    let manager = |number: u8| ManagerInfo {
        key: PublicKey([number; 32]),
        name: String::new(),
        is_active: number == 8,
        is_me: number == 9,
        contact: Contact::None,
        has_all: true,
        cannot_save: false,
        known: None,
        runs_automation: number == 8,
        can_run_automation: false,
    };
    view.event(DevicesEvent::Unit(Some(UnitInfo {
        name: "Home".into(),
        managers: [manager(8), manager(9)].into(),
    })));
    let all = [Action::AskUse, Action::RepairUse(0), Action::EndUse(0)];
    let unit = Action::AskUnit;
    for (desk, buttons) in [
        (DeskState::Here, &[Action::Back, Action::Close][..]),
        (DeskState::Away, &[Action::Back, unit, Action::Close]),
    ] {
        view.event(DevicesEvent::Desk(desk));
        assert!(text(&mut view, PAGE).contains("Hall calls it lamp."));
        assert_eq!(actions(&mut view, PAGE), buttons);
        for action in all {
            view.act(action);
            assert_eq!(view.question, None, "{action:?}");
        }
    }
    view.event(DevicesEvent::Desk(DeskState::Open));
    for action in all {
        assert!(actions(&mut view, PAGE).contains(&action), "{action:?}");
        view.act(action);
        assert!(view.question.is_some(), "{action:?}");
        view.act(Action::Cancel);
    }
}

/// With hundreds of devices, the search finds rooms and what is connected.
#[test]
fn one_of_many_devices_is_found() {
    let mut view = two();
    for index in 0..300_u16 {
        let mut key = [7; 32];
        key[..2].copy_from_slice(&index.to_le_bytes());
        let mut one = info(PublicKey(key), &format!("Room {index}"));
        one.is_connected = index % 2 == 0;
        // The others only measure.
        let kind = if index % 3 == 0 { OUTPUT } else { INPUT };
        let name = if index == 6 { "fountain" } else { "thing" };
        add(&mut view, one, &[(name, kind, Harm::Harmless)]);
    }
    view.act(Action::AskUse);
    assert_eq!(view.focus, Some(Action::Write(Field::Find)));
    let devices = |view: &mut Devices| {
        let shown = actions(view, SIZE).into_iter();
        let devices = shown.filter(|one| matches!(one, Action::UseDevice(_)));
        devices.collect::<Vec<_>>()
    };
    assert_eq!(devices(&mut view).len(), 1 + 50, "those that work now");
    assert_eq!(devices(&mut view)[0], Action::UseDevice(LAMP), "in order");
    for letter in "fount".chars() {
        view.write(&mut Fonts::new(), letter);
    }
    let found = devices(&mut view);
    assert_eq!(found.len(), 1);
    assert_eq!(press(&mut view, keys::ENTER), Some(found[0]));
    view.act(Action::StepBack);
    assert_eq!(view.focus, Some(found[0]), "back where it was");
    view.act(Action::Write(Field::Find));
    view.write(&mut Fonts::new(), 'x');
    assert_eq!(press(&mut view, keys::ENTER), None);
    assert!(text(&mut view, SIZE).contains("Nothing fits"));
}

#[test]
fn everything_can_be_used_on_every_screen() {
    for size in [(1920, 1080), SIZE, (640, 480), (320, 200), (1, 1)] {
        let mut view = two();
        told(
            &mut view,
            &introduction("new", "n"),
            IntroductionState::Lost,
        );
        let expect = |view: &mut Devices, wanted: &[Action]| {
            let shown = actions(view, size);
            for action in wanted {
                assert!(shown.contains(action), "{action:?} at {size:?}");
            }
        };
        let (again, end) = (Action::RepairUse(0), Action::EndUse(0));
        expect(&mut view, &[again, end, Action::AskUse]);
        view.act(Action::AskUse);
        expect(&mut view, &[Action::UseDevice(LAMP), Action::Cancel]);
        view.act(Action::UseDevice(LAMP));
        expect(&mut view, &[Action::UseOutput(2), Action::StepBack]);
        view.act(Action::UseOutput(2));
        let consent = [Action::Write(Field::Name), Action::Agree, Action::StepBack];
        expect(&mut view, &consent);
        view.act(Action::StepBack);
        assert_eq!(view.focus, Some(Action::UseOutput(2)));
    }
}

/// The rule of the first device is still there if only the other one forgot
/// the permit. Then the output is switched as soon as the person agrees.
/// `what_is_repaired_can_switch_at_once` in services/devices shows it.
#[test]
fn a_repair_does_not_promise_that_nothing_happens() {
    let mut view = two();
    told(
        &mut view,
        &introduction("heater", "warm"),
        IntroductionState::Lost,
    );
    view.act(Action::RepairUse(0));
    let shown = text(&mut view, SIZE);
    assert!(!shown.contains("Nothing happens until"), "{shown}");
    let danger = "If Hall still has a rule for warm, it can do so at once.";
    assert!(shown.contains(danger), "{shown}");
}

/// Only while both devices have it, one of them can use the other one.
#[test]
fn the_page_says_can_use_only_if_it_can() {
    let ending = |asks, acts| IntroductionState::Ending { asks, acts };
    let mut all = Vec::from([
        IntroductionState::Beginning,
        IntroductionState::Lost,
        ending(true, true),
        ending(true, false),
        ending(false, true),
    ]);
    all.retain(|&state| {
        let mut view = two();
        told(&mut view, &introduction("heater", "heater"), state);
        text(&mut view, PAGE).contains("Hall can use heater of Kitchen.")
    });
    assert_eq!(all, [], "it cannot use it in these states");
}

/// Until one of the devices has heard of the end, it can still be switched.
#[test]
fn the_page_says_what_can_still_happen() {
    let ending = |asks, acts| IntroductionState::Ending { asks, acts };
    for (state, wanted) in [
        (IntroductionState::Known, "Hall can use heater of Kitchen."),
        (
            IntroductionState::Lost,
            "Hall cannot use heater of Kitchen now.",
        ),
        (ending(true, true), "Hall may still use heater of Kitchen."),
        (ending(true, false), "Hall cannot use heater of Kitchen."),
        (ending(false, true), "Hall cannot use heater of Kitchen."),
    ] {
        let mut view = two();
        told(&mut view, &introduction("heater", "warm"), state);
        let shown = text(&mut view, PAGE);
        assert!(shown.contains(wanted), "{state:?}: {shown}");
    }
}

/// `another_device_stops_the_own_rule` in services/devices shows that the rule
/// of the output rests from then on, also after the end.
#[test]
fn the_consent_says_that_a_rule_of_the_output_stops() {
    let mut view = two();
    choose(&mut view, 2);
    let shown = text(&mut view, SIZE);
    let says = |text: &str| shown.contains(text);
    assert!(
        says("rule on Kitchen") || says("rule of Kitchen"),
        "{shown}"
    );
}

#[test]
fn the_focus_is_where_the_dialog_was_opened() {
    for open in [Action::AskUse, Action::EndUse(0), Action::RepairUse(0)] {
        let mut view = two();
        let one = introduction("light", "lamp");
        told(&mut view, &one, IntroductionState::Lost);
        for _ in 0..100 {
            if view.focus == Some(open) {
                break;
            }
            press(&mut view, keys::TAB);
        }
        assert_eq!(press(&mut view, keys::ENTER), Some(open));
        press(&mut view, keys::ESCAPE);
        assert_eq!(view.question, None);
        assert_eq!(view.focus, Some(open), "the next Tab begins at the top");
    }
}

/// The button is gone once the person has agreed, so the next one has the focus.
#[test]
fn the_focus_stays_near_what_is_gone() {
    let mut view = two();
    let one = introduction("light", "lamp");
    told(&mut view, &one, IntroductionState::Lost);
    view.act(Action::RepairUse(0));
    let (id, _) = introduce(&mut view);
    told(&mut view, &one, IntroductionState::Known);
    view.event(DevicesEvent::Done { id });
    text(&mut view, PAGE);
    assert_eq!(view.focus, Some(Action::EndUse(0)));
    view.act(Action::EndUse(0));
    view.act(Action::Agree);
    let (asks, acts) = (true, true);
    told(&mut view, &one, IntroductionState::Ending { asks, acts });
    text(&mut view, PAGE);
    assert_eq!(view.focus, Some(Action::AskUse));
}

/// The device goes while EvolOS tells both of them. Whoever then chooses another
/// one has to choose its output, too.
#[test]
fn another_device_does_not_get_the_output_of_the_last_one() {
    let mut view = two();
    add(&mut view, info(GONE, "Garage"), &OUTPUTS);
    choose(&mut view, 2);
    let (id, _) = introduce(&mut view);
    view.event(DevicesEvent::Removed(LAMP));
    view.event(DevicesEvent::NotIntroduced {
        id,
        device: Some(LAMP),
        problem: DeviceProblem::UnknownDevice,
    });
    let shown = text(&mut view, SIZE);
    assert!(shown.contains("What should Hall use?"), "{shown}");
    view.act(Action::UseDevice(GONE));
    let shown = text(&mut view, SIZE);
    assert!(shown.contains("Choose an output of Garage."), "{shown}");
}

/// On the page of the lamp, the one with the button can go while it is set up
/// again.
#[test]
fn a_repair_ends_if_the_first_device_is_removed() {
    let mut view = two();
    let one = introduction("light", "lamp");
    told(&mut view, &one, IntroductionState::Lost);
    view.act(Action::Open(LAMP));
    view.act(Action::RepairUse(0));
    let (id, _) = introduce(&mut view);
    view.event(DevicesEvent::Removed(BUTTON));
    assert_eq!(view.question, None, "nobody is left to ask for");
    let (device, problem) = (Some(BUTTON), DeviceProblem::UnknownDevice);
    view.event(DevicesEvent::NotIntroduced {
        id,
        device,
        problem,
    });
    assert!(view.all[0].problem.is_some(), "the page says it");
}

/// The page above says "cannot use" and offers to set it up again.
#[test]
fn the_choice_does_not_say_can_use_if_it_cannot() {
    let half = |asks, acts| IntroductionState::Ending { asks, acts };
    for state in [
        IntroductionState::Lost,
        half(false, true),
        half(true, false),
    ] {
        let mut view = two();
        told(&mut view, &introduction("light", "light"), state);
        assert!(text(&mut view, PAGE).contains("Hall cannot use light of Kitchen"));
        view.act(Action::AskUse);
        view.act(Action::UseDevice(LAMP));
        let shown = text(&mut view, SIZE);
        assert!(!shown.contains("Hall can use this already"), "{state:?}");
    }
}

/// The first of two ends while the focus is at the second.
#[test]
fn the_focus_does_not_go_to_another_end() {
    let mut view = two();
    let all = ["light", "heater", "new"].map(|name| introduction(name, name));
    told(
        &mut view,
        &all[0],
        IntroductionState::Ending {
            asks: true,
            acts: false,
        },
    );
    told(&mut view, &all[1], IntroductionState::Known);
    told(&mut view, &all[2], IntroductionState::Known);
    view.view(&mut Fonts::new(), PAGE);
    while view.focus != Some(Action::EndUse(1)) {
        press(&mut view, keys::TAB);
    }
    view.event(DevicesEvent::IntroductionEnded(all[0].clone()));
    press(&mut view, keys::ENTER);
    let shown = text(&mut view, SIZE);
    assert!(shown.contains("End the use of heater?"), "{shown}");
}

/// The field goes as soon as there are only a few, but what is written in it stays.
#[test]
fn a_search_without_a_field_hides_nothing() {
    let mut view = two();
    let key = |index: u8| PublicKey([10 + index; 32]);
    for index in 0..6 {
        let one = info(key(index), &format!("Room {index}"));
        add(&mut view, one, &[("lamp", OUTPUT, Harm::Harmless)]);
    }
    view.act(Action::AskUse);
    for letter in "room 5".chars() {
        view.write(&mut Fonts::new(), letter);
    }
    view.event(DevicesEvent::Removed(key(5)));
    let shown = text(&mut view, SIZE);
    let has_field = actions(&mut view, SIZE).contains(&Action::Write(Field::Find));
    assert!(has_field || !shown.contains("Change the search"), "{shown}");
}

/// `can_introduce` in services/devices takes no second one for the same output,
/// unless the first one ends.
#[test]
fn an_output_can_be_chosen_again_only_while_the_last_one_ends() {
    let ending = |asks, acts| IntroductionState::Ending { asks, acts };
    let told_now = "Both devices are being told of this now";
    let ends = "This is ending. You can allow it again.";
    for (state, short, problem) in [
        (IntroductionState::Beginning, told_now, told_now),
        (
            IntroductionState::Known,
            "Hall can use this already",
            "Hall can use this output already.",
        ),
        (
            IntroductionState::Lost,
            "Select \"Set up again\" on the page",
            "Select \"Set up again\" on its page.",
        ),
        (ending(true, true), ends, ""),
        (ending(true, false), ends, ""),
        (ending(false, true), ends, ""),
    ] {
        let is_possible = problem.is_empty();
        let mut view = two();
        told(&mut view, &introduction("light", "light"), state);
        view.act(Action::AskUse);
        view.act(Action::UseDevice(LAMP));
        assert!(text(&mut view, SIZE).contains(short), "{state:?}");
        let can = actions(&mut view, SIZE).contains(&Action::UseOutput(1));
        assert_eq!(can, is_possible, "{state:?}");
        view.act(Action::UseOutput(1));
        let can = actions(&mut view, SIZE).contains(&Action::Agree);
        assert_eq!(can, is_possible, "{state:?}");

        // It gets this state while the question is open.
        let mut view = two();
        choose(&mut view, 1);
        told(&mut view, &introduction("light", "light"), state);
        view.act(Action::Agree);
        assert_eq!(view.take_effects().len(), usize::from(is_possible));
        assert!(view.draft.problem.contains(problem), "{state:?}");
        assert_eq!(view.draft.problem.is_empty(), is_possible, "{state:?}");
    }
    // The old one ends while the new one is there.
    let mut view = two();
    told(
        &mut view,
        &introduction("light", "new"),
        IntroductionState::Known,
    );
    told(&mut view, &introduction("light", "old"), ending(true, true));
    view.act(Action::AskUse);
    view.act(Action::UseDevice(LAMP));
    assert!(!actions(&mut view, SIZE).contains(&Action::UseOutput(1)));
}

/// What could not be finished is taken back. That may not stand in the way of the
/// second try, also if the device had room for only this one.
#[test]
fn what_did_not_work_can_be_tried_again_at_once() {
    let mut view = two();
    for name in ["heater", "new"] {
        told(
            &mut view,
            &introduction(name, name),
            IntroductionState::Known,
        );
    }
    choose(&mut view, 1);
    let (id, wanted) = introduce(&mut view);
    let (asks, acts) = (true, true);
    told(&mut view, &wanted, IntroductionState::Beginning);
    told(&mut view, &wanted, IntroductionState::Ending { asks, acts });
    view.event(DevicesEvent::NotIntroduced {
        id,
        device: Some(LAMP),
        problem: DeviceProblem::Unconfirmed,
    });
    assert_eq!(introduce(&mut view).1, wanted);
}

#[test]
fn no_number_of_an_introduction_comes_twice() {
    let mut view = two();
    let [one, two] = ["light", "heater"].map(|name| introduction(name, name));
    let lost = IntroductionState::Lost;
    told(&mut view, &one, lost);
    view.event(DevicesEvent::IntroductionEnded(one.clone()));
    told(&mut view, &two, lost);
    for old in [Action::EndUse(0), Action::RepairUse(0)] {
        view.act(old);
        assert_eq!(view.question, None, "{old:?}");
    }
    let shown = actions(&mut view, PAGE);
    assert!(shown.contains(&Action::EndUse(1)) && shown.contains(&Action::RepairUse(1)));
    // A new service sends its list again.
    view.lost();
    add(&mut view, info(BUTTON, "Hall"), &[]);
    add(&mut view, info(LAMP, "Kitchen"), &OUTPUTS);
    told(&mut view, &two, lost);
    view.act(Action::RepairUse(1));
    assert_eq!(view.question, None);
    view.act(Action::RepairUse(2));
    assert_eq!(view.question, Some(Question::Use));
}
