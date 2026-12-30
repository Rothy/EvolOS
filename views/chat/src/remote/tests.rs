use super::*;
use crate::{
    app::tests::*,
    automation::tests::{answers as answers_of_automation, asked, pass, question as thing, texts},
    unlock::Unlock,
};
use evolos_protocol::{
    Address, DevicesEvent, ForDevices, FromManager, KeysEvent, KeysState, NetworkCard,
    NetworkStage, NetworkState, SettingsEvent, UpdateProblem, What, WindowEvent, keys,
};
use std::{net::Ipv4Addr, string::ToString, vec::Vec};

const RESTART: RemoteWish = RemoteWish::Order(PcOrder::Restart);
const INSTALL: RemoteWish = RemoteWish::Order(PcOrder::Install);
const SEEN: (u32, RemoteAnswer) = (7, RemoteAnswer::Seen);
const YES: (u32, RemoteAnswer) = (7, RemoteAnswer::Yes);
const NO: (u32, RemoteAnswer) = (7, RemoteAnswer::No);

fn connected() -> App {
    let mut app = started();
    app.tick(Duration::from_secs(100));
    app.devices_connected();
    app.take_effects();
    app
}

fn wants(app: &mut App, number: u32, from: &str, wish: RemoteWish) {
    app.device(DevicesEvent::RemoteQuestion(Some(RemoteQuestion {
        number,
        from: from.into(),
        wish,
        seconds: Some(60),
    })));
}

/// The card is on the screen for a while.
fn with_card(wish: RemoteWish) -> App {
    let mut app = connected();
    wants(&mut app, 7, "Study", wish);
    pass(&mut app, 0);
    assert_eq!(app.question, Some(Question::Remote));
    pass(&mut app, 500);
    app
}

fn restarts(app: &mut App, number: u32, from: &str, seconds: u16) {
    let from = from.into();
    app.device(DevicesEvent::Restart {
        number,
        from,
        seconds,
    });
}

fn answers(app: &mut App) -> Vec<(u32, RemoteAnswer)> {
    let effects = app.take_effects().into_iter();
    let answers = effects.filter_map(|effect| match effect {
        Effect::Devices(DevicesRequest::AnswerRemote { number, answer }) => Some((number, answer)),
        _ => None,
    });
    answers.collect()
}

fn states(app: &mut App) -> Vec<PcState> {
    let effects = app.take_effects().into_iter();
    let states = effects.filter_map(|effect| match effect {
        Effect::Devices(DevicesRequest::MyState(state)) => Some(state),
        _ => None,
    });
    states.collect()
}

/// What the cell for updates and the manager of the cells are told.
fn does(app: &mut App) -> Vec<Effect> {
    let mut effects = app.take_effects();
    effects.retain(|effect| {
        matches!(
            effect,
            Effect::Setup(Request::Updates(_)) | Effect::Manager(_)
        )
    });
    effects
}

fn asks(request: UpdateRequest) -> Effect {
    Effect::Setup(Request::Updates(request))
}

fn all_text(app: &mut App) -> String {
    let all = texts(app).join(" ");
    all.split_whitespace().collect::<Vec<_>>().join(" ")
}

#[test]
fn the_card_says_who_wants_what() {
    for (wish, from, expected) in [
        (
            RESTART,
            "Study",
            "May Study restart this computer? What is not saved gets lost.",
        ),
        (
            RESTART,
            "",
            "May the EvolOS that started the unit restart this computer?",
        ),
        (
            INSTALL,
            "Study",
            "May Study install a new version here? You can go on working while it loads.",
        ),
        (
            INSTALL,
            "",
            "May the EvolOS that started the unit install a new version here?",
        ),
    ] {
        let mut app = connected();
        wants(&mut app, 7, from, wish);
        assert_eq!(answers(&mut app), [SEEN], "the chat works");
        pass(&mut app, 0);
        let text = all_text(&mut app);
        assert!(text.contains(expected), "{text}");
        assert!(text.contains("If nobody answers, this counts as no."));
    }
}

