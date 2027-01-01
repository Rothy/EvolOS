use super::*;
use crate::state::tests::{SIZES, Screen, walk};
use alloc::vec;
use evolos_protocol::{ForDevices, Key, MAX_NETWORK_NAME, keys};

const PASSWORD: Action = Action::Write(Field::WifiPassword);

fn network(name: &str, signal: i8, safety: Safety) -> WifiNetwork {
    WifiNetwork {
        name: name.into(),
        signal,
        safety,
        known: false,
    }
}

pub(crate) fn nearby() -> Vec<WifiNetwork> {
    vec![
        network("Lighthouse", -48, Safety::Wpa3),
        network("Harbour", -66, Safety::Wpa2),
        network("Cafe", -70, Safety::Open),
        network("Old router", -75, Safety::Broken),
        network("Office", -80, Safety::Company),
        network("Odd", -85, Safety::Unknown),
    ]
}

fn state(state: WifiState) -> WifiEvent {
    WifiEvent::State {
        state,
        looking: false,
    }
}

fn list(networks: Vec<WifiNetwork>) -> WifiEvent {
    WifiEvent::Networks {
        networks,
        last: true,
    }
}

fn failed(name: &str, problem: WifiProblem) -> WifiEvent {
    state(WifiState::Failed {
        name: name.into(),
        problem,
    })
}

pub(crate) fn joined(name: &str) -> WifiEvent {
    state(WifiState::Joined {
        name: name.into(),
        signal: -50,
        safety: Safety::Wpa2,
        for_devices: ForDevices::Fits,
    })
}

pub(crate) fn with(networks: Vec<WifiNetwork>) -> Screen {
    let mut screen = Screen::full();
    screen.setup.wifi(state(WifiState::Idle));
    screen.setup.wifi(list(networks));
    screen.open(Section::Network);
    assert_eq!(screen.caused(), [Effect::Wifi(WifiRequest::Look)]);
    screen
}

fn join(name: &str, key: WifiKey) -> Effect {
    let name = name.into();
    Effect::Wifi(WifiRequest::Join { name, key })
}

#[test]
fn a_password_leads_into_a_network() {
    let mut screen = with(nearby());
    screen.click(Action::ChooseWifi(1));
    assert_eq!(screen.setup.focus, Some(PASSWORD));
    assert!(!screen.is_shown(Action::JoinWifi), "there is no password");
    screen.write("open sesame");
    assert!(screen.is_shown(Action::JoinWifi));
    screen.press(keys::ENTER);
    let key = WifiKey::Password("open sesame".into());
    assert_eq!(screen.caused(), [join("Harbour", key)]);
    assert!(screen.setup.wifi.password.text().is_empty());
    assert!(!screen.is_shown(PASSWORD));
    let connecting = Some((Tone::Info, "Connecting"));
    assert_eq!(screen.setup.wifi.badge("Harbour"), connecting);

    screen.setup.wifi(joined("Harbour"));
    assert!(!screen.is_shown(Action::ChooseWifi(1)));
    screen.click(Action::LeaveWifi);
    assert_eq!(screen.caused(), [Effect::Wifi(WifiRequest::Leave)]);
}

/// It goes at once, so whoever is far away reads it beside the button.
#[test]
fn whoever_operates_this_computer_reads_what_disconnecting_does() {
    let text = "Without a cable, nobody can do that from elsewhere.";
    let mut screen = with(nearby());
    screen.is_operated = true;
    assert!(!screen.text().contains(text), "there is nothing to leave");
    screen.setup.wifi(joined("Harbour"));
    assert!(screen.text().contains(text));
    screen.is_operated = false;
    assert!(!screen.text().contains(text));
}

#[test]
fn the_field_is_in_view_on_a_small_screen() {
    for size in [(800, 600), (320, 200)] {
        let mut screen = with(nearby());
        screen.size = size;
        screen.click(Action::ChooseWifi(1));
        let area = screen.setup.scroll.area;
        let field = screen.setup.hits.iter().find(|hit| hit.1 == PASSWORD);
        let (field, _) = field.expect("the field is drawn");
        assert!(area.contains((field.x + 1, field.y + 1)), "{size:?}");
        assert!(area.contains((field.x + 1, field.bottom() - 1)), "{size:?}");
    }
}

