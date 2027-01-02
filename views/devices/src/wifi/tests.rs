//! What the page shows, for every state in which it can be.

use evolos_actions::Layout;
use evolos_device::{NetworkProblem, PublicKey, Rights};
use evolos_elements::font::{Face, Fonts, Style};
use evolos_protocol::{
    DeskState, DeviceInfo, DeviceKind, DeviceProblem, DeviceWifi, DevicesEvent, DevicesRequest,
    KeysState, MAX_DEVICES, MAX_WIFI_RULES, MoveEnd, MoveState, MoveStep, Moving, Offers, Standing,
    Tag, Update, Updates, WifiName, WifiRule,
};
use std::time::Duration;

use super::{Act, Networks};
use crate::{
    Action, Devices, Show,
    folders::Label,
    tests::actions,
    unit_tests::{manager, with_managers},
    wifi_tests::texts,
    words::plain,
};

const SIZE: (i32, i32) = (1366, 4000);

pub(crate) fn key(number: usize) -> PublicKey {
    let mut key = [7; 32];
    key[..8].copy_from_slice(&number.to_be_bytes());
    PublicKey(key)
}

pub(super) fn tag(text: &str) -> Tag {
    let (group, value) = text.split_once(": ").expect("a group");
    Tag {
        group: Some(group.into()),
        value: value.into(),
    }
}

/// A device as the service sends it. Its name is its number, if it gets none.
pub(super) fn info(number: usize, name: &str, tags: &[&str]) -> DeviceInfo {
    DeviceInfo {
        key: key(number),
        kind: DeviceKind::Embedded,
        offers: Offers { functions: true },
        tags: tags.iter().map(|text| tag(text)).collect(),
        name: match name {
            "" => format!("Device {number}"),
            name => name.into(),
        },
        rights: Rights::ALL,
        is_connected: true,
        is_refused: false,
        address: None,
        last_contact: Some(Duration::ZERO),
        chip: "Fake".into(),
        firmware: "0.9.1".into(),
        functions: 0,
        standing: Standing::Unknown,
        updates: Updates::Manual,
        update: Update::Nothing,
    }
}

pub(super) fn add(view: &mut Devices, number: usize, name: &str, tags: &[&str], has: &str) {
    view.event(DevicesEvent::Device(info(number, name, tags)));
    if !has.is_empty() {
        is_in(view, number, has, MoveState::Still);
    }
}

pub(super) fn is_in(view: &mut Devices, number: usize, has: &str, state: MoveState) {
    view.event(DevicesEvent::DeviceWifi(DeviceWifi {
        device: key(number),
        has: Some(WifiName(has.into())),
        state,
    }));
}

pub(crate) fn rules(view: &mut Devices, all: &[(&str, &str)]) {
    let rule = |(place, network): &(&str, &str)| WifiRule {
        place: (!place.is_empty()).then(|| tag(place)),
        network: WifiName(String::from(*network)),
    };
    view.event(DevicesEvent::WifiRules {
        first: true,
        rules: all.iter().map(rule).collect(),
        last: true,
    });
}

pub(super) fn moving(view: &mut Devices, network: &str, done: u16, all: u16, step: MoveStep) {
    view.event(DevicesEvent::Moving(Moving {
        network: WifiName(network.into()),
        done,
        all,
        step,
    }));
}

pub(super) fn label(view: &mut Devices, text: &str) -> Label {
    view.words.label(&tag(text))
}

/// Two in "Home", one in its old Wi-Fi, and one in the garage with a Wi-Fi of its own.
pub(crate) fn house() -> Devices {
    let mut view = Devices::default();
    add(&mut view, 1, "Desk lamp", &["Room: Study"], "Home");
    add(&mut view, 2, "Hall light", &[], "Home");
    add(&mut view, 3, "Porch", &[], "Old");
    add(&mut view, 4, "Gate", &["Room: Garage"], "Garage");
    rules(&mut view, &[("Room: Garage", "Garage"), ("", "Home")]);
    view.set_networks(Networks {
        usable: vec!["Home".into(), "Garage".into(), "Harbour".into()],
        mine: Some("Home".into()),
        keys: KeysState::Open,
        ..Networks::default()
    });
    view
}