#[test]
fn only_a_click_on_yes_agrees() {
    for wish in [RESTART, INSTALL] {
        let mut app = with_card(wish);
        assert_eq!(answers(&mut app), [SEEN]);
        click(&mut app, Action::Agree);
        assert_eq!(answers(&mut app), [YES]);
        assert_eq!(app.question, None);
        assert_eq!(does(&mut app), [], "the cell devices says what follows");
        let mut app = with_card(wish);
        click(&mut app, Action::Cancel);
        assert_eq!(answers(&mut app), [SEEN, NO]);
        for key in [keys::ENTER, keys::KEYPAD_ENTER, keys::SPACE, keys::ESCAPE] {
            let mut app = with_card(wish);
            press(&mut app, key);
            assert_eq!(answers(&mut app), [SEEN, NO], "{key}");
            assert_eq!(app.question, None);
        }
    }
    // The keyboard can agree too, but only on purpose.
    let mut app = with_card(RESTART);
    press(&mut app, keys::TAB);
    press(&mut app, keys::ENTER);
    assert_eq!(answers(&mut app), [SEEN, YES]);
}

#[test]
fn what_came_too_early_does_not_agree() {
    let mut app = connected();
    wants(&mut app, 7, "Study", RESTART);
    pass(&mut app, 0);
    pass(&mut app, 400);
    click(&mut app, Action::Agree);
    press(&mut app, keys::TAB);
    assert_eq!(app.focus, Some(Action::Cancel));
    assert_eq!(answers(&mut app), [SEEN]);
    pass(&mut app, 100);
    click(&mut app, Action::Agree);
    assert_eq!(answers(&mut app), [YES]);
}

#[test]
fn it_waits_behind_another_card_and_goes_when_it_is_over() {
    let mut app = connected();
    app.act(Action::Power);
    wants(&mut app, 7, "Study", RESTART);
    pass(&mut app, 0);
    assert_eq!(answers(&mut app), [SEEN], "at once, the chat does not hang");
    assert_eq!(app.question, Some(Question::Power));
    app.act(Action::Cancel);
    assert_eq!(answers(&mut app), [], "that was the other card");
    pass(&mut app, 0);
    assert_eq!(app.question, Some(Question::Remote));
    // The same again changes nothing.
    wants(&mut app, 7, "Study", RESTART);
    assert_eq!(answers(&mut app), []);
    // Nobody answered in time.
    app.device(DevicesEvent::RemoteQuestion(None));
    assert_eq!(app.question, None);
    pass(&mut app, 0);
    assert_eq!((app.question, answers(&mut app)), (None, vec![]));
    // The next one is another card, so it begins again.
    wants(&mut app, 8, "Study", RESTART);
    pass(&mut app, 0);
    pass(&mut app, 500);
    wants(&mut app, 9, "Attic", RESTART);
    pass(&mut app, 0);
    assert!(all_text(&mut app).contains("May Attic restart"));
    click(&mut app, Action::Agree);
    let seen = [(8, RemoteAnswer::Seen), (9, RemoteAnswer::Seen)];
    assert_eq!(answers(&mut app), seen);
    app.devices_lost();
    assert_eq!((app.question, answers(&mut app)), (None, vec![]));
}

#[test]
fn it_does_not_mix_with_a_question_of_automation() {
    let mut app = asked();
    app.devices_connected();
    wants(&mut app, 7, "Study", RESTART);
    pass(&mut app, 500);
    assert_eq!(app.question, Some(Question::Automation));
    click(&mut app, Action::Agree);
    let effects = app.take_effects();
    let agreed = DevicesRequest::Answer {
        number: 5,
        agreed: true,
    };
    assert!(effects.contains(&Effect::Devices(agreed)));
    let answer = RemoteAnswer::Yes;
    let wrong = DevicesRequest::AnswerRemote { number: 7, answer };
    assert!(!effects.contains(&Effect::Devices(wrong)));
    pass(&mut app, 0);
    assert_eq!(app.question, Some(Question::Remote));
    app.device(DevicesEvent::Question(Some(thing(6, "heater", true))));
    pass(&mut app, 500);
    click(&mut app, Action::Agree);
    let effects = app.take_effects();
    let right = DevicesRequest::AnswerRemote { number: 7, answer };
    assert!(effects.contains(&Effect::Devices(right)));
    assert_eq!(answers_of_automation(&mut app), []);
}

