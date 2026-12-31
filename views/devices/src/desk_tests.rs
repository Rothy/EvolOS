//! What a person can do while another computer keeps the list, and what stays on the
//! screen when it does not answer any more.

use evolos_device::{PublicKey, Right, Rights};
use evolos_protocol::{
    Contact, DeskState, DeviceProblem, DeviceWifi, DevicesEvent, DevicesRequest, Harm, KeysState,
    MoveEnd, MoveState, MoveStep, Moving, PairingProblem, WifiName, WifiRule,
};
use std::time::Duration;

use crate::{
    Action, Devices, Field, Networks, Show, WifiAct,
    desk::ASKING,
    question::tests::every,
    state::Question,
    tests::{KEY, OTHER, actions, add, function, three, write},
    unit_tests::{manager, with_managers},
    wifi_tests::{texts, texts_in},
};

const PAGE: (i32, i32) = (1366, 4000);
const NARROW: (i32, i32) = (400, 4000);
/// Not the devices.
const THIRD: PublicKey = PublicKey([3; 32]);
const CLOSED: [DeskState; 3] = [DeskState::Away, DeskState::Older, DeskState::Newer];

/// Two devices in a unit of three computers. The first computer keeps the list, and `me` is
/// this one.
fn house(me: u8, keeper: &str) -> Devices {
    let mut view = Devices::default();
    let names = [keeper, "Study", "Attic"];
    let managers = (1..).zip(names).map(|(number, name)| {
        let mut one = manager(number, name);
        one.is_me = number == me;
        one.contact = Contact::Connected;
        one.can_run_automation = number == 3;
        one
    });
    view.event(with_managers("Home", managers.collect()));
    add(&mut view, KEY, Rights::ALL, &three());
    add(&mut view, OTHER, Rights::ALL, &[]);
    tell_wifi(&mut view);
    view
}

/// The second device is not in the Wi-Fi of all devices.
fn tell_wifi(view: &mut Devices) {
    let name = |name: &str| WifiName(name.into());
    view.event(DevicesEvent::WifiRules {
        first: true,
        rules: vec![WifiRule {
            place: None,
            network: name("Home"),
        }],
        last: true,
    });
    for (device, has) in [(KEY, "Home"), (OTHER, "Old")] {
        view.event(DevicesEvent::DeviceWifi(DeviceWifi {
            device,
            has: Some(name(has)),
            state: MoveState::Still,
        }));
    }
    view.set_networks(Networks {
        usable: vec!["Home".into(), "Harbour".into()],
        keys: KeysState::Open,
        ..Networks::default()
    });
}

fn at(keeper: &str, desk: DeskState) -> Devices {
    let mut view = house(2, keeper);
    view.event(DevicesEvent::Desk(desk));
    view
}

fn desk(view: &mut Devices, state: DeskState) {
    view.event(DevicesEvent::Desk(state));
}

fn wait(view: &mut Devices, time: Duration) {
    view.tick(view.now + time);
}

#[track_caller]
fn says(view: &mut Devices, text: &str) {
    let shown = texts(view);
    assert!(shown.contains(text), "{text:?} is not in: {shown}");
}

#[track_caller]
fn never_says(view: &mut Devices, text: &str) {
    let shown = texts(view);
    assert!(!shown.contains(text), "{text:?} is in: {shown}");
}

/// Pages and dialogs that are open while a person changes the devices.
const PLACES: [(&str, &[Action]); 5] = [
    ("the list", &[]),
    ("a device", &[Action::Open(KEY)]),
    ("the Wi-Fi", &[Action::Wifi(WifiAct::Open)]),
    ("the unit", &[Action::AskUnit]),
    ("another computer", &[Action::AskManager(THIRD)]),
];