pub(super) fn page(view: &mut Devices) -> String {
    view.act(Action::Wifi(Act::Open));
    texts(view)
}

#[track_caller]
pub(super) fn has(shown: &str, all: &[&str]) {
    for text in all {
        assert!(shown.contains(text), "{text:?} is not in: {shown}");
    }
}

#[track_caller]
pub(super) fn has_not(shown: &str, all: &[&str]) {
    for text in all {
        assert!(!shown.contains(text), "{text:?} is in: {shown}");
    }
}

#[test]
fn the_page_says_which_wifi_counts_and_who_is_in_it() {
    let mut view = house();
    assert!(actions(&mut view, SIZE).contains(&Action::Wifi(Act::Open)));
    let shown = page(&mut view);
    has(
        &shown,
        &[
            "Wi-Fi of your devices",
            "All devices: Home",
            "2 of 3 are in it",
            "Move the other one",
            "Not there yet: Porch.",
            "Room: Garage: Garage",
            "1 of 1 is in it",
            "Another Wi-Fi for a group",
            "Do you have a new router?",
        ],
    );
    let all = shown.find("All devices: Home");
    assert!(all < shown.find("Room: Garage: Garage"), "all come first");
    let garage = label(&mut view, "Room: Garage");
    let shown = actions(&mut view, SIZE);
    for act in [
        Act::Change(None),
        Act::Move(None),
        Act::Change(Some(garage)),
        Act::Remove(Some(garage)),
        Act::AskGroup,
    ] {
        assert!(shown.contains(&Action::Wifi(act)), "{act:?}");
    }
    assert!(!shown.contains(&Action::Wifi(Act::Move(Some(garage)))));
    assert_eq!(view.take_effects(), [], "looking changes nothing");
}

#[test]
fn escape_leads_back_to_the_list_and_to_the_button() {
    let mut view = house();
    page(&mut view);
    let escape = evolos_protocol::Key {
        usage: evolos_protocol::keys::ESCAPE,
        ..Default::default()
    };
    let back = view.key(&mut Fonts::new(), escape, Layout::Us);
    assert_eq!(back, Some(Action::Back));
    view.act(Action::Back);
    texts(&mut view);
    assert_eq!(view.focus, Some(Action::Wifi(Act::Open)));
    let close = view.key(&mut Fonts::new(), escape, Layout::Us);
    assert_eq!(close, Some(Action::Close));
}

#[test]
fn letters_on_the_page_do_not_search_the_hidden_list() {
    let mut view = house();
    page(&mut view);
    view.write(&mut Fonts::new(), 'x');
    assert!(view.search.is_blank());
    assert!(texts(&mut view).contains("All devices: Home"));
}

#[test]
fn a_device_that_opens_closes_the_page() {
    let mut view = house();
    page(&mut view);
    view.act(Action::Open(key(3)));
    view.act(Action::Back);
    has_not(&texts(&mut view), &["Wi-Fi of your devices"]);
}

#[test]
fn before_the_rules_are_known_nobody_can_choose() {
    let mut view = Devices::default();
    add(&mut view, 1, "Porch", &[], "");
    let shown = page(&mut view);
    has(
        &shown,
        &["EvolOS has not read the Wi-Fi of your devices yet."],
    );
    has_not(&shown, &["Choose a Wi-Fi", "Another Wi-Fi"]);
    view.act(Action::Wifi(Act::Change(None)));
    view.act(Action::Wifi(Act::AskGroup));
    assert_eq!(view.question, None);
}

