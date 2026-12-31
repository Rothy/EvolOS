//! From the cable to the first value: what the card says, and what leaves the chat.

use super::*;
use crate::{
    app::{Action, Effect, tests::*},
    automation::tests::{self as automation, pass},
    devices::tests::info,
};
use evolos_automation_view::Action as ThingChange;
use evolos_device::{Change, NetworkStatus};
use evolos_devices_view::access;
use evolos_protocol::{
    AutomationEvent, Contact, DevicesRequest, DevicesState, KeyFileFault, KeysRequest, ManagerInfo,
    Measured, Plugged, PluggedState, Safety, Sensor, ThingId, Watched, WifiEvent, keys,
};
use evolos_setup::{Effect as Request, Section};
use std::{boxed::Box, format, vec};

pub(crate) const PORT: u32 = 4;
pub(crate) const NEW: PublicKey = PublicKey([9; 32]);
/// Easy to find, wherever it would turn up.
const PASSWORD: &str = "horse battery";

pub(crate) fn thermometer(number: u32) -> Met {
    let measured = |what: &str, unit: &str| Measured {
        what: what.into(),
        unit: unit.into(),
    };
    Met {
        port: PORT,
        number,
        known: None,
        measures: vec![measured("temperature", "°C"), measured("humidity", "%")],
        steers: false,
        network: NetworkStatus {
            kept: None,
            link: Link::Off,
            change: Change::None,
        },
        beside_input: false,
    }
}

fn light_sensor() -> Met {
    let light = Measured {
        what: "light".into(),
        unit: "lx".into(),
    };
    Met {
        measures: vec![light],
        ..thermometer(1)
    }
}

pub(crate) fn connected(met: Met, name: &str) -> Met {
    Met {
        network: NetworkStatus {
            link: Link::Connected {
                name: name.try_into().unwrap(),
                addresses: Default::default(),
                signal: -50,
            },
            ..met.network
        },
        ..met
    }
}

pub(crate) fn tell_keys(app: &mut App, names: &[&str], state: KeysState) {
    let networks = names.iter().map(|name| KnownWifi {
        name: name.trim_end_matches('*').into(),
        is_own: name.ends_with('*'),
    });
    app.keys(KeysEvent::Networks {
        first: true,
        networks: networks.collect(),
        last: true,
    });
    app.keys(KeysEvent::State(state));
}

/// Everything runs, and nothing is plugged in.
pub(crate) fn ready_for(names: &[&str], state: KeysState) -> App {
    let mut app = started();
    app.tick(Duration::from_secs(100));
    app.automation_connected();
    app.automation(AutomationEvent::Devices(DevicesState::Active));
    tell_keys(&mut app, names, state);
    app.take_effects();
    app
}

pub(crate) fn plugged() -> DevicesEvent {
    DevicesEvent::Plugged(Plugged {
        port: PORT,
        name: "USB serial".into(),
        state: PluggedState::Embedded {
            name: "evolos".into(),
            chip: "ESP32-C3".into(),
            firmware: "0.9.1".into(),
            id: [1; 6],
        },
    })
}

/// The device says this, and its card was on the screen for a while.
pub(crate) fn meets(app: &mut App, met: Met) {
    app.device(plugged());
    app.device(DevicesEvent::Met(Box::new(met)));
    settle(app);
}

pub(crate) fn settle(app: &mut App) {
    pass(app, 0);
    pass(app, 600);
}

fn asked_about(met: Met, names: &[&str], state: KeysState) -> App {
    let mut app = ready_for(names, state);
    meets(&mut app, met);
    app
}

/// All words on the screen, without the ends of the lines.
pub(crate) fn texts(app: &mut App) -> String {
    let texts = automation::texts(app);
    let texts: Vec<&str> = texts.iter().map(|text| text.trim()).collect();
    texts.join(" ")
}

#[track_caller]
pub(crate) fn assert_says(app: &mut App, text: &str) {
    let shown = texts(app);
    assert!(shown.contains(text), "{text:?} is not in: {shown}");
}

#[track_caller]
pub(crate) fn assert_silent(app: &mut App, text: &str) {
    let shown = texts(app);
    assert!(!shown.contains(text), "{text:?} is in: {shown}");
}