/// Another computer has the same buttons as the one with the list. Each exception has a
/// reason.
#[test]
fn both_computers_have_the_same_buttons() {
    // What only the one with the list has.
    let list: [(Action, &str); 6] = [
        (Action::AskNetwork, "no password goes from one to the other"),
        (
            Action::Wifi(WifiAct::Move(None)),
            "it has the lines and the passwords",
        ),
        (Action::AskAllow, "the other one joins where the list is"),
        (Action::EndUnit, "the others leave it"),
        (Action::ChangeActive, "it gives the list away itself"),
        (Action::AskRunThere(THIRD), "it says who runs Automation"),
    ];
    // What only the other one has.
    let copy: [(Action, &str); 4] = [
        (Action::AskTakeOver, "it has no list yet"),
        (Action::LeaveUnit, "the list would be gone"),
        (
            Action::AskManager(PublicKey([1; 32])),
            "the page of the other one",
        ),
        (
            Action::AskManager(PublicKey([2; 32])),
            "the page of the other one",
        ),
    ];
    let mut seen = Vec::new();
    for (place, way) in PLACES {
        let mut here = house(1, "Cellar");
        let mut there = at("Cellar", DeskState::Open);
        for view in [&mut here, &mut there] {
            way.iter().for_each(|&action| view.act(action));
        }
        let (here, there) = (actions(&mut here, PAGE), actions(&mut there, PAGE));
        assert!(here.len() > 2, "{place}: {here:?}");
        for action in &here {
            let is_known = list.iter().chain(&copy).any(|(one, _)| one == action);
            assert!(there.contains(action) || is_known, "{place}: {action:?}");
        }
        for action in &there {
            let is_known = copy.iter().any(|(one, _)| one == action);
            assert!(here.contains(action) || is_known, "{place}: {action:?}");
        }
        for (action, reason) in list {
            assert!(!there.contains(&action), "{place}: {action:?}: {reason}");
        }
        seen.extend(here.into_iter().filter(|one| !there.contains(one)));
    }
    for (action, _) in list {
        assert!(seen.contains(&action), "no exception any more: {action:?}");
    }
}

/// They stay while the other computer says its state again, and go when nobody can take a
/// change.
#[test]
fn a_button_is_there_only_if_it_does_something() {
    for (place, way) in PLACES {
        let mut view = at("Cellar", DeskState::Open);
        way.iter().for_each(|&action| view.act(action));
        let open = actions(&mut view, PAGE);
        desk(&mut view, DeskState::Asking);
        assert_eq!(actions(&mut view, PAGE), open, "{place}");
        for state in CLOSED {
            desk(&mut view, state);
            for action in actions(&mut view, PAGE) {
                assert!(!view.is_change(action), "{place}, {state:?}: {action:?}");
            }
            // A click that was on its way.
            view.take_effects();
            let question = view.question;
            for &action in &open {
                if !view.is_change(action) {
                    continue;
                }
                view.act(action);
                assert_eq!(view.take_effects(), [], "{place}, {state:?}: {action:?}");
                assert_eq!(view.question, question, "{place}, {state:?}: {action:?}");
            }
        }
        desk(&mut view, DeskState::Open);
        tell_wifi(&mut view);
        let again = actions(&mut view, PAGE);
        assert!(open.iter().all(|one| again.contains(one)), "{place}");
    }
}

#[test]
fn no_page_has_a_word_of_the_code_for_a_role() {
    let states = [DeskState::Asking, DeskState::Open];
    for keeper in ["", "Cellar"] {
        for state in states.into_iter().chain(CLOSED) {
            for me in [1, 2] {
                let mut view = house(me, keeper);
                if me != 1 {
                    desk(&mut view, state);
                }
                let check = |view: &mut Devices, place: String| {
                    for size in [PAGE, NARROW] {
                        let shown = texts_in(view, size).to_lowercase();
                        for word in ["active manager", "passive", "keeper", "\u{2014}"] {
                            assert!(!shown.contains(word), "{place}: {word} in {shown}");
                        }
                    }
                };
                for (place, way) in PLACES {
                    way.iter().for_each(|&action| view.act(action));
                    check(&mut view, format!("{place} at {me}, {state:?}"));
                    view.act(Action::Cancel);
                    view.act(Action::Back);
                }
                view.act(Action::Open(KEY));
                for question in every() {
                    view.question = Some(question);
                    check(&mut view, format!("{question:?} at {me}, {state:?}"));
                }
            }
        }
    }
}

