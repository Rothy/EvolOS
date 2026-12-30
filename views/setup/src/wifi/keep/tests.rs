use super::*;
use crate::{
    state::tests::{PASSPHRASE, SIZES, Screen, opened, walk},
    wifi::tests::{joined, nearby, with},
};
use alloc::format;
use evolos_protocol::{KeyFileFault, KeysEvent, KeysState::*, WifiEvent, WifiState, keys};

const NEW: Action = Action::Write(Field::NewPassphrase);

/// A person just typed the password of a network and is connected now.
fn typed(state: KeysState) -> Screen {
    let mut screen = with(nearby());
    told(&mut screen, Keeping::Nothing, state);
    screen.click(Action::ChooseWifi(1));
    screen.write("sesame");
    screen.press(keys::ENTER);
    screen.caused();
    screen.setup.wifi(joined("Harbour"));
    told(&mut screen, Keeping::Waiting, state);
    screen
}

fn told(screen: &mut Screen, keeping: Keeping, state: KeysState) {
    screen.setup.keys(KeysEvent::Keeping(keeping));
    opened(screen, &[], state);
}

fn is_in_view(screen: &mut Screen, action: Action) -> bool {
    screen.draw();
    let area = screen.setup.scroll.area;
    let mut hits = screen.setup.hits.iter();
    let hit = hits.find(|hit| hit.1 == action).map(|hit| hit.0);
    hit.is_some_and(|hit| {
        area.contains((hit.x + 1, hit.y + 1)) && area.contains((hit.x + 1, hit.bottom() - 1))
    })
}

#[test]
fn a_passphrase_is_the_only_question_without_a_file() {
    let mut screen = typed(NoFile);
    assert_eq!(screen.setup.focus, Some(NEW), "writing begins at once");
    assert!(!screen.is_shown(PASSPHRASE));
    screen.write("correct");
    assert!(!screen.is_shown(Action::MakeKeys), "that is too short");
    assert_eq!(screen.press(keys::ENTER), None);
    assert_eq!(screen.caused(), []);
    screen.write(" horse");
    screen.press(keys::ENTER);
    let create = Effect::Keys(KeysRequest::Create("correct horse".into()));
    assert_eq!(screen.caused(), [create]);
    assert!(screen.setup.wifi.new_passphrase.letters().is_empty());
    assert!(!screen.is_shown(NEW), "one file at a time");
    screen.setup.act(Action::MakeKeys);
    assert_eq!(screen.caused(), []);

    told(&mut screen, Keeping::Saving, NoFile);
    assert!(!screen.is_shown(NEW));
    told(&mut screen, Keeping::Saved, Open);
    assert!(!screen.is_shown(NEW) && !screen.is_shown(PASSPHRASE));
}

#[test]
fn a_mouse_is_enough() {
    let mut screen = typed(NoFile);
    screen.write("correct horse");
    screen.click(Action::MakeKeys);
    assert_eq!(screen.caused().len(), 1);
}

#[test]
fn a_failure_asks_again() {
    let mut screen = typed(NoFile);
    screen.write("correct horse");
    screen.click(Action::MakeKeys);
    screen.caused();
    told(&mut screen, Keeping::Failed(KeepProblem::Disk), NoFile);
    assert_eq!(screen.setup.focus, Some(NEW));
    assert!(screen.is_shown(NEW));
}

#[test]
fn locked_keys_open_where_the_password_was_typed() {
    let mut screen = typed(Locked);
    assert_eq!(screen.setup.focus, Some(PASSPHRASE));
    assert!(!screen.is_shown(NEW));
    for attempt in ["wrong", "right"] {
        screen.write(attempt);
        screen.press(keys::ENTER);
        let tries = Effect::Keys(KeysRequest::Open(attempt.into()));
        assert_eq!(screen.caused(), [tries]);
        assert!(!screen.is_shown(PASSPHRASE));
        if attempt == "wrong" {
            screen.setup.keys(KeysEvent::WrongPassphrase);
            told(&mut screen, Keeping::Waiting, Locked);
            assert_eq!(screen.setup.focus, Some(PASSPHRASE));
        }
    }
    told(&mut screen, Keeping::Saving, Open);
    assert!(!screen.is_shown(PASSPHRASE));
    assert_ne!(screen.setup.focus, Some(PASSPHRASE));
}

#[test]
fn open_keys_need_no_question() {
    let mut screen = typed(Open);
    assert!(!screen.is_shown(NEW) && !screen.is_shown(PASSPHRASE));
    let mut screen = typed(Unusable(KeyFileFault::Damaged));
    assert!(!screen.is_shown(NEW), "a damaged file is not replaced");
    screen.setup.act(Action::MakeKeys);
    assert_eq!(screen.caused(), []);
}