#[test]
fn without_a_rule_or_a_device_there_is_a_way_on() {
    let mut view = Devices::default();
    assert!(actions(&mut view, SIZE).contains(&Action::Wifi(Act::Open)));
    rules(&mut view, &[]);
    let shown = page(&mut view);
    has(&shown, &["You have no devices yet.", "Choose a Wi-Fi"]);
    has_not(&shown, &["Do you have a new router?"]);
    add(&mut view, 1, "Porch", &[], "Old");
    let shown = page(&mut view);
    has(
        &shown,
        &["No Wi-Fi is chosen for them yet", "Choose a Wi-Fi"],
    );
}

#[test]
fn nobody_is_asked_to_move_devices_that_were_not_heard_from() {
    let mut view = Devices::default();
    for number in 1..=3 {
        add(&mut view, number, "", &[], "");
    }
    rules(&mut view, &[("", "Home")]);
    let shown = page(&mut view);
    has(
        &shown,
        &[
            "0 of 3 are in it",
            "EvolOS has not heard from 3 of them yet.",
        ],
    );
    has_not(&shown, &["Move them"]);
    is_in(&mut view, 1, "Home", MoveState::Still);
    has_not(&texts(&mut view), &["Move"]);
    is_in(&mut view, 2, "Old", MoveState::Still);
    has(
        &texts(&mut view),
        &["Move the other 2", "Not there yet: Device 2."],
    );
}

/// The router is a new one, and EvolOS was off since. So nobody was heard from.
#[test]
fn a_move_that_reached_nobody_says_what_helps_and_begins_again() {
    let mut view = Devices::default();
    for number in 1..=3 {
        add(&mut view, number, "", &[], "");
    }
    rules(&mut view, &[("", "Harbour")]);
    moving(
        &mut view,
        "Harbour",
        0,
        3,
        MoveStep::Over(MoveEnd::Unreachable),
    );
    let shown = page(&mut view);
    has(
        &shown,
        &[
            "EvolOS reached none of the missing ones, so none was moved.",
            "is their old Wi-Fi still on?",
            "plug them in one after the other",
        ],
    );
    let again = Action::Wifi(Act::Move(None));
    assert!(actions(&mut view, SIZE).contains(&again));
    view.act(again);
    has(&texts(&mut view), &["Move 3 devices to \"Harbour\"?"]);
}

#[test]
fn a_device_that_is_not_reached_does_not_count_as_there() {
    let mut view = house();
    let away = |view: &mut Devices, number, name| {
        let mut info = info(number, name, &[]);
        info.is_connected = false;
        view.event(DevicesEvent::Device(info));
    };
    away(&mut view, 2, "Hall light");
    let shown = page(&mut view);
    has(
        &shown,
        &[
            "1 of 3 is in it",
            "Not there yet: Porch.",
            "EvolOS does not reach Hall light now.",
        ],
    );
    // The router has another password. Nobody can move them, but somebody can help them.
    is_in(&mut view, 3, "Home", MoveState::Still);
    away(&mut view, 1, "Desk lamp");
    away(&mut view, 3, "Porch");
    let shown = texts(&mut view);
    has(
        &shown,
        &[
            "0 of 3 are in it",
            "EvolOS does not reach these now: Desk lamp, Hall light, Porch.",
            "If the Wi-Fi has a new password, plug each one in over USB once",
        ],
    );
    has_not(&shown, &["Move"]);
    // They were there, so the list shows them there.
    assert!(actions(&mut view, SIZE).contains(&Action::Wifi(Act::Filter(None, true))));
    view.act(Action::Wifi(Act::Filter(None, true)));
    has(&texts(&mut view), &["Desk lamp", "Hall light", "Porch"]);
}

#[test]
fn what_cannot_move_is_named_with_what_helps() {
    let mut view = Devices::default();
    let mut old = info(1, "Pump", &[]);
    old.firmware = "0.9.0".into();
    let mut blind = info(2, "Fan", &[]);
    blind.rights.observe = false;
    let mut computer = info(3, "Laptop", &[]);
    computer.kind = DeviceKind::Computer;
    for one in [old, blind, computer] {
        view.event(DevicesEvent::Device(one));
    }
    rules(&mut view, &[("", "Home")]);
    let shown = page(&mut view);
    has(
        &shown,
        &[
            "0 of 2 are in it",
            "Pump stays where it is until it has newer firmware, see its page.",
            "Fan stays where it is. Turn on \"Observe\" on its page to move it.",
        ],
    );
    has_not(&shown, &["Move", "Laptop"]);
}