/// What leaves the chat for the devices and the keys.
pub(crate) fn sent(app: &mut App) -> Vec<Effect> {
    let mut effects = caused(app);
    effects.retain(|effect| matches!(effect, Effect::Devices(_) | Effect::Setup(Request::Keys(_))));
    effects
}

/// The number, the name and the password of the only wish.
#[track_caller]
pub(crate) fn wanted_from_keys(app: &mut App) -> (u32, String, Option<String>) {
    match &sent(app)[..] {
        [Effect::Setup(Request::Keys(KeysRequest::LetDevices { id, name, password }))] => {
            (*id, name.clone(), password.clone())
        }
        other => panic!("{other:?}"),
    }
}

/// The keys let devices have it. Returns the number of the pairing and the Wi-Fi for it.
#[track_caller]
pub(crate) fn lets(app: &mut App) -> (u32, PairWifi) {
    let (id, ..) = wanted_from_keys(app);
    app.keys(KeysEvent::Let { id, is_let: true });
    settle(app);
    pairs(app)
}

#[track_caller]
pub(crate) fn pairs(app: &mut App) -> (u32, PairWifi) {
    match &sent(app)[..] {
        [
            Effect::Devices(
                DevicesRequest::Pair { id, port, wifi, .. }
                | DevicesRequest::Rejoin { id, port, wifi, .. },
            ),
        ] => {
            assert_eq!(*port, PORT);
            (*id, wifi.clone())
        }
        other => panic!("{other:?}"),
    }
}

pub(crate) fn is_paired(app: &mut App, id: u32, name: &str) {
    app.device(DevicesEvent::Device(info(NEW, name)));
    app.device(DevicesEvent::Paired { id, device: NEW });
    settle(app);
}

fn fails(app: &mut App, id: u32, problem: PairingProblem) {
    app.device(DevicesEvent::NotPaired { id, problem });
    settle(app);
}

pub(crate) fn sensor(from: &str, what: &str, unit: &str, value: i32) -> AutomationEvent {
    AutomationEvent::Sensor(Sensor {
        id: ThingId {
            owner: [9; 16],
            name: what.into(),
        },
        what: what.into(),
        unit: unit.into(),
        thousandths: Some(value),
        from: from.into(),
        room: None,
        is_asked: what == "temperature",
        what_for: None,
        limit: None,
        watched: Watched::Well,
        proof: None,
        is_quiet: false,
    })
}

pub(crate) fn joined(name: &str, for_devices: ForDevices, safety: Safety) -> WifiEvent {
    WifiEvent::State {
        state: WifiState::Joined {
            name: name.into(),
            signal: -50,
            safety,
            for_devices,
        },
        looking: false,
    }
}

const AGREE: Action = Action::Agree;
const OTHER: Action = Action::Device(Act::OtherWifi);

/// The device joins with the only network of the file.
fn paired(met: Met, name: &str) -> App {
    let mut app = asked_about(met, &["Home"], KeysState::Open);
    click(&mut app, AGREE);
    let (id, _) = lets(&mut app);
    is_paired(&mut app, id, name);
    app
}

#[test]
fn one_yes_pairs_a_thermometer_and_leads_to_its_question() {
    let mut app = asked_about(thermometer(7), &["Home"], KeysState::Open);
    assert_says(&mut app, "Use this device?");
    assert_says(&mut app, "It measures temperature and humidity.");
    assert_says(
        &mut app,
        "It joins your Wi-Fi \"Home\" and keeps its password.",
    );
    assert_eq!(sent(&mut app), [], "nobody has agreed");
    click(&mut app, AGREE);
    let (id, name, password) = wanted_from_keys(&mut app);
    assert_eq!((name.as_str(), password), ("Home", None));
    assert_says(&mut app, "The device joins \"Home\". Leave the cable in.");
    app.keys(KeysEvent::Let {
        id: id + 1,
        is_let: true,
    });
    assert_eq!(sent(&mut app), [], "that was another question");
    app.keys(KeysEvent::Let { id, is_let: true });
    let effects = sent(&mut app);
    let [Effect::Devices(DevicesRequest::Pair { id, .. })] = effects[..] else {
        panic!("{effects:?}");
    };
    let expected = DevicesRequest::Pair {
        id,
        port: PORT,
        name: None,
        wifi: PairWifi::Known("Home".into()),
        met: Some(7),
    };
    assert_eq!(effects, [Effect::Devices(expected)]);
    let step = evolos_protocol::PairingStep::Joining;
    app.device(DevicesEvent::Pairing { id, step });
    is_paired(&mut app, id, "Thermometer");
    assert_says(&mut app, "Thermometer is paired");
    app.automation(sensor("Thermometer", "humidity", "%", 48_000));
    settle(&mut app);
    assert_eq!(app.view, View::Chat, "one with a question can still come");
    app.automation(sensor("Thermometer", "temperature", "°C", 21_500));
    settle(&mut app);
    assert_eq!((app.view, app.question), (View::Automation, None));
    assert_says(&mut app, "What is this for?");
    assert_eq!(app.hint, None, "the password is in the file");
}