#[test]
fn a_fast_person_writes_into_the_field() {
    let mut screen = with(nearby());
    screen.setup.act(Action::ChooseWifi(1));
    let space = Key {
        usage: keys::SPACE,
        ..Key::default()
    };
    let layout = screen.setup.layout;
    assert_eq!(screen.setup.key(&mut screen.fonts, space, layout), None);
    assert_eq!(screen.setup.wifi.password.text(), " ");
}

#[test]
fn nothing_prints_or_keeps_a_password() {
    let start = |screen: &mut Screen| {
        screen.click(Action::ChooseWifi(1));
        screen.write("sesame");
        assert_eq!(screen.setup.wifi.password.text(), "sesame");
    };
    let mut screen = with(nearby());
    start(&mut screen);
    screen.click(Action::JoinWifi);
    let effects = screen.caused();
    assert_eq!(effects.len(), 1);
    assert!(!format!("{effects:?}").contains("sesame"));

    let ways: [fn(&mut Screen); 6] = [
        |screen| screen.open(Section::Network),
        |screen| {
            screen.click(Action::Open(Section::Zone));
        },
        |screen| {
            screen.click(Action::ChooseWifi(0));
        },
        |screen| {
            screen.click(Action::ChooseWifi(1));
        },
        |screen| screen.setup.wifi(state(WifiState::NoCard)),
        |screen| screen.setup.wifi_lost(),
    ];
    for (number, leave) in ways.into_iter().enumerate() {
        let mut screen = with(nearby());
        start(&mut screen);
        leave(&mut screen);
        assert!(screen.setup.wifi.password.text().is_empty(), "{number}");
    }
}

#[test]
fn a_wrong_password_is_asked_for_again() {
    let mut known = nearby();
    known[1].known = true;
    for (networks, name) in [(nearby(), "typed"), (known, "from the file")] {
        let mut screen = with(networks);
        screen.setup.focus = None;
        screen
            .setup
            .wifi(failed("Harbour", WifiProblem::WrongPassword));
        screen.draw();
        assert_eq!(screen.setup.focus, Some(PASSWORD), "{name}");
        assert!(screen.setup.wifi.is_wrong);
        screen.write("sesame");
        assert!(!screen.setup.wifi.is_wrong, "it is a new one");
        screen.press(keys::ENTER);
        let key = WifiKey::Password("sesame".into());
        assert_eq!(screen.caused(), [join("Harbour", key)]);
        screen
            .setup
            .wifi(failed("Harbour", WifiProblem::WrongPassword));
        assert!(screen.is_shown(PASSWORD), "the same answer counts again");
    }
}

#[test]
fn a_wrong_password_does_not_interrupt() {
    let mut screen = with(nearby());
    screen.click(Action::ChooseWifi(0));
    screen.write("half");
    screen
        .setup
        .wifi(failed("Harbour", WifiProblem::WrongPassword));
    screen.draw();
    assert!(screen.setup.wifi.is_chosen("Lighthouse"));
    assert_eq!(screen.setup.wifi.password.text(), "half");
}

#[test]
fn an_open_network_needs_a_clear_yes() {
    let mut screen = with(nearby());
    screen.click(Action::ChooseWifi(2));
    assert_eq!(screen.setup.focus, Some(Action::Cancel));
    screen.press(keys::ENTER);
    assert_eq!(screen.caused(), [], "holding Enter must not confirm");
    screen.click(Action::ChooseWifi(2));
    screen.click(Action::Agree);
    assert_eq!(screen.caused(), [join("Cafe", WifiKey::Nothing)]);
}