/// Opens it, and returns the button that agrees or saves.
fn open_dialog(view: &mut Devices, question: Question) -> Action {
    let (page, open, strong) = match question {
        Question::MoreTags => (false, Action::AskMore, Action::Agree),
        Question::Switch(place, on) => (true, Action::Switch(place, on), Action::Agree),
        Question::Remove => (true, Action::Remove, Action::Agree),
        Question::Name => (true, Action::AskName, Action::Save),
        Question::Unit => (false, Action::AskUnit, Action::Save),
        Question::RemoveManager(key) => (false, Action::AskRemoveManager(key), Action::Agree),
        Question::Function(None) => (true, Action::AddFunction, Action::Save),
        Question::Function(Some(place)) => (true, Action::Details(place), Action::Save),
        other => panic!("{other:?}"),
    };
    if page {
        view.act(Action::Open(KEY));
    }
    view.act(open);
    assert_eq!(view.question, Some(question));
    strong
}

const DIALOGS: [Question; 8] = [
    Question::MoreTags,
    Question::Switch(1, true),
    Question::Remove,
    Question::Name,
    Question::Unit,
    Question::RemoveManager(THIRD),
    Question::Function(None),
    Question::Function(Some(0)),
];

#[test]
fn a_dialog_stays_and_says_why_it_cannot_be_saved() {
    for question in DIALOGS {
        for state in CLOSED {
            let mut view = at("Cellar", DeskState::Open);
            let strong = open_dialog(&mut view, question);
            let is_there = |view: &mut Devices| actions(view, PAGE).contains(&strong);
            assert!(is_there(&mut view), "{question:?}");
            view.take_effects();
            desk(&mut view, state);
            assert!(!is_there(&mut view), "{question:?}, {state:?}");
            assert_eq!(view.question, Some(question), "{state:?}");
            says(
                &mut view,
                match state {
                    DeskState::Away => "Cellar does not answer",
                    DeskState::Older => "Cellar has an older version",
                    _ => "This computer has an older version",
                },
            );
            view.act(strong);
            assert_eq!(view.take_effects(), [], "{question:?}, {state:?}");
            desk(&mut view, DeskState::Asking);
            assert!(is_there(&mut view), "{question:?}, {state:?}");
        }
    }
}

#[test]
fn nobody_types_anything_again_because_of_a_short_break() {
    let cases = [
        (Question::MoreTags, Field::Tags),
        (Question::Name, Field::Name),
        (Question::Unit, Field::Unit),
        (Question::Function(None), Field::Name),
        (Question::Function(Some(0)), Field::About),
    ];
    let states = [DeskState::Asking, DeskState::Away, DeskState::Open];
    for (question, field) in cases {
        let mut view = at("Cellar", DeskState::Open);
        open_dialog(&mut view, question);
        write(&mut view, field, "Barn");
        for state in states {
            desk(&mut view, state);
            // The first answer has the devices once more.
            add(&mut view, KEY, Rights::ALL, &three());
            assert_eq!(view.question, Some(question));
            if question == Question::Unit && state == DeskState::Away {
                // The unit has much to show then, and its field comes back.
                never_says(&mut view, "Name of the unit");
                continue;
            }
            says(&mut view, "Barn");
            if question != Question::Unit {
                assert_eq!(view.focus, Some(Action::Write(field)));
            }
        }
    }
    let mut view = at("Cellar", DeskState::Open);
    write(&mut view, Field::Search, "Device 1");
    for state in states {
        desk(&mut view, state);
        assert_eq!(view.search.text(), "Device 1");
    }
    view.act(Action::Open(KEY));
    view.act(Action::EditTags);
    write(&mut view, Field::Tags, "Barn");
    for state in states {
        desk(&mut view, state);
        add(&mut view, KEY, Rights::ALL, &three());
        says(&mut view, "Barn");
        assert_eq!(view.selected, Some(KEY));
        assert_eq!(
            actions(&mut view, PAGE).contains(&Action::SaveTags),
            state != DeskState::Away
        );
    }
    view.act(Action::SaveTags);
    let effects = view.take_effects();
    assert!(
        matches!(&effects[..], [.., DevicesRequest::Tag { tags, .. }] if tags[0].value == "Barn"),
        "{effects:?}"
    );
}