#[test]
fn a_move_shows_how_far_it_is_and_can_be_stopped() {
    let mut view = house();
    let others = 5..=40;
    for number in others.clone() {
        add(&mut view, number, "", &[], "Old");
        is_in(&mut view, number, "Old", MoveState::Waits);
    }
    view.act(Action::Wifi(Act::Open));
    let start = Duration::from_secs(100);
    view.tick(start);
    moving(&mut view, "Home", 2, 40, MoveStep::At(key(3)));
    let shown = texts(&mut view);
    has(
        &shown,
        &[
            "Moving to \"Home\"",
            "2 of 40 are there",
            "Porch is next.",
            "Leave the old Wi-Fi on until all are there.",
            "Stop",
        ],
    );
    has_not(&shown, &["left."]);
    is_in(&mut view, 3, "Old", MoveState::Tries);
    has(&texts(&mut view), &["Porch changes its Wi-Fi now."]);
    view.tick(start + Duration::from_secs(60));
    moving(&mut view, "Home", 3, 40, MoveStep::At(key(2)));
    has(&texts(&mut view), &["About 37 minutes left."]);
    view.tick(start + Duration::from_secs(119));
    has(&texts(&mut view), &["About 36 minutes left."]);
    // This one takes longer than the others, so nobody knows.
    for seconds in [121, 600, 3600] {
        view.tick(start + Duration::from_secs(seconds));
        has_not(&texts(&mut view), &["left."]);
    }
    moving(&mut view, "Home", 3, 40, MoveStep::Waits);
    has(
        &texts(&mut view),
        &["Each of the others moves once EvolOS reaches it and no device gets new firmware."],
    );
    view.act(Action::Wifi(Act::Stop));
    assert_eq!(view.take_effects(), [DevicesRequest::StopMoving]);
    for number in others {
        is_in(&mut view, number, "Home", MoveState::Still);
    }
    moving(&mut view, "Home", 39, 40, MoveStep::Over(MoveEnd::Stopped));
    is_in(&mut view, 3, "Old", MoveState::Still);
    let shown = texts(&mut view);
    has(&shown, &["The move was stopped.", "Move the other one"]);
    has_not(&shown, &["Moving to", "Leave the old"]);
}

/// Several devices still wait, so it cannot be over in a moment.
#[test]
fn the_time_that_is_left_is_enough_for_all_that_wait() {
    let mut view = house();
    for number in [2, 5, 6, 7] {
        add(&mut view, number, "", &[], "Old");
        is_in(&mut view, number, "Old", MoveState::Waits);
    }
    view.act(Action::Wifi(Act::Open));
    view.tick(Duration::from_secs(100));
    moving(&mut view, "Home", 0, 5, MoveStep::At(key(3)));
    view.tick(Duration::from_secs(120));
    moving(&mut view, "Home", 1, 5, MoveStep::At(key(2)));
    for seconds in 120..900 {
        view.tick(Duration::from_secs(seconds));
        let is_said = texts(&mut view).contains("left.");
        assert_eq!(is_said, seconds <= 140, "{seconds}");
    }
}