#[test]
fn a_light_sensor_ends_on_the_card() {
    let mut app = paired(light_sensor(), "Light sensor");
    app.automation(sensor("Light sensor", "light", "lx", 320_000));
    settle(&mut app);
    pass(&mut app, 3000);
    assert_says(&mut app, "Light sensor works");
    assert_says(&mut app, "It measures 320 lx.");
    assert_eq!(app.view, View::Chat);
    settle(&mut app);
    click(&mut app, Action::Device(Act::Show));
    assert_eq!((app.view, app.question), (View::Devices, None));
    assert_says(&mut app, "Light sensor");
    assert_says(&mut app, "About this device");
}

#[test]
fn a_device_without_a_value_says_so_after_two_minutes() {
    let mut app = paired(thermometer(1), "Thermometer");
    pass(&mut app, 118_000);
    assert_silent(&mut app, "It has not sent a value yet.");
    assert!(
        app.rest()
            .is_some_and(|rest| rest <= Duration::from_secs(2))
    );
    pass(&mut app, 2000);
    settle(&mut app);
    assert_says(&mut app, "It has not sent a value yet.");
    // It can still come.
    app.automation(sensor("Thermometer", "temperature", "°C", 21_500));
    settle(&mut app);
    assert_eq!(app.view, View::Automation);
}

#[test]
fn whoever_does_something_else_only_gets_a_hint() {
    let mut app = asked_about(thermometer(1), &["Home"], KeysState::Open);
    click(&mut app, AGREE);
    let (id, _) = lets(&mut app);
    press(&mut app, keys::ESCAPE);
    assert_eq!(app.question, None);
    assert_eq!(sent(&mut app), [], "the pairing goes on");
    app.show(View::Tasks);
    is_paired(&mut app, id, "Thermometer");
    app.automation(sensor("Thermometer", "temperature", "°C", 21_500));
    settle(&mut app);
    assert_eq!((app.view, app.question), (View::Tasks, None));
    assert_eq!(app.hint, Some(("Thermometer is ready.".into(), false)));

    // Without a value, it says that.
    let mut app = asked_about(thermometer(1), &["Home"], KeysState::Open);
    click(&mut app, AGREE);
    let (id, _) = lets(&mut app);
    is_paired(&mut app, id, "Thermometer");
    press(&mut app, keys::ESCAPE);
    pass(&mut app, 121_000);
    let late = "Thermometer is paired, but it has not sent a value yet.";
    assert_eq!(app.hint, Some((late.into(), true)));
    assert_eq!(app.question, None);
}

#[test]
fn a_hidden_card_comes_back_with_a_problem() {
    let mut app = asked_about(thermometer(1), &["Home"], KeysState::Open);
    click(&mut app, AGREE);
    let (id, _) = lets(&mut app);
    press(&mut app, keys::ESCAPE);
    app.show(View::Tasks);
    let problem = PairingProblem::Network(NetworkProblem::NotFound);
    fails(&mut app, id, problem);
    assert_eq!(app.question, Some(Question::Device));
    assert_says(
        &mut app,
        "The device does not find \"Home\". Devices use only 2.4 GHz.",
    );
}