#[test]
fn somebody_here_agrees_that_another_computer_operates_this_one() {
    const OPERATE: RemoteWish = RemoteWish::Session(What::Operate);
    for (from, expected) in [
        ("Study", "May Study operate this computer?"),
        (
            "",
            "May the EvolOS that started the unit operate this computer?",
        ),
    ] {
        let mut app = connected();
        wants(&mut app, 7, from, OPERATE);
        assert_eq!(answers(&mut app), [SEEN]);
        pass(&mut app, 0);
        let text = all_text(&mut app);
        for part in [
            expected,
            "It sees this screen and can do everything that you can do here.",
            "Agree only if you expect this.",
            "Yes, this time",
        ] {
            assert!(text.contains(part), "{text}");
        }
    }
    for (action, answer) in [(Action::Agree, YES), (Action::Cancel, NO)] {
        let mut app = with_card(OPERATE);
        app.take_effects();
        click(&mut app, action);
        assert_eq!(answers(&mut app), [answer]);
    }
}

#[test]
fn somebody_here_agrees_that_another_computer_sees_the_screen() {
    const SEE: RemoteWish = RemoteWish::Session(What::See);
    for (from, expected) in [
        ("Study", "May Study see this screen?"),
        ("", "May the EvolOS that started the unit see this screen?"),
    ] {
        let mut app = connected();
        wants(&mut app, 7, from, SEE);
        pass(&mut app, 0);
        let text = all_text(&mut app);
        assert!(text.contains(expected), "{text}");
        for part in [
            "It sees everything that you see here, until you stop it.",
            "Agree only if you expect this.",
            "Yes, this time",
        ] {
            assert!(text.contains(part), "{text}");
        }
    }
    let mut app = with_card(SEE);
    click(&mut app, Action::Agree);
    assert_eq!(answers(&mut app), [SEEN, YES]);
    let mut app = with_card(SEE);
    press(&mut app, keys::ENTER);
    assert_eq!(answers(&mut app), [SEEN, NO], "nobody agrees by mistake");
    let mut app = with_card(SEE);
    click(&mut app, Action::Cancel);
    assert_eq!(answers(&mut app), [SEEN, NO]);
}

#[test]
fn a_restart_is_announced_and_then_happens() {
    let mut app = connected();
    restarts(&mut app, 7, "Study", 5);
    assert_eq!(answers(&mut app), [SEEN]);
    let expected = [
        "Study restarts this computer in 5 seconds. What is not saved gets lost.",
        "in 4 seconds.",
        "in 3 seconds.",
        "in 2 seconds.",
        "Study restarts this computer now. What is not saved gets lost.",
    ];
    let start = app.now;
    for part in expected {
        let text = all_text(&mut app);
        assert!(text.contains(part), "{text}");
        assert_eq!(does(&mut app), []);
        let rest = app.rest().expect("it counts");
        assert!(rest <= Duration::from_secs(1) && !rest.is_zero());
        app.tick(app.now + rest);
    }
    assert_eq!(app.now, start + Duration::from_secs(5));
    let restart = Effect::Manager(ToManager::RestartFromAfar);
    assert_eq!(does(&mut app), slice(&restart));
    app.tick(app.now + Duration::from_secs(5));
    assert_eq!(does(&mut app), [], "once");
    assert!(!all_text(&mut app).contains("restarts this computer"));
}