#[test]
fn after_a_stop_the_page_says_who_can_still_go() {
    let mut view = Devices::default();
    add(&mut view, 3, "Porch", &[], "Old");
    rules(&mut view, &[("", "Home")]);
    view.act(Action::Wifi(Act::Open));
    is_in(&mut view, 3, "Old", MoveState::Tries);
    moving(&mut view, "Home", 0, 1, MoveStep::Over(MoveEnd::Stopped));
    let still = "Porch was told before the move was stopped, so it can still change its Wi-Fi.";
    let shown = texts(&mut view);
    has(&shown, &["The move was stopped.", still]);
    has_not(&shown, &["The others"]);
    is_in(&mut view, 3, "Old", MoveState::Still);
    has_not(&texts(&mut view), &[still]);

    // A new move waits for it.
    add(&mut view, 4, "Gate", &[], "Old");
    is_in(&mut view, 3, "Old", MoveState::Tries);
    is_in(&mut view, 4, "Old", MoveState::Waits);
    moving(&mut view, "Home", 0, 2, MoveStep::Before(key(3)));
    let shown = texts(&mut view);
    let waits = "First, EvolOS waits for Porch, which it told before the last move was stopped. \
                 This can take up to 8 minutes.";
    has(&shown, &[waits]);
    has_not(&shown, &["once EvolOS reaches it", still]);
}

/// A person took care of the first one, for example with the cable.
#[test]
fn nobody_reads_that_a_device_is_missing_which_is_there() {
    let mut view = house();
    page(&mut view);
    moving(
        &mut view,
        "Home",
        2,
        3,
        MoveStep::Over(MoveEnd::First(key(1))),
    );
    has_not(&texts(&mut view), &["did not get there"]);
}

#[test]
fn each_end_has_a_sentence_only_while_somebody_is_missing() {
    let ends = [
        (MoveEnd::Stopped, "The move was stopped."),
        (
            MoveEnd::NoPassword,
            "EvolOS had no password for \"Home\" any more",
        ),
        (MoveEnd::Unreachable, "Are they switched on, and"),
        (
            MoveEnd::First(key(3)),
            "Porch went first and did not get there",
        ),
        (
            MoveEnd::Password(key(3)),
            "The password was wrong for Porch",
        ),
        (
            MoveEnd::Lost(key(3)),
            "EvolOS does not reach Porch any more",
        ),
        (
            MoveEnd::Lost(key(99)),
            "EvolOS does not reach A device any more",
        ),
        (
            MoveEnd::Replaced,
            "The move ended when the list of your devices went to another computer",
        ),
    ];
    for (end, text) in ends {
        let mut view = house();
        view.act(Action::Wifi(Act::Open));
        moving(&mut view, "Home", 2, 3, MoveStep::Over(end));
        has(&texts(&mut view), &[text]);
        // Another move says nothing about this rule.
        moving(&mut view, "Harbour", 2, 3, MoveStep::Over(end));
        has_not(&texts(&mut view), &[text]);
        moving(&mut view, "Home", 3, 3, MoveStep::Over(end));
        is_in(&mut view, 3, "Home", MoveState::Still);
        has_not(&texts(&mut view), &[text]);
    }
}

#[test]
fn a_device_says_why_it_is_not_there() {
    let states = [
        (
            MoveState::Failed(NetworkProblem::NotFound),
            "Porch does not find \"Home\"",
        ),
        (
            MoveState::Failed(NetworkProblem::Password),
            "did not take the password from Porch",
        ),
        (
            MoveState::Failed(NetworkProblem::NoAddress),
            "Porch got no address in \"Home\"",
        ),
        (
            MoveState::Failed(NetworkProblem::NotSaved),
            "Porch could not save \"Home\"",
        ),
        (
            MoveState::Failed(NetworkProblem::Reason(3)),
            "Porch could not join \"Home\"",
        ),
        (
            MoveState::Away,
            "EvolOS has not reached Porch since it got another Wi-Fi.",
        ),
        (
            MoveState::NotMoved(DeviceProblem::Unconfirmed),
            "Porch is still in its old Wi-Fi and does not say why.",
        ),
        (
            MoveState::NotMoved(DeviceProblem::Busy),
            "Porch was not moved. The device has too much to do.",
        ),
    ];
    for (state, text) in states {
        let mut view = house();
        view.act(Action::Wifi(Act::Open));
        is_in(&mut view, 3, "Old", state.clone());
        has(&texts(&mut view), &[text]);
        let again = Action::Wifi(Act::Retype(None));
        let is_wrong = state == MoveState::Failed(NetworkProblem::Password);
        assert_eq!(actions(&mut view, SIZE).contains(&again), is_wrong);
    }
}