#[test]
fn a_device_with_an_output_opens_its_page() {
    let steers = Met {
        steers: true,
        ..thermometer(1)
    };
    let mut app = asked_about(steers, &["Home"], KeysState::Open);
    assert_says(&mut app, "It can switch things. You see them next");
    click(&mut app, AGREE);
    let (id, _) = lets(&mut app);
    app.device(DevicesEvent::Device(info(NEW, "Thermometer")));
    app.device(DevicesEvent::Paired { id, device: NEW });
    settle(&mut app);
    assert_eq!((app.view, app.question), (View::Devices, None));
    assert_says(&mut app, "About this device");
    // The list knows that this port is done.
    app.change_device(evolos_devices_view::Action::Back);
    assert_says(
        &mut app,
        "Paired. You can unplug it and use it over your network.",
    );
}

#[test]
fn a_device_that_is_connected_stays_where_it_is() {
    let met = connected(thermometer(1), "Harbour");
    // It needs nothing from the keys, so nobody has to open them.
    let mut app = asked_about(met, &[], KeysState::Locked);
    assert_says(&mut app, "It stays in the Wi-Fi \"Harbour\".");
    click(&mut app, AGREE);
    assert_eq!(pairs(&mut app).1, PairWifi::Keep);
    assert_says(
        &mut app,
        "EvolOS pairs with the device. Leave the cable in.",
    );
}

#[test]
fn several_networks_are_buttons_and_need_a_yes_as_well() {
    let mut app = asked_about(thermometer(1), &["Garage", "Home"], KeysState::Open);
    assert_says(&mut app, "Which Wi-Fi?");
    assert_says(&mut app, "A Wi-Fi that is not here");
    click(&mut app, Action::Device(Act::Choose(1)));
    settle(&mut app);
    assert_eq!(sent(&mut app), []);
    assert_says(&mut app, "It joins your Wi-Fi \"Home\"");
    click(&mut app, AGREE);
    assert_eq!(lets(&mut app).1, PairWifi::Known("Home".into()));
}

#[test]
fn without_a_file_the_wifi_is_typed_once() {
    let mut app = asked_about(light_sensor(), &[], KeysState::NoFile);
    assert_says(&mut app, "Your Wi-Fi");
    assert_says(&mut app, "until you switch this PC off");
    write(&mut app, "home\n");
    write(&mut app, "short");
    press(&mut app, keys::ENTER);
    assert_says(&mut app, "A Wi-Fi password has 8 to 63 characters.");
    assert_eq!(sent(&mut app), []);
    write(&mut app, "er password\n");
    let (id, name, password) = wanted_from_keys(&mut app);
    assert_eq!(name, "home");
    assert_eq!(password.as_deref(), Some("shorter password"));
    assert!(
        app.arriving.password.letters().is_empty(),
        "nothing keeps it"
    );
    tell_keys(&mut app, &["home*"], KeysState::NoFile);
    app.keys(KeysEvent::Let { id, is_let: true });
    let (id, wifi) = pairs(&mut app);
    assert_eq!(wifi, PairWifi::Known("home".into()));
    is_paired(&mut app, id, "Light sensor");
    app.automation(sensor("Light sensor", "light", "lx", 320_000));
    settle(&mut app);
    pass(&mut app, 3000);
    settle(&mut app);
    assert_says(
        &mut app,
        "EvolOS forgets the Wi-Fi password when you switch",
    );
    click(&mut app, Action::Device(Act::Save));
    assert!(app.view == View::Setup && app.setup.section() == Section::Network);

    // The next one needs no typing.
    app.device(DevicesEvent::Unplugged(PORT));
    app.show(View::Chat);
    meets(&mut app, thermometer(2));
    assert_says(&mut app, "It joins your Wi-Fi \"home\"");
}

#[test]
fn a_thermometer_with_a_typed_password_says_that_it_is_not_saved() {
    let mut app = asked_about(thermometer(1), &["Home*"], KeysState::NoFile);
    click(&mut app, AGREE);
    let (id, _) = lets(&mut app);
    is_paired(&mut app, id, "Thermometer");
    app.automation(sensor("Thermometer", "temperature", "°C", 21_500));
    settle(&mut app);
    assert_eq!(app.view, View::Automation);
    assert!(app.hint.as_ref().unwrap().0.contains("Write \"wifi\""));
}