/// The front answers each request before it says that the other computer is away.
#[test]
fn nothing_looks_saved_and_nothing_saves_for_ever() {
    const UNKNOWN: &str = "nobody knows whether";
    let mut view = at("Cellar", DeskState::Open);
    open_dialog(&mut view, Question::Name);
    write(&mut view, Field::Name, " Barn");
    view.act(Action::Save);
    let id = view.draft.saving.expect("the device gets it, too");
    let problem = DeviceProblem::LineEnded;
    let device = Some(KEY);
    view.event(DevicesEvent::NotTaken {
        device,
        problem: problem.clone(),
    });
    view.event(DevicesEvent::Failed { id, problem });
    desk(&mut view, DeskState::Away);
    assert_eq!(view.question, Some(Question::Name));
    assert_eq!(view.draft.saving, None);
    says(&mut view, UNKNOWN);
    says(&mut view, "Cellar does not answer");
    says(&mut view, "Device 1 Barn");
    desk(&mut view, DeskState::Open);
    view.act(Action::Save);
    assert_eq!(view.question, Some(Question::Name));
    assert!(view.draft.saving.is_some(), "once more");

    // A click has no dialog, so the page says it.
    view.act(Action::Cancel);
    view.act(Action::Switch(0, true));
    let effects = view.take_effects();
    let Some(&DevicesRequest::Switch { id, .. }) = effects.last() else {
        panic!("{effects:?}");
    };
    let problem = DeviceProblem::LineEnded;
    view.event(DevicesEvent::Failed { id, problem });
    desk(&mut view, DeskState::Away);
    says(&mut view, UNKNOWN);
}

/// Passwords are only for the computer with the list, or for the cable.
#[test]
fn no_password_stays_when_nothing_can_be_changed() {
    let mut view = at("Cellar", DeskState::Open);
    view.act(Action::AskPair(3));
    view.draft.network.set("Home");
    view.draft.password.set("long-enough");
    desk(&mut view, DeskState::Asking);
    assert_eq!(view.draft.password.text(), "long-enough");
    desk(&mut view, DeskState::Away);
    assert_eq!(view.draft.password.text(), "");
    // The list moved to another computer while somebody typed.
    let mut view = house(1, "Cellar");
    view.act(Action::Open(KEY));
    view.act(Action::AskNetwork);
    view.draft.password.set("long-enough");
    let mut managers = Vec::from([manager(1, "Cellar"), manager(2, "Study")]);
    (managers[0].is_active, managers[1].is_active) = (false, true);
    view.event(with_managers("Home", managers));
    assert_eq!(view.question, None);
    assert_eq!(view.draft.password.text(), "");
}

/// It comes late and beside the title, so that nothing moves under a finger.
#[test]
fn whoever_waits_reads_it_after_a_second_and_nothing_moves() {
    for (place, way) in &PLACES[..3] {
        for size in [PAGE, NARROW] {
            let mut view = at("Cellar", DeskState::Open);
            way.iter().for_each(|&action| view.act(action));
            let shown = |view: &mut Devices| {
                let is_said = texts_in(view, size).contains(ASKING);
                (is_said, view.hits.clone())
            };
            wait(&mut view, Duration::from_secs(9));
            let (is_said, places) = shown(&mut view);
            assert!(!is_said, "{place}");
            assert_eq!(view.rest(), None);
            desk(&mut view, DeskState::Asking);
            wait(&mut view, Duration::from_millis(900));
            assert_eq!(shown(&mut view), (false, places.clone()), "{place}");
            // The program around it has to draw then.
            let rest = view.rest().expect("the words come by themselves");
            assert_eq!(rest, Duration::from_millis(100));
            wait(&mut view, rest);
            assert_eq!(shown(&mut view), (true, places.clone()), "{place}");
            assert_eq!(view.rest(), None);
            desk(&mut view, DeskState::Open);
            assert_eq!(shown(&mut view), (false, places), "{place}");
        }
    }
}