#[test]
fn the_wifi_of_a_device_stays_known_when_something_else_changes() {
    let mut view = house();
    view.event(DevicesEvent::Device(info(2, "Hall", &[])));
    has(&page(&mut view), &["2 of 3 are in it"]);
    view.event(DevicesEvent::Removed(key(2)));
    has(&texts(&mut view), &["1 of 2 is in it"]);
    view.lost();
    has(&texts(&mut view), &["EvolOS has not read"]);
}

#[test]
fn the_list_shows_who_is_in_it_and_who_is_not() {
    let mut view = house();
    page(&mut view);
    view.act(Action::Wifi(Act::Filter(None, true)));
    let shown = texts(&mut view);
    has(
        &shown,
        &[
            "In \"Home\"",
            "Desk lamp",
            "Hall light",
            "Show the one that is not there",
        ],
    );
    has_not(&shown, &["Porch", "Gate", "Wi-Fi of your devices"]);
    view.act(Action::Wifi(Act::Filter(None, false)));
    let shown = texts(&mut view);
    has(
        &shown,
        &["Not in \"Home\"", "Porch", "Show the 2 that are there"],
    );
    has_not(&shown, &["Desk lamp", "Hall light", "Gate"]);
    view.hide_wifi(true);
    let shown = texts(&mut view);
    has(&shown, &["Chosen by Wi-Fi"]);
    has_not(&shown, &["Home"]);
    view.hide_wifi(false);
    view.act(Action::Wifi(Act::EndFilter));
    has(
        &texts(&mut view),
        &["Desk lamp", "Hall light", "Porch", "Gate"],
    );
}

#[test]
fn the_filter_ends_with_its_rule_and_begins_with_all() {
    let mut view = house();
    view.search.set("nothing");
    view.shows = Show::NotReached;
    page(&mut view);
    view.act(Action::Wifi(Act::Filter(None, true)));
    assert!(view.search.is_blank() && view.shows == Show::All);
    assert_eq!(view.found().len(), 2);
    rules(&mut view, &[("", "Harbour")]);
    assert_eq!(view.found().len(), 4);
}

#[test]
fn a_filter_shows_devices_and_no_folders() {
    let mut view = house();
    view.show_folders(&["Room"]);
    page(&mut view);
    let garage = label(&mut view, "Room: Garage");
    view.act(Action::Wifi(Act::Filter(Some(garage), true)));
    let (folders, devices) = view.listed();
    assert_eq!((folders.len(), devices.len()), (0, 1));
}

/// The house of another computer, and what this one can do with it.
pub(super) fn house_at(keeper: &str, desk: DeskState) -> Devices {
    let mut view = house();
    let mut managers = [manager(1, keeper), manager(2, "Study")];
    (managers[0].is_me, managers[1].is_me) = (false, true);
    view.event(with_managers("Home", managers.into()));
    view.event(DevicesEvent::Desk(desk));
    for (number, network) in [(1, "Home"), (2, "Home"), (3, "Old")] {
        is_in(&mut view, number, network, MoveState::Still);
    }
    view
}

#[test]
fn while_nothing_can_be_changed_the_page_only_shows_the_rules() {
    let mut view = house_at("Kitchen", DeskState::Away);
    let shown = page(&mut view);
    has(
        &shown,
        &[
            "Kitchen does not answer, so you cannot change your devices here now.",
            "All devices: Home",
            "3 devices use it.",
            "1 device uses it.",
        ],
    );
    let only = [Action::Back, Action::AskUnit, Action::Close];
    assert_eq!(actions(&mut view, SIZE), only);
    let garage = label(&mut view, "Room: Garage");
    for act in [
        Act::Change(None),
        Act::Move(None),
        Act::Retype(None),
        Act::AskGroup,
        Act::Remove(Some(garage)),
        Act::Stop,
    ] {
        view.act(Action::Wifi(act));
        assert_eq!((view.question, view.take_effects()), (None, vec![]));
    }
}