#[test]
fn a_file_that_nobody_can_read_leads_to_the_fields() {
    let state = KeysState::Unusable(KeyFileFault::Damaged);
    let mut app = asked_about(thermometer(1), &[], state);
    assert_says(
        &mut app,
        "EvolOS cannot read your file of keys. Type the Wi-Fi once.",
    );
    assert!(is_shown(
        &mut app,
        Action::Device(Act::Write(Field::Password))
    ));
}

#[test]
fn closed_keys_open_on_the_card() {
    let mut app = asked_about(thermometer(1), &[], KeysState::Locked);
    let text = "The Wi-Fi is in your file of keys. Open it with your passphrase.";
    assert_says(&mut app, text);
    write(&mut app, "wrong one\n");
    let open = |text: &str| Effect::Setup(Request::Keys(KeysRequest::Open(text.into())));
    assert_eq!(sent(&mut app), [open("wrong one")]);
    assert_says(&mut app, "Opening your keys. This takes a few seconds.");
    press(&mut app, keys::ENTER);
    assert_eq!(sent(&mut app), [], "one after the other");
    app.keys(KeysEvent::WrongPassphrase);
    tell_keys(&mut app, &[], KeysState::Locked);
    assert_says(
        &mut app,
        "That passphrase does not open your keys. Try again.",
    );
    write(&mut app, "right one\n");
    assert_eq!(sent(&mut app), [open("right one")]);
    tell_keys(&mut app, &["Home"], KeysState::Open);
    settle(&mut app);
    assert_says(&mut app, "It joins your Wi-Fi \"Home\"");
    click(&mut app, AGREE);
    assert_eq!(lets(&mut app).1, PairWifi::Known("Home".into()));
}

#[test]
fn the_wifi_of_this_pc_is_proposed_only_if_it_fits() {
    let with = |event: WifiEvent, names: &[&str]| {
        let mut app = ready_for(names, KeysState::Open);
        app.wifi(event);
        meets(&mut app, thermometer(1));
        app
    };
    let fits = joined("Home", ForDevices::Fits, Safety::Wpa2);
    let mut app = with(fits.clone(), &["Garage", "Home"]);
    assert_says(&mut app, "It joins your Wi-Fi \"Home\"");
    let mut app = with(fits, &["Garage"]);
    assert_says(&mut app, "Your Wi-Fi");
    assert_eq!(app.arriving.network.text(), "Home");

    let only_wpa3 = joined("Home", ForDevices::OnlyWpa3, Safety::Wpa3);
    let text = "\"Home\" allows only WPA3, which this device cannot do yet. Choose another";
    let mut app = with(only_wpa3, &["Home"]);
    assert_says(&mut app, text);
    app.arriving.password.set(PASSWORD);
    app.arriving.network.set("Home");
    click(&mut app, AGREE);
    assert_eq!(sent(&mut app), [], "somebody else could have this name");
    assert_says(&mut app, text);

    let unheard = joined("Home", ForDevices::Unheard, Safety::Wpa2);
    let mut app = with(unheard, &["Home"]);
    assert_says(&mut app, "It joins your Wi-Fi \"Home\"");
    assert_says(
        &mut app,
        "EvolOS hears \"Home\" only at 5 GHz. The device may not find it.",
    );

    let open = joined("Cafe", ForDevices::Fits, Safety::Open);
    let mut app = with(open, &["Home"]);
    assert_says(
        &mut app,
        "It joins the Wi-Fi \"Cafe\", which has no password.",
    );
    click(&mut app, AGREE);
    let (_, wifi) = pairs(&mut app);
    assert_eq!(wifi, PairWifi::Typed(access("Cafe", "").unwrap()));
}

#[test]
fn a_wrong_password_is_typed_again() {
    let wrong = PairingProblem::Network(NetworkProblem::Password);
    let mut app = asked_about(thermometer(1), &["Home"], KeysState::Open);
    click(&mut app, AGREE);
    let (id, _) = lets(&mut app);
    fails(&mut app, id, wrong.clone());
    assert_says(
        &mut app,
        "The Wi-Fi \"Home\" did not take the password. Type it again.",
    );
    write(&mut app, "horse battery\n");
    let (_, name, password) = wanted_from_keys(&mut app);
    assert_eq!(
        (name.as_str(), password.as_deref()),
        ("Home", Some(PASSWORD))
    );

    // This PC is in it, so the password is right.
    let mut app = ready_for(&["Home"], KeysState::Open);
    app.wifi(joined("Home", ForDevices::Fits, Safety::Wpa2));
    meets(&mut app, thermometer(1));
    click(&mut app, AGREE);
    let (id, _) = lets(&mut app);
    fails(&mut app, id, wrong);
    assert_says(
        &mut app,
        "This computer is in \"Home\" with the same password, but the device could not join. \
         Move it closer.",
    );
    click(&mut app, AGREE);
    assert_eq!(lets(&mut app).1, PairWifi::Known("Home".into()));
}