/// It covers everything else, and nobody sees another view before it is answered.
#[test]
fn a_restart_is_also_announced_above_the_question_for_the_passphrase() {
    for state in [KeysState::Unknown, KeysState::Locked] {
        let mut app = connected();
        app.unlock = Unlock::waiting();
        app.setup.keys(KeysEvent::State(state));
        app.tick(app.now);
        assert!(app.unlock.is_open());
        restarts(&mut app, 7, "Study", 5);
        assert_eq!(answers(&mut app), [SEEN]);
        let text = all_text(&mut app);
        assert!(text.contains("Study restarts this computer in 5"), "{text}");
        app.tick(app.now + Duration::from_secs(5));
        assert_eq!(
            does(&mut app),
            [Effect::Manager(ToManager::RestartFromAfar)]
        );
    }
}

fn slice(effect: &Effect) -> Vec<Effect> {
    vec![effect.clone()]
}

/// Whatever the person does and whatever ends, always means always.
#[test]
fn nothing_stops_an_announced_restart() {
    let mut app = connected();
    restarts(&mut app, 7, "", 5);
    let text = all_text(&mut app);
    let expected = "The EvolOS that started the unit restarts this computer in 5 seconds.";
    assert!(text.contains(expected), "{text}");
    app.act(Action::Power);
    assert!(all_text(&mut app).contains(expected), "above a card");
    press(&mut app, keys::ESCAPE);
    write(&mut app, "hello");
    app.act(Action::OpenDevices);
    app.tick(app.now + Duration::from_millis(2500));
    app.devices_lost();
    // A second one does not make it later.
    restarts(&mut app, 8, "Attic", 5);
    let text = all_text(&mut app);
    assert!(text.contains("in 3 seconds."), "{text}");
    // A new chat would not know of it.
    app.manager(FromManager::MayReplace { chat: false });
    assert_eq!(does(&mut app), []);
    app.tick(app.now + Duration::from_millis(2500));
    let restart = Effect::Manager(ToManager::RestartFromAfar);
    assert_eq!(does(&mut app), slice(&restart));
}

/// Whoever asks wants to know that the chat still works.
#[test]
fn each_question_how_it_is_gets_an_answer() {
    let mut app = connected();
    assert_eq!(states(&mut app), [], "it was said already");
    for _ in 0..2 {
        app.device(DevicesEvent::AskState);
        assert_eq!(states(&mut app).len(), 1);
        assert_eq!(states(&mut app), []);
    }
}

#[test]
fn a_new_version_is_installed_as_the_button_here_does() {
    let available = || UpdateState::Available {
        version: "0.8.0".into(),
        bytes: 1,
    };
    let install = DevicesEvent::Update(UpdateRequest::Install);
    let mut app = connected();
    app.updates(available());
    app.take_effects();
    app.device(install.clone());
    assert_eq!(does(&mut app), [asks(UpdateRequest::Install)]);
    app.updates(available());
    assert_eq!(does(&mut app), [], "once");
    // Nobody here has looked for one yet, or not for a while.
    let offline = UpdateState::Failed(UpdateProblem::Offline);
    for old in [UpdateState::Unknown, UpdateState::Newest, offline] {
        let mut app = connected();
        app.updates(old);
        app.take_effects();
        app.device(install.clone());
        assert_eq!(does(&mut app), [asks(UpdateRequest::Check)]);
        app.updates(UpdateState::Checking);
        app.device(install.clone());
        assert_eq!(does(&mut app), []);
        app.updates(available());
        assert_eq!(does(&mut app), [asks(UpdateRequest::Install)]);
        app.updates(available());
        assert_eq!(does(&mut app), []);
    }
}

/// Later, a person who only looks for a new version must not get it.
#[test]
fn an_order_for_a_new_version_does_not_wait_for_ever() {
    let available = || UpdateState::Available {
        version: "0.8.0".into(),
        bytes: 1,
    };
    let ends: [fn(&mut App); 4] = [
        |app| app.updates(UpdateState::Newest),
        |app| app.updates(UpdateState::Failed(UpdateProblem::Offline)),
        |app| app.tick(app.now + LOOKS),
        |app| app.updates_connected(),
    ];
    for end in ends {
        let mut app = connected();
        app.device(DevicesEvent::Update(UpdateRequest::Install));
        assert_eq!(does(&mut app), [asks(UpdateRequest::Check)]);
        end(&mut app);
        app.take_effects();
        app.updates(available());
        assert_eq!(does(&mut app), []);
    }
}