/// The devices move only where the lines to them and the password are.
#[test]
fn another_computer_changes_the_rules_and_says_who_moves_the_devices() {
    for (keeper, sentence, open) in [
        (
            "Kitchen",
            "To move the other one, open this page on Kitchen.",
            "Open Kitchen",
        ),
        (
            "",
            "To move the other one, open this page on the computer that keeps your list.",
            "Open its page",
        ),
    ] {
        let mut view = house_at(keeper, DeskState::Open);
        is_in(
            &mut view,
            3,
            "Old",
            MoveState::Failed(NetworkProblem::Password),
        );
        let shown = page(&mut view);
        has(&shown, &["2 of 3 are in it", sentence, open]);
        has_not(&shown, &["Move the other one", "Type the password again"]);
        let stops = actions(&mut view, SIZE);
        let garage = label(&mut view, "Room: Garage");
        for action in [
            Action::Wifi(Act::Change(None)),
            Action::Wifi(Act::Remove(None)),
            Action::Wifi(Act::Change(Some(garage))),
            Action::Wifi(Act::AskGroup),
            Action::AskManager(manager(1, "").key),
        ] {
            assert!(stops.contains(&action), "{action:?}");
        }
        for act in [Act::Move(None), Act::Retype(None)] {
            assert!(!stops.contains(&Action::Wifi(act)), "{act:?}");
            view.act(Action::Wifi(act));
            assert_eq!(view.question, None, "{act:?}");
        }
        moving(&mut view, "Home", 0, 3, MoveStep::At(key(3)));
        view.act(Action::Wifi(Act::Stop));
        assert_eq!(view.take_effects(), [DevicesRequest::StopMoving]);
    }
}

/// `Moving` has no "nothing", so it would run on the screen for ever.
#[test]
fn a_move_is_forgotten_once_nobody_says_how_far_it_is() {
    for desk in [DeskState::Away, DeskState::Older, DeskState::Newer] {
        let mut view = house_at("Kitchen", DeskState::Open);
        moving(&mut view, "Home", 0, 3, MoveStep::At(key(3)));
        has(&page(&mut view), &["Moving to \"Home\"", "Porch"]);
        view.event(DevicesEvent::Desk(DeskState::Asking));
        has(&texts(&mut view), &["Moving to \"Home\""]);
        view.event(DevicesEvent::Desk(desk));
        has_not(&texts(&mut view), &["Moving to"]);
        view.event(DevicesEvent::Desk(DeskState::Open));
        has_not(&texts(&mut view), &["Moving to", "Not there yet"]);
        assert!(view.all.iter().all(|device| device.wifi.is_none()));
    }
}

#[test]
fn no_picture_for_a_model_has_a_name_of_a_network() {
    let mut view = house();
    page(&mut view);
    assert!(view.asks_for_wifi());
    view.hide_wifi(true);
    has_not(&texts(&mut view), &["Home", "Garage", "Old"]);
    view.act(Action::Wifi(Act::Move(None)));
    assert!(view.asks_for_wifi());
    has_not(&texts(&mut view), &["Home", "Garage", "Old"]);
    view.act(Action::Cancel);
    view.act(Action::Back);
    assert!(!view.asks_for_wifi());
}

/// Else a rule from another manager could look like one that a person knows.
#[test]
fn each_letter_of_a_name_leaves_something_on_the_screen() {
    let mut fonts = Fonts::new();
    for letter in '!'..=char::MAX {
        if !WifiName(format!("Harbour{letter}")).is_possible() {
            continue;
        }
        let shown = plain(&letter.to_string());
        for face in [Face::Regular, Face::Bold] {
            let style = Style { face, size: 20 };
            let drawn = fonts.shown(face, &shown);
            let is_seen = drawn.chars().any(|letter| {
                let glyph = fonts.glyph(style, letter);
                glyph.coverage.iter().any(|part| *part > 100)
            });
            assert!(is_seen, "U+{:04X}", u32::from(letter));
        }
    }
    let mut view = house();
    rules(&mut view, &[("", "Harbour\u{1faba}")]);
    has(&page(&mut view), &["All devices: Harbour\u{25a1}"]);
}