#[test]
fn a_device_that_is_not_reached_says_what_can_be_wrong() {
    let mut app = asked_about(thermometer(1), &["Home"], KeysState::Open);
    click(&mut app, AGREE);
    let (id, _) = lets(&mut app);
    let mut away = info(NEW, "Thermometer");
    away.is_connected = false;
    app.device(DevicesEvent::Device(away));
    app.device(DevicesEvent::Paired { id, device: NEW });
    settle(&mut app);
    let text = "The device is in \"Home\", but this computer does not reach it there. A guest \
                Wi-Fi often keeps devices apart.";
    assert_silent(&mut app, text);
    pass(&mut app, 30_000);
    settle(&mut app);
    assert_says(&mut app, text);
    app.device(DevicesEvent::Device(info(NEW, "Thermometer")));
    settle(&mut app);
    assert_silent(&mut app, text);
}

#[test]
fn beside_a_keyboard_no_password_comes_from_the_keys() {
    let beside = Met {
        beside_input: true,
        ..thermometer(1)
    };
    let mut app = asked_about(beside.clone(), &["Home"], KeysState::Open);
    let text = "Plug the device into a port of its own. Then EvolOS can give it your Wi-Fi.";
    assert_says(&mut app, text);
    assert_silent(&mut app, "Home");
    assert!(!is_shown(&mut app, AGREE));
    click(&mut app, OTHER);
    settle(&mut app);
    assert_says(&mut app, "EvolOS does not keep it.");
    write(&mut app, "home\nhorse battery\n");
    let (id, wifi) = pairs(&mut app);
    assert_eq!(wifi, PairWifi::Typed(access("home", PASSWORD).unwrap()));
    assert!(app.arriving.password.letters().is_empty());
    // Nobody has the password any more, so it is typed again.
    fails(
        &mut app,
        id,
        PairingProblem::Network(NetworkProblem::NotFound),
    );
    click(&mut app, AGREE);
    settle(&mut app);
    assert_eq!(sent(&mut app), []);
    assert!(is_shown(
        &mut app,
        Action::Device(Act::Write(Field::Password))
    ));

    // It can stay where it is.
    let mut app = asked_about(connected(beside, "Home"), &[], KeysState::Open);
    click(&mut app, AGREE);
    assert_eq!(pairs(&mut app).1, PairWifi::Keep);

    // The keyboard came while the keys were asked.
    let mut app = asked_about(thermometer(1), &["Home"], KeysState::Open);
    click(&mut app, AGREE);
    let (id, _) = lets(&mut app);
    fails(&mut app, id, PairingProblem::BesideInput);
    assert_says(&mut app, text);
}

#[test]
fn a_known_device_gets_its_wifi_back() {
    let known = Met {
        known: Some(NEW),
        ..thermometer(3)
    };
    let lost = |app: &mut App| {
        let mut away = info(NEW, "Thermometer");
        away.is_connected = false;
        app.device(DevicesEvent::Device(away));
    };
    let mut app = ready_for(&["Home"], KeysState::Open);
    lost(&mut app);
    meets(&mut app, known.clone());
    assert_says(
        &mut app,
        "This says it is Thermometer. It is not in your Wi-Fi any more. Give it \"Home\"?",
    );
    click(&mut app, AGREE);
    let (id, ..) = wanted_from_keys(&mut app);
    app.keys(KeysEvent::Let { id, is_let: true });
    let effects = sent(&mut app);
    let [Effect::Devices(DevicesRequest::Rejoin { id, .. })] = effects[..] else {
        panic!("{effects:?}");
    };
    let expected = DevicesRequest::Rejoin {
        id,
        port: PORT,
        wifi: PairWifi::Known("Home".into()),
        met: 3,
    };
    assert_eq!(effects, [Effect::Devices(expected)]);
    app.device(DevicesEvent::Paired { id, device: NEW });
    settle(&mut app);
    assert_says(&mut app, "Thermometer has your Wi-Fi again");
    app.device(DevicesEvent::Device(info(NEW, "Thermometer")));
    settle(&mut app);
    assert_eq!((app.view, app.question), (View::Chat, None));
    let back = "Thermometer is in your Wi-Fi again.";
    assert_eq!(app.hint, Some((back.into(), false)));

    // It says itself that it was in this one.
    let mut app = ready_for(&["Home"], KeysState::Open);
    lost(&mut app);
    let mut had = known.clone();
    had.network.kept = Some("Home".try_into().unwrap());
    meets(&mut app, had);
    assert_says(&mut app, "Give it \"Home\" again?");
}