#[test]
fn the_state_is_told_after_each_connection_and_each_change() {
    let mut app = started();
    assert_eq!(states(&mut app), [], "nobody is there");
    app.tick(Duration::from_secs(100));
    app.devices_connected();
    let fine = PcState {
        update: UpdateState::Unknown,
        failed: vec![],
        seconds: 100,
        comes_back: true,
    };
    assert_eq!(states(&mut app), slice_of(&fine));
    app.tick(Duration::from_secs(200));
    assert_eq!(states(&mut app), [], "the time is no change");
    let failed = |name: &str, index| FromManager::Cell {
        index,
        cell: evolos_protocol::CellInfo {
            state: CellState::Failed,
            name: name.into(),
            restarts: 3,
            rights: String::new(),
            talks_to: String::new(),
        },
    };
    app.manager(failed("model", 2));
    let broken = PcState {
        failed: vec!["model".into()],
        seconds: 200,
        ..fine
    };
    assert_eq!(states(&mut app), slice_of(&broken));
    // A new cell knows nothing, and a dead one hears nothing.
    app.devices_lost();
    app.updates(UpdateState::Newest);
    assert_eq!(states(&mut app), []);
    app.devices_connected();
    let newest = PcState {
        update: UpdateState::Newest,
        ..broken
    };
    assert_eq!(states(&mut app), slice_of(&newest));
    for number in 0..100 {
        app.manager(failed(&number.to_string(), 3 + number));
    }
    assert_eq!(states(&mut app)[0].failed.len(), MOST_FAILED);
}

fn slice_of(state: &PcState) -> Vec<PcState> {
    vec![state.clone()]
}

#[test]
fn a_version_that_loads_is_told_once_for_each_percent() {
    let mut app = connected();
    let mut told = 0;
    for done in 0..=1000 {
        app.updates(UpdateState::Loading {
            version: "0.8.0".into(),
            done: done * 1000,
            bytes: 1_000_000,
            is_waiting: false,
        });
        told += states(&mut app).len();
    }
    assert_eq!(told, 101);
}

#[test]
fn it_says_when_it_cannot_come_back_by_itself() {
    let line = |wireless, has_address: bool| NetworkState {
        stage: NetworkStage::Online,
        card: Some(NetworkCard {
            vendor: 1,
            device: 1,
            wireless,
            has_driver: true,
        }),
        hardware_address: None,
        automatic: true,
        address: has_address.then_some(Address {
            ip: Ipv4Addr::new(192, 0, 2, 7),
            prefix: 24,
        }),
        router: None,
        names: None,
        speed: None,
        problem: None,
    };
    let (cable, wifi, unplugged) = (line(false, true), line(true, true), line(false, false));
    let (open, protected) = (Safety::Open, Safety::Wpa2);
    let keeps = |app: &mut App, it| app.settings(SettingsEvent::KeepsWifi(it));
    for (lines, safety, keeps_wifi, comes_back) in [
        // Nothing can be kept without a stick, or on one from before.
        (
            vec![wifi.clone(), unplugged.clone()],
            protected,
            false,
            false,
        ),
        (vec![wifi.clone()], Safety::Wpa3, false, false),
        (vec![wifi.clone(), unplugged.clone()], protected, true, true),
        (vec![wifi.clone()], Safety::Wpa3, true, true),
        // Each start asks a person again before it joins one.
        (vec![wifi.clone(), unplugged], open, true, false),
        (vec![wifi.clone(), cable.clone()], open, false, true),
        (vec![wifi, cable], protected, false, true),
    ] {
        let mut app = connected();
        keeps(&mut app, keeps_wifi);
        app.setup.network = lines;
        app.wifi(WifiEvent::State {
            state: WifiState::Joined {
                name: "Home".into(),
                signal: -50,
                safety,
                for_devices: ForDevices::Fits,
            },
            looking: false,
        });
        let told = states(&mut app);
        let last = told.last().is_none_or(|state| state.comes_back);
        assert_eq!(last, comes_back);
        app.wifi_lost();
        let told = states(&mut app);
        assert!(told.last().is_none_or(|state| state.comes_back));
    }
}