#[test]
fn a_known_network_needs_no_password() {
    let mut networks = nearby();
    networks[0].known = true;
    networks[2].known = true;
    let mut screen = with(networks);
    for (place, name) in [(0, "Lighthouse"), (2, "Cafe")] {
        screen.click(Action::ChooseWifi(place));
        assert_eq!(screen.caused(), [join(name, WifiKey::Known)]);
    }
}

#[test]
fn nobody_joins_a_network_that_is_not_safe() {
    let mut screen = with(nearby());
    for place in 3..6 {
        screen.click(Action::ChooseWifi(place));
        assert!(!screen.is_shown(PASSWORD));
        assert!(!screen.is_shown(Action::JoinWifi));
        screen.setup.act(Action::JoinWifi);
        assert_eq!(screen.caused(), []);
        screen.click(Action::ChooseWifi(place));
        assert!(screen.setup.wifi.chosen.is_none(), "it closes again");
    }
}

#[test]
fn a_new_list_does_not_change_what_a_key_means() {
    let mut screen = with(nearby());
    screen.setup.focus = Some(Action::ChooseWifi(1));
    let mut networks = nearby();
    networks.reverse();
    let rest = networks.split_off(3);
    screen.setup.wifi(WifiEvent::Networks {
        networks,
        last: false,
    });
    screen.draw();
    assert_eq!(screen.setup.focus, Some(Action::ChooseWifi(1)));
    screen.setup.wifi(list(rest));
    screen.draw();
    assert_eq!(screen.setup.focus, Some(Action::ChooseWifi(4)));
    screen.press(keys::ENTER);
    assert!(screen.setup.wifi.is_chosen("Harbour"));

    screen.write("half");
    screen.setup.wifi(list(vec![nearby().remove(0)]));
    screen.draw();
    assert_eq!(screen.setup.focus, Some(PASSWORD));
    assert_eq!(screen.setup.wifi.password.text(), "half");
    let names: Vec<&str> = screen.setup.wifi.shown().map(|it| &*it.name).collect();
    assert_eq!(
        names,
        ["Lighthouse", "Harbour"],
        "it only seems out of reach"
    );

    let imitation = network("Harbour", -40, Safety::Open);
    screen.setup.wifi(list(vec![imitation]));
    assert!(
        !screen.is_shown(PASSWORD),
        "nobody types it for another one"
    );
}

#[test]
fn only_a_card_shows_networks() {
    let mut screen = Screen::full();
    screen.open(Section::Network);
    assert_eq!(screen.caused(), []);
    assert!(!screen.is_shown(Action::LookForWifi));
    screen.setup.wifi(state(WifiState::Idle));
    assert_eq!(screen.caused(), [Effect::Wifi(WifiRequest::Look)]);
    screen.setup.wifi(list(nearby()));
    screen.click(Action::ChooseWifi(2));
    screen
        .setup
        .wifi(state(WifiState::Broken("stopped".into())));
    screen.draw();
    assert_eq!(screen.setup.question, None);
    assert!(!screen.is_shown(Action::LookForWifi));
    assert!(!screen.is_shown(Action::ChooseWifi(0)));
    screen.setup.act(Action::LookForWifi);
    screen.setup.act(Action::ChooseWifi(0));
    assert_eq!(screen.caused(), []);
}

#[test]
fn it_looks_once_at_a_time() {
    let mut screen = with(nearby());
    screen.setup.wifi(WifiEvent::State {
        state: WifiState::Idle,
        looking: true,
    });
    assert!(!screen.is_shown(Action::LookForWifi));
    screen.setup.wifi(state(WifiState::Idle));
    screen.click(Action::LookForWifi);
    assert_eq!(screen.caused(), [Effect::Wifi(WifiRequest::Look)]);
}

#[test]
fn the_list_has_an_end() {
    let mut screen = with(Vec::new());
    for number in 0..200 {
        let name = format!("{number}");
        screen.setup.wifi(WifiEvent::Networks {
            networks: vec![network(&name, -50, Safety::Wpa2); 16],
            last: false,
        });
    }
    screen.setup.wifi(list(Vec::new()));
    assert_eq!(screen.setup.wifi.networks.len(), MAX_NETWORKS);
}