/// Nobody says that there is no move. So one that ran at a computer that is gone would run on
/// the screen for ever.
#[test]
fn a_move_goes_with_the_computer_that_said_so() {
    let moving = |step| {
        DevicesEvent::Moving(Moving {
            network: WifiName("Home".into()),
            done: 0,
            all: 2,
            step,
        })
    };
    let words = "Moving to";
    let running = || {
        let mut view = at("Cellar", DeskState::Open);
        view.event(moving(MoveStep::At(OTHER)));
        view.act(Action::Wifi(WifiAct::Open));
        says(&mut view, words);
        view
    };
    // Another one has the devices.
    let mut view = running();
    desk(&mut view, DeskState::Asking);
    says(&mut view, words);
    desk(&mut view, DeskState::Open);
    never_says(&mut view, words);
    // The same one is back and says it again.
    let mut view = running();
    desk(&mut view, DeskState::Asking);
    view.event(moving(MoveStep::Waits));
    desk(&mut view, DeskState::Open);
    says(&mut view, words);
    // This computer has them now.
    let keeps_list = |view: &mut Devices| {
        view.event(with_managers("Home", vec![manager(1, "Study")]));
        desk(view, DeskState::Here);
    };
    keeps_list(&mut view);
    never_says(&mut view, words);
    // How it ended stays.
    let mut view = at("Cellar", DeskState::Open);
    let end = MoveStep::Over(MoveEnd::Replaced);
    view.event(moving(end));
    let ended = |view: &Devices| view.wifi.moving.as_ref().map(|moving| moving.step);
    for state in [DeskState::Asking, DeskState::Open] {
        desk(&mut view, state);
        assert_eq!(ended(&view), Some(end), "{state:?}");
    }
    keeps_list(&mut view);
    assert_eq!(ended(&view), Some(end));
}

/// The computer that started the unit has no name. The page has a button only if it helps.
#[test]
fn the_reason_has_the_name_and_the_button_that_helps() {
    let keeper = Action::AskManager(PublicKey([1; 32]));
    for (state, with, without, button) in [
        (
            DeskState::Away,
            "Cellar does not answer, so you cannot change your devices here now. You see what \
             this computer knew last.",
            "The computer that keeps your list does not answer, so you cannot change your \
             devices here now. You see what this computer knew last.",
            Some(Action::AskUnit),
        ),
        (
            DeskState::Older,
            "Cellar has an older version. Update it to change devices here.",
            "The computer that keeps your list has an older version. Update it to change \
             devices here.",
            Some(keeper),
        ),
        (
            DeskState::Newer,
            "This computer has an older version. Update it to change devices here.",
            "This computer has an older version. Update it to change devices here.",
            None,
        ),
    ] {
        for (name, text) in [("Cellar", with), ("", without)] {
            let mut view = at(name, state);
            for way in [Action::Back, Action::Open(KEY)] {
                view.act(way);
                says(&mut view, text);
                let mut helps = actions(&mut view, PAGE);
                helps.retain(|one| matches!(one, Action::AskUnit | Action::AskManager(_)));
                // The list has the way to the unit at any time.
                if button != Some(Action::AskUnit) {
                    helps.retain(|one| *one != Action::AskUnit);
                }
                helps.dedup();
                assert_eq!(helps.first().copied(), button, "{state:?}, {way:?}");
            }
        }
    }
    let mut view = removed();
    says(
        &mut view,
        "Cellar does not know this computer any more. Leave the unit, and join again.",
    );
    never_says(&mut view, "does not answer");
}

/// This computer was removed from the unit at the one with the list.
fn removed() -> Devices {
    let mut managers = Vec::from([manager(1, "Cellar"), manager(2, "Study")]);
    (managers[0].is_me, managers[1].is_me) = (false, true);
    managers[0].contact = Contact::Refused;
    let mut view = at("Cellar", DeskState::Away);
    view.event(with_managers("Home", managers));
    view
}