#[test]
fn it_does_not_interrupt() {
    for keeping in [Keeping::Nothing, Keeping::Waiting] {
        for state in [NoFile, Locked] {
            let mut screen = with(nearby());
            told(&mut screen, keeping, state);
            screen.click(Action::ChooseWifi(0));
            screen.write("half");
            told(&mut screen, Keeping::Waiting, state);
            let password = Action::Write(Field::WifiPassword);
            assert_eq!(screen.setup.focus, Some(password));
        }
    }
    let mut screen = typed(Locked);
    screen.write("wrong");
    screen.press(keys::ENTER);
    screen.click(Action::ChooseWifi(0));
    screen.write("half");
    screen.setup.keys(KeysEvent::WrongPassphrase);
    told(&mut screen, Keeping::Waiting, Locked);
    let password = Action::Write(Field::WifiPassword);
    assert_eq!(screen.setup.focus, Some(password));

    let mut screen = Screen::full();
    screen.open(Section::Zone);
    screen.setup.focus = None;
    told(&mut screen, Keeping::Waiting, NoFile);
    assert_eq!(screen.setup.focus, None, "another section is open");
}

#[test]
fn a_new_passphrase_stays_nowhere() {
    let ways: [fn(&mut Screen); 6] = [
        |screen| screen.open(Section::Network),
        |screen| {
            screen.click(Action::Open(Section::Zone));
        },
        |screen| {
            screen.click(Action::ChooseWifi(0));
        },
        |screen| told(screen, Keeping::Saved, Open),
        |screen| screen.setup.keys_lost(),
        |screen| screen.setup.wifi_lost(),
    ];
    for (number, leave) in ways.into_iter().enumerate() {
        let mut screen = typed(NoFile);
        screen.write("correct horse");
        leave(&mut screen);
        let left = &screen.setup.wifi.new_passphrase;
        assert!(left.letters().is_empty(), "{number}");
        screen.draw();
        screen.write("x");
        let left = &screen.setup.wifi.new_passphrase;
        assert!(left.letters().is_empty(), "{number}");
    }
    let mut screen = typed(NoFile);
    screen.write("correct horse");
    screen.press(keys::ENTER);
    assert!(!format!("{:?}", screen.caused()).contains("horse"));
}

#[test]
fn a_signal_that_changes_does_not_disturb() {
    let mut screen = typed(NoFile);
    screen.write("corr");
    screen.setup.wifi(joined("Harbour"));
    told(&mut screen, Keeping::Waiting, NoFile);
    screen.write("ect horse");
    let written = screen.setup.wifi.new_passphrase.text();
    assert_eq!(written, "correct horse");
}

#[test]
fn the_question_is_in_view_on_a_small_screen() {
    for size in [(800, 600), (320, 200)] {
        for (state, field) in [(NoFile, NEW), (Locked, PASSPHRASE)] {
            let mut screen = with(nearby());
            screen.size = size;
            screen.setup.focus = None;
            screen.setup.wifi(joined("Harbour"));
            told(&mut screen, Keeping::Waiting, state);
            assert!(is_in_view(&mut screen, field), "{size:?} {state:?}");
        }
    }
}

#[test]
fn any_answer_fits_on_any_screen() {
    let problems = [
        KeepProblem::NotUnderstood,
        KeepProblem::TooLarge,
        KeepProblem::Disk,
        KeepProblem::Random,
        KeepProblem::Memory,
    ];
    let answers = [
        Keeping::Nothing,
        Keeping::Waiting,
        Keeping::Saving,
        Keeping::Saved,
    ];
    let answers = answers.into_iter().chain(problems.map(Keeping::Failed));
    let states = [
        Unknown,
        NoFile,
        Unusable(KeyFileFault::Damaged),
        Locked,
        Open,
    ];
    let mut screen = with(nearby());
    for keeping in answers {
        for state in states {
            told(&mut screen, keeping, state);
            for size in SIZES {
                screen.size = size;
                screen.draw();
            }
        }
        walk(&mut screen);
    }
    screen.setup.wifi(WifiEvent::State {
        state: WifiState::NoCard,
        looking: false,
    });
    walk(&mut screen);
}

/// A person can type a password for a device on a PC without a card.
#[test]
fn a_pc_without_a_card_can_save_the_wifi_of_its_devices() {
    for state in [
        WifiState::NoCard,
        WifiState::Broken("does not answer".into()),
    ] {
        let mut screen = Screen::full();
        screen.open(Section::Network);
        screen.setup.wifi(WifiEvent::State {
            state,
            looking: false,
        });
        told(&mut screen, Keeping::Nothing, NoFile);
        screen.draw();
        assert!(!screen.is_shown(NEW));
        told(&mut screen, Keeping::Waiting, NoFile);
        screen.click(NEW);
        screen.write("correct horse");
        screen.click(Action::MakeKeys);
        let create = Effect::Keys(KeysRequest::Create("correct horse".into()));
        assert_eq!(screen.caused(), [create]);
    }
}