#[test]
fn it_works_without_a_mouse() {
    let mut screen = with(nearby());
    for _ in 0..40 {
        if screen.setup.focus == Some(Action::ChooseWifi(1)) {
            break;
        }
        screen.press(keys::TAB);
    }
    assert_eq!(screen.setup.focus, Some(Action::ChooseWifi(1)));
    screen.press(keys::SPACE);
    screen.write("sesame");
    screen.press(keys::TAB);
    assert_eq!(screen.setup.focus, Some(Action::JoinWifi));
    screen.press(keys::ENTER);
    assert_eq!(screen.caused().len(), 1);
}

#[test]
fn any_state_fits_on_any_screen() {
    let names = [
        "",
        " ",
        "Lighthouse",
        &"W".repeat(MAX_NETWORK_NAME),
        "\u{202e}\u{0}\n",
        "\u{1f3e0}\u{5bb6}",
    ];
    let problems = [
        WifiProblem::NotFound,
        WifiProblem::WrongPassword,
        WifiProblem::Refused(u16::MAX),
        WifiProblem::NoAnswer,
        WifiProblem::Unsafe,
    ];
    let mut screen = with(nearby());
    for name in names {
        let mut networks = nearby();
        networks.insert(0, network(name, i8::MIN, Safety::Wpa2));
        networks.push(network(name, i8::MAX, Safety::Open));
        screen.setup.wifi(list(networks));
        let mut states = vec![
            state(WifiState::Idle),
            state(WifiState::Joining(name.into())),
            joined(name),
        ];
        states.extend(problems.map(|problem| failed(name, problem)));
        for event in states {
            screen.setup.wifi(event);
            walk(&mut screen);
        }
    }
    for size in SIZES {
        screen.size = size;
        for place in 0..9 {
            screen.open(Section::Network);
            screen.setup.act(Action::ChooseWifi(place));
            screen.draw();
            screen.press(keys::TAB);
        }
    }
    screen.setup.wifi(state(WifiState::Broken("W".repeat(900))));
    walk(&mut screen);
}

/// What the AI does with the name of a network is what a person does with its button.
#[test]
fn a_network_is_chosen_by_its_name() {
    let mut screen = with(nearby());
    for (name, exact) in [("Harbour", "Harbour"), ("old router", "Old router")] {
        let (network, shown) = screen.setup.wifi_called(name).unwrap();
        assert_eq!((network.as_str(), shown.as_str()), (exact, exact));
    }
    for _ in 0..2 {
        assert_eq!(screen.setup.choose_wifi_called("Harbour"), Ok(()));
        assert!(screen.is_shown(PASSWORD), "a second time does not close it");
    }
    assert_eq!(screen.caused(), [], "the person types the password");
    assert!(screen.setup.choose_wifi_called("Gone").is_err());

    assert_eq!(screen.setup.choose_wifi_called("Cafe"), Ok(()));
    assert_eq!(screen.caused(), [], "without a password, a person agrees");

    screen.setup.wifi(joined("Harbour"));
    let why = screen.setup.wifi_called("Harbour").unwrap_err();
    assert!(why.contains("already"), "{why}");
}

/// A model can read the answer, and it does not have to know what is nearby.
#[test]
fn no_answer_names_the_networks_nearby() {
    let mut screen = with(vec![
        network("Harbour 1", -48, Safety::Wpa3),
        network("Harbour 2", -66, Safety::Wpa2),
    ]);
    for (name, text) in [("harbour", "Several networks"), ("Lake", "looks again")] {
        let why = screen.setup.wifi_called(name).unwrap_err();
        assert!(why.contains(text), "{why}");
        assert!(!why.contains("Harbour"), "{why}");
    }
    assert!(screen.setup.wifi_called("").is_err());
    let mut without = Screen::full();
    let why = without.setup.wifi_called("Harbour").unwrap_err();
    assert!(why.contains("no Wi-Fi card"), "{why}");
}