/// The list behind the dialog says the reason too, so it is there twice.
#[test]
fn the_unit_does_not_promise_what_cannot_be_done_now() {
    let promise = "You can use and change your devices on each of these computers.";
    let mut view = at("Cellar", DeskState::Open);
    view.act(Action::AskUnit);
    says(&mut view, promise);
    let closed = |state| at("Cellar", state);
    for (mut view, reason) in [
        (closed(DeskState::Away), "Cellar does not answer, so you"),
        (closed(DeskState::Older), "Cellar has an older version."),
        (
            closed(DeskState::Newer),
            "This computer has an older version.",
        ),
        (removed(), "Cellar does not know this computer any more."),
    ] {
        view.act(Action::AskUnit);
        never_says(&mut view, promise);
        let shown = texts_in(&mut view, PAGE);
        assert_eq!(shown.matches(reason).count(), 2, "{reason}: {shown}");
        let can_help = shown.contains("Switch Cellar on.");
        assert_eq!(can_help, reason.contains("does not answer"), "{shown}");
    }
    // The service has not said yet how it is.
    let mut view = house(2, "Cellar");
    view.act(Action::AskUnit);
    never_says(&mut view, promise);
}

#[test]
fn nobody_tries_again_what_only_an_update_helps() {
    let older = "The computer that keeps your list has an older version. Update it to change \
                 devices here.";
    let newer = "This computer has an older version. Update it to change devices here.";
    let unknown = "The computer that keeps your list does not know this computer any more. Leave \
                   the unit, and join again.";
    for (mut view, text) in [
        (at("Cellar", DeskState::Older), older),
        (at("Cellar", DeskState::Newer), newer),
        (removed(), unknown),
    ] {
        for is_reading in [false, true] {
            let explained = view.explain_order(&DeviceProblem::NotReached, is_reading);
            assert_eq!(explained, text);
        }
        let other = DeviceProblem::Unreachable;
        assert_eq!(view.explain_order(&other, false), crate::explain(&other));
        view.question = Some(Question::Pair(3));
        view.draft.saving = Some(7);
        let problem = PairingProblem::Away;
        view.event(DevicesEvent::NotPaired { id: 7, problem });
        assert_eq!(view.draft.problem, text);
    }
    for state in [DeskState::Asking, DeskState::Away] {
        let mut view = at("Cellar", state);
        let problem = DeviceProblem::NotReached;
        assert_eq!(
            view.explain_order(&problem, false),
            crate::explain(&problem)
        );
        assert_eq!(
            view.explain_order(&problem, true),
            "The computer that keeps your list does not answer at the moment. Try again."
        );
        view.question = Some(Question::Pair(3));
        view.draft.saving = Some(7);
        let problem = PairingProblem::Away;
        view.event(DevicesEvent::NotPaired { id: 7, problem });
        assert!(view.draft.problem.contains("Switch it on"), "{state:?}");
    }
}

/// Each click counts at once, so the dialog has no button that saves.
#[test]
fn the_dialog_for_folders_says_why_a_choice_does_not_stay() {
    let open = || {
        let mut view = at("Cellar", DeskState::Open);
        view.act(Action::AskFolders);
        let level = Action::Level(view.groups()[0].0);
        assert!(actions(&mut view, PAGE).contains(&level));
        view.take_effects();
        (view, level)
    };
    for (state, reason) in [
        (DeskState::Away, "Cellar does not answer, so you"),
        (DeskState::Older, "Cellar has an older version."),
        (DeskState::Newer, "This computer has an older version."),
    ] {
        let (mut view, level) = open();
        desk(&mut view, state);
        assert!(!actions(&mut view, PAGE).contains(&level), "{state:?}");
        assert_eq!(view.question, Some(Question::Folders));
        // The list behind it says it too.
        let shown = texts_in(&mut view, PAGE);
        assert_eq!(shown.matches(reason).count(), 2, "{state:?}: {shown}");
        desk(&mut view, DeskState::Open);
        assert!(actions(&mut view, PAGE).contains(&level), "{state:?}");
    }

    let text = "Your last change is still being saved.";
    let (mut view, level) = open();
    view.act(level);
    view.event(DevicesEvent::NotTaken {
        device: None,
        problem: DeviceProblem::Busy,
    });
    assert!(view.draft.problem.contains(text), "in the dialog");
    says(&mut view, text);
    view.act(level);
    never_says(&mut view, text);
    view.event(DevicesEvent::NotTaken {
        device: None,
        problem: DeviceProblem::Busy,
    });
    // Whoever closes the dialog has read it.
    view.act(Action::Cancel);
    never_says(&mut view, text);
}