#[test]
fn a_known_device_in_its_wifi_needs_no_card() {
    let mut app = ready_for(&["Home"], KeysState::Open);
    app.device(DevicesEvent::Device(info(NEW, "Thermometer")));
    let known = Met {
        known: Some(NEW),
        ..connected(thermometer(1), "Home")
    };
    meets(&mut app, known);
    assert_eq!(app.question, None);
    let hint = Some(("Thermometer is already in your list.".into(), false));
    assert_eq!(app.hint, hint);
    app.device(plugged());
    assert_eq!(app.hint, hint, "the port says something again");
}

#[test]
fn another_manager_pairs_the_device() {
    let mut app = ready_for(&["Home"], KeysState::Open);
    let manager = |number: u8, name: &str, is_active, is_me| ManagerInfo {
        key: PublicKey([number; 32]),
        name: name.into(),
        is_active,
        is_me,
        contact: Contact::Connected,
        has_all: true,
        cannot_save: false,
        known: None,
        runs_automation: is_active,
        can_run_automation: false,
    };
    app.device(DevicesEvent::Unit(Some(UnitInfo {
        name: "Home".into(),
        managers: vec![
            manager(1, "Kitchen", true, false),
            manager(2, "Study", false, true),
        ],
    })));
    meets(&mut app, thermometer(1));
    assert_says(
        &mut app,
        "The computer Kitchen manages the devices. Plug it in there.",
    );
    assert!(!is_shown(&mut app, AGREE));
    press(&mut app, keys::ENTER);
    settle(&mut app);
    assert_eq!((app.question, sent(&mut app)), (None, vec![]));
}

#[test]
fn a_yes_counts_only_for_what_was_on_the_screen() {
    let mut app = asked_about(thermometer(1), &["Home"], KeysState::Open);
    // The same words, so the card stays, and the yes is for the newest talk.
    app.device(DevicesEvent::Met(Box::new(thermometer(2))));
    click(&mut app, AGREE);
    let (id, ..) = wanted_from_keys(&mut app);
    // It has an output now, which nobody has seen.
    let steers = Met {
        steers: true,
        ..thermometer(3)
    };
    app.device(DevicesEvent::Met(Box::new(steers)));
    app.keys(KeysEvent::Let { id, is_let: true });
    settle(&mut app);
    assert_eq!(sent(&mut app), []);
    assert_says(&mut app, "It can switch things.");
    click(&mut app, AGREE);
    let (id, ..) = wanted_from_keys(&mut app);
    app.keys(KeysEvent::Let { id, is_let: true });
    let effects = sent(&mut app);
    let [Effect::Devices(DevicesRequest::Pair { id, met, .. })] = effects[..] else {
        panic!("{effects:?}");
    };
    assert_eq!(met, Some(3));
    fails(&mut app, id, PairingProblem::Changed);
    assert_says(&mut app, "Something about the device is different now.");
    assert!(is_shown(&mut app, AGREE));
}