/// Its managers can be in either network, so a cable only helps in the same one.
#[test]
fn a_cable_into_another_network_does_not_bring_it_back() {
    let line = |wireless, third, router| NetworkState {
        stage: NetworkStage::Online,
        card: Some(NetworkCard {
            vendor: 1,
            device: 1,
            wireless,
            has_driver: true,
        }),
        hardware_address: None,
        automatic: true,
        address: Some(Address {
            ip: Ipv4Addr::new(192, 0, third, if wireless { 7 } else { 8 }),
            prefix: 24,
        }),
        router: Some(Ipv4Addr::new(192, 0, third, router)),
        names: None,
        speed: None,
        problem: None,
    };
    let (wifi, same) = (line(true, 2, 1), line(false, 2, 1));
    let (other, twin) = (line(false, 3, 1), line(false, 2, 9));
    for (cables, comes_back) in [
        (vec![same.clone()], true),
        (vec![other.clone()], false),
        // It gives out the same addresses, but another router leads out of it.
        (vec![twin], false),
        (vec![other, same], true),
    ] {
        let mut app = connected();
        app.setup.network = [vec![wifi.clone()], cables].concat();
        app.wifi(WifiEvent::State {
            state: WifiState::Joined {
                name: "Guests".into(),
                signal: -50,
                safety: Safety::Open,
                for_devices: ForDevices::Fits,
            },
            looking: false,
        });
        let told = states(&mut app);
        let last = told.last().is_none_or(|state| state.comes_back);
        assert_eq!(last, comes_back);
    }
}

/// The password goes from the cell `wifi` through the keys to the storage.
#[test]
fn it_comes_back_only_while_somebody_can_keep_the_password() {
    let mut app = connected();
    app.settings(SettingsEvent::KeepsWifi(true));
    app.wifi(WifiEvent::State {
        state: WifiState::Joined {
            name: "Home".into(),
            signal: -50,
            safety: Safety::Wpa2,
            for_devices: ForDevices::Fits,
        },
        looking: false,
    });
    assert_eq!(states(&mut app), [], "nothing to worry about");
    let index = app.cells.len() as u8;
    let keys = |state| FromManager::Cell {
        index,
        cell: evolos_protocol::CellInfo {
            state,
            name: "keys".into(),
            restarts: 3,
            rights: String::new(),
            talks_to: String::new(),
        },
    };
    for (event, comes_back) in [(CellState::Failed, false), (CellState::Running, true)] {
        app.manager(keys(event));
        assert_eq!(states(&mut app)[0].comes_back, comes_back);
    }
    // The storage crashed, and the new one finds no stick.
    app.settings_connected();
    assert!(!states(&mut app)[0].comes_back);
    app.settings(SettingsEvent::KeepsWifi(true));
    assert!(states(&mut app)[0].comes_back);
}

#[test]
fn the_card_and_the_notice_fit_on_every_screen() {
    for (width, height) in [(1366, 768), (400, 480), (320, 200)] {
        let mut app = with_card(RESTART);
        app.window(WindowEvent::Surface { width, height });
        pass(&mut app, 0);
        pass(&mut app, 500);
        press(&mut app, keys::TAB);
        app.view();
        click(&mut app, Action::Agree);
        assert_eq!(answers(&mut app), [SEEN, YES], "{width}");
        restarts(&mut app, 8, &"a long name ".repeat(3), 5);
        let text = all_text(&mut app);
        assert!(text.contains("in 5 seconds."), "{text}");
    }
}