#[test]
fn a_change_without_a_number_says_on_its_page_that_it_was_not_done() {
    let not_taken = |device, problem| DevicesEvent::NotTaken { device, problem };
    let mut view = at("Cellar", DeskState::Open);
    view.act(Action::Open(KEY));
    view.act(Action::Allow(Right::Control, false));
    view.event(not_taken(Some(KEY), DeviceProblem::Busy));
    let text = "Your last change is still being saved. Try again in a moment.";
    says(&mut view, text);
    add(&mut view, KEY, Rights::ALL, &three());
    says(&mut view, text);
    view.act(Action::Allow(Right::Control, false));
    never_says(&mut view, text);

    // It is about no device, so all pages without one have it.
    view.act(Action::Back);
    view.event(not_taken(None, DeviceProblem::LineEnded));
    says(&mut view, "nobody knows whether");
    view.act(Action::Wifi(WifiAct::Open));
    says(&mut view, "nobody knows whether");
    // A page does not lose it because the other computer has just come back.
    desk(&mut view, DeskState::Away);
    desk(&mut view, DeskState::Open);
    says(&mut view, "nobody knows whether");
    view.act(Action::Wifi(WifiAct::Remove(None)));
    view.act(Action::Back);
    view.act(Action::AskMore);
    write(&mut view, Field::Tags, "Barn");
    view.act(Action::Agree);
    never_says(&mut view, "nobody knows whether");
}

#[test]
fn whoever_gives_many_devices_a_tag_learns_how_many_did_not_get_it() {
    let refuse = |view: &mut Devices, numbers: core::ops::RangeInclusive<u8>, problem| {
        for number in numbers {
            view.event(DevicesEvent::NotTaken {
                device: Some(PublicKey([number; 32])),
                problem: Clone::clone(&problem),
            });
        }
    };
    let tagged = || {
        let mut view = at("Cellar", DeskState::Open);
        for number in 1..=9 {
            add(&mut view, PublicKey([number; 32]), Rights::ALL, &[]);
        }
        view.act(Action::AskMore);
        write(&mut view, Field::Tags, "Barn");
        view.act(Action::Agree);
        assert_eq!(view.take_effects().len(), 9);
        view
    };
    let mut view = tagged();
    // Two arrive before the other computer refuses the rest.
    for number in [1, 2] {
        let mut info = view.all[number - 1].info.clone();
        info.tags = evolos_protocol::read_tags("Barn").unwrap();
        view.event(DevicesEvent::Device(info));
    }
    refuse(&mut view, 3..=3, DeviceProblem::Busy);
    let which = "The list shows which ones have the tag.";
    says(
        &mut view,
        &format!("1 of 9 devices was not changed. {which}"),
    );
    refuse(&mut view, 4..=9, DeviceProblem::Busy);
    says(
        &mut view,
        &format!("7 of 9 devices were not changed. {which}"),
    );
    // The page of a device does not repeat it, and a new try begins from nothing.
    view.act(Action::AskMore);
    write(&mut view, Field::Tags, "Barn");
    view.act(Action::Agree);
    never_says(&mut view, "were not changed");

    let mut view = tagged();
    refuse(&mut view, 1..=1, DeviceProblem::LineEnded);
    refuse(&mut view, 2..=9, DeviceProblem::Unreachable);
    says(&mut view, "9 of 9 devices were not changed.");
    says(&mut view, "nobody knows whether");
}