#[test]
fn what_ends_leaves_no_card_that_waits_for_ever() {
    // The keys end before they answer.
    let mut app = asked_about(thermometer(1), &["Home"], KeysState::Open);
    click(&mut app, AGREE);
    let (id, ..) = wanted_from_keys(&mut app);
    app.keys_lost();
    settle(&mut app);
    assert_says(&mut app, "Use this device?");
    assert!(!is_shown(&mut app, AGREE), "nobody is there to ask");
    app.keys(KeysEvent::Let { id, is_let: true });
    assert_eq!(sent(&mut app), []);
    tell_keys(&mut app, &[], KeysState::Locked);
    click(&mut app, AGREE);
    let (id, ..) = wanted_from_keys(&mut app);
    app.keys(KeysEvent::Let { id, is_let: false });
    settle(&mut app);
    assert_says(&mut app, "Open it with your passphrase.");

    // They never answer.
    let mut app = asked_about(thermometer(1), &["Home"], KeysState::Open);
    click(&mut app, AGREE);
    wanted_from_keys(&mut app);
    pass(&mut app, 60_000);
    settle(&mut app);
    assert_says(&mut app, "Try again in a moment.");

    // The device or its cell is gone.
    let ends: [fn(&mut App); 2] = [
        |app| app.device(DevicesEvent::Unplugged(PORT)),
        App::devices_lost,
    ];
    for end in ends {
        let mut app = asked_about(thermometer(1), &["Home"], KeysState::Open);
        end(&mut app);
        settle(&mut app);
        assert_eq!(app.question, None);
        meets(&mut app, thermometer(2));
        assert_eq!(app.question, Some(Question::Device), "it comes again");
    }

    // The keys do not have it after all.
    let mut app = asked_about(thermometer(1), &["Home"], KeysState::Open);
    click(&mut app, AGREE);
    let (id, _) = lets(&mut app);
    fails(&mut app, id, PairingProblem::NoPassword);
    assert_says(&mut app, "EvolOS does not know the password of \"Home\".");
}

#[test]
fn a_person_can_stop_and_decline() {
    let mut app = asked_about(thermometer(1), &["Home"], KeysState::Open);
    press(&mut app, keys::ENTER);
    settle(&mut app);
    assert_eq!((app.question, sent(&mut app)), (None, vec![]));
    app.device(DevicesEvent::Met(Box::new(thermometer(2))));
    settle(&mut app);
    assert_eq!(app.question, None, "nobody asks twice");
    app.device(DevicesEvent::Unplugged(PORT));
    meets(&mut app, thermometer(3));
    click(&mut app, AGREE);
    lets(&mut app);
    click(&mut app, Action::Device(Act::Stop));
    assert_eq!(
        sent(&mut app),
        [Effect::Devices(DevicesRequest::StopPairing)]
    );
    settle(&mut app);
    assert_eq!(app.question, None);
}

/// Wherever a password or the name of a network could turn up besides the card.
#[test]
fn neither_password_nor_network_is_ever_printed() {
    let mut app = asked_about(light_sensor(), &["Harbour"], KeysState::NoFile);
    let mut printed = String::new();
    click(&mut app, OTHER);
    settle(&mut app);
    click(&mut app, Action::Device(Act::Type));
    settle(&mut app);
    app.arriving.network.set("Harbour");
    app.arriving.password.set(PASSWORD);
    click(&mut app, AGREE);
    let effects = sent(&mut app);
    printed += &format!("{effects:?}");
    let [Effect::Setup(Request::Keys(KeysRequest::LetDevices { id, .. }))] = effects[..] else {
        panic!("{effects:?}");
    };
    app.keys(KeysEvent::Let { id, is_let: true });
    let effects = sent(&mut app);
    printed += &format!("{effects:?}");
    let [Effect::Devices(DevicesRequest::Pair { id, .. })] = effects[..] else {
        panic!("{effects:?}");
    };
    is_paired(&mut app, id, "Light sensor");
    app.automation(sensor("Light sensor", "light", "lx", 320_000));
    settle(&mut app);
    pass(&mut app, 4000);
    printed += &format!("{:?} {:?}", app.take_effects(), app.hint);
    assert_eq!(app.did, None, "no model hears of it");
    for secret in ["Harbour", "horse"] {
        assert!(!printed.contains(secret), "{printed}");
    }
    app.change_thing(ThingChange::Close);
}

/// Else the card could name a Wi-Fi that looks like one that the person knows.
#[test]
fn a_picture_that_no_font_has_is_a_box_in_a_name() {
    let mut app = asked_about(thermometer(1), &["Harbour\u{1faba}"], KeysState::Open);
    assert_says(&mut app, "It joins your Wi-Fi \"Harbour\u{25a1}\"");
}