#[test]
fn rules_in_parts_count_once_all_are_there() {
    let mut view = house();
    let part = |first, network: &str, last| DevicesEvent::WifiRules {
        first,
        rules: vec![WifiRule {
            place: (!first).then(|| tag("Room: Attic")),
            network: WifiName(network.into()),
        }],
        last,
    };
    view.event(part(true, "Harbour", false));
    has(&page(&mut view), &["All devices: Home"]);
    view.event(part(false, "Attic", true));
    let shown = texts(&mut view);
    has(
        &shown,
        &[
            "All devices: Harbour",
            "Room: Attic: Attic",
            "No device uses this now.",
        ],
    );
    has_not(&shown, &["Room: Garage"]);
}

#[test]
fn no_more_groups_than_there_is_room_for() {
    let mut view = house();
    let mut all: Vec<(String, &str)> = Vec::new();
    for number in 1..MAX_WIFI_RULES {
        all.push((format!("Room: Room {number}"), "Garage"));
    }
    let mut all: Vec<(&str, &str)> = all
        .iter()
        .map(|(place, name)| (&place[..], *name))
        .collect();
    all.push(("", "Home"));
    rules(&mut view, &all);
    has(&page(&mut view), &["There is no room for another group."]);
    assert!(!actions(&mut view, SIZE).contains(&Action::Wifi(Act::AskGroup)));
}

#[test]
fn it_fits_on_every_screen_with_all_devices() {
    let mut view = Devices::default();
    for number in 0..MAX_DEVICES {
        let room = format!("Room: {}", number % 10);
        let has = if number % 3 == 0 { "Old" } else { "Home" };
        add(&mut view, number, "", &[&room], has);
    }
    rules(
        &mut view,
        &[
            ("", "Home"),
            ("Room: 3", "A name of thirty-two letters  32"),
        ],
    );
    moving(&mut view, "Home", 7, 400, MoveStep::At(key(3)));
    view.act(Action::Wifi(Act::Open));
    let mut fonts = Fonts::new();
    for (width, height) in [(320, 200), (800, 600), (1920, 1080), (3840, 2160)] {
        view.view(&mut fonts, (width, height));
        for (area, action) in &view.hits {
            let fits = area.x >= 0 && area.right() <= width && area.bottom() <= height;
            assert!(fits && area.width >= 20, "{action:?} at {width}: {area:?}");
        }
        // Everything can be reached with the keyboard.
        let stops: Vec<Action> = view.stops.iter().map(|stop| stop.action).collect();
        for act in [Act::Stop, Act::Change(None), Act::AskGroup] {
            assert!(stops.contains(&Action::Wifi(act)), "{act:?} at {width}");
        }
    }
}

#[test]
fn a_mark_changes_with_what_the_button_would_do() {
    use evolos_setup::Marked;
    let mut view = house();
    page(&mut view);
    let others = Action::Wifi(Act::Move(None));
    let first = view.mark(others);
    assert_eq!(view.mark(others), first);
    is_in(&mut view, 2, "Old", MoveState::Still);
    assert!(view.mark(others).is_about_another(first), "one more moves");
    let change = view.mark(Action::Wifi(Act::Change(None)));
    rules(&mut view, &[("", "Harbour")]);
    assert!(
        view.mark(Action::Wifi(Act::Change(None)))
            .is_about_another(change)
    );
    let stop = Action::Wifi(Act::Stop);
    moving(&mut view, "Harbour", 0, 2, MoveStep::Waits);
    let harbour = view.mark(stop);
    moving(&mut view, "Home", 0, 2, MoveStep::Waits);
    assert!(view.mark(stop).is_about_another(harbour));
}