/// Somebody else can change a device while a person reads the question.
#[test]
fn a_question_stays_about_the_same_function() {
    let explained = crate::explain(&DeviceProblem::ChangedMeanwhile);
    let mut view = at("Cellar", DeskState::Open);
    view.act(Action::Open(KEY));
    view.act(Action::Switch(1, true));
    // The heater moves up. While the block arrives, nobody knows that yet.
    let [light, heater, new] = three();
    add(&mut view, KEY, Rights::ALL, &[heater.clone(), light, new]);
    assert_eq!(view.question, Some(Question::Switch(0, true)));
    view.act(Action::Agree);
    let effects = view.take_effects();
    assert!(
        matches!(&effects[..], [.., DevicesRequest::Switch { function, .. }]
            if function == "heater"),
        "{effects:?}"
    );

    for (open, rest) in [
        (Action::Switch(0, true), vec![]),
        (
            Action::Switch(0, true),
            vec![function("heater", Harm::Harmless)],
        ),
        (Action::Details(0), vec![function("light", Harm::Harmless)]),
    ] {
        let mut view = at("Cellar", DeskState::Open);
        add(&mut view, KEY, Rights::ALL, core::slice::from_ref(&heater));
        view.act(Action::Open(KEY));
        view.act(open);
        assert!(view.question.is_some());
        add(&mut view, KEY, Rights::ALL, &rest);
        assert_eq!(view.question, None, "{open:?}: {rest:?}");
        says(&mut view, &explained);
    }
}

/// The dialog changes the function itself and must not end because of that.
#[test]
fn what_a_person_saves_is_not_a_change_of_somebody_else() {
    let mut view = at("Cellar", DeskState::Open);
    view.act(Action::Open(KEY));
    view.act(Action::Details(0));
    view.draft.pin.set("9");
    view.act(Action::Save);
    let id = view.draft.saving.expect("the device gets it");
    let mut now = three();
    now[0].function.pin = 9;
    add(&mut view, KEY, Rights::ALL, &now);
    assert_eq!(view.question, Some(Question::Function(Some(0))));
    let cautions = Vec::new();
    view.event(DevicesEvent::Described { id, cautions });
    assert_eq!(view.question, None);
    assert_eq!(view.current().unwrap().problem, None);
}

/// Nothing that a person typed is thrown away as if it were saved.
#[test]
fn a_connection_is_not_lost_if_the_device_goes() {
    for (question, field, text) in [
        (Question::Function(None), Field::Name, "Pump"),
        (Question::Function(Some(0)), Field::Pin, "1"),
    ] {
        let mut view = at("Cellar", DeskState::Open);
        open_dialog(&mut view, question);
        write(&mut view, field, text);
        view.all[0].info.is_connected = false;
        view.take_effects();
        view.act(Action::Save);
        assert_eq!(view.take_effects(), [], "{question:?}");
        assert_eq!(view.question, Some(question));
        let reason = crate::explain(&DeviceProblem::Unreachable);
        assert_eq!(view.draft.problem, reason);
    }
    // What the device does not know can still be said.
    let mut view = at("Cellar", DeskState::Open);
    open_dialog(&mut view, Question::Function(Some(0)));
    write(&mut view, Field::About, "lamp");
    view.all[0].info.is_connected = false;
    view.take_effects();
    view.act(Action::Save);
    assert!(matches!(
        view.take_effects()[..],
        [DevicesRequest::Say { .. }]
    ));
}

/// The switch for it is not there, so nobody could find out why the list is empty.
#[test]
fn a_filter_that_nobody_sees_hides_nothing() {
    let mut view = at("Cellar", DeskState::Open);
    view.act(Action::Show(Show::NotReached));
    assert_eq!(view.found().len(), 0);
    desk(&mut view, DeskState::Away);
    assert_eq!(view.found().len(), 2);
    never_says(&mut view, "Nothing fits");
    desk(&mut view, DeskState::Open);
    assert_eq!(view.found().len(), 0, "it is chosen again");
}

/// What nobody knows is not shown as if it were known.
#[test]
fn a_page_shows_no_state_that_nobody_knows() {
    for state in CLOSED {
        let mut view = at("Cellar", state);
        view.act(Action::Open(KEY));
        says(&mut view, "Not known now");
        never_says(&mut view, "Last contact");
        assert!(view.all.iter().all(|device| device.wifi.is_none()));
        desk(&mut view, DeskState::Open);
        never_says(&mut view, "Not known now");
    }
}
