//! Moments in which the page could easily say something that is not true, or something that
//! helps nobody.

use evolos_device::NetworkProblem;
use evolos_protocol::{DevicesEvent, KeysState, MoveEnd, MoveState, MoveStep};
use std::time::Duration;

use super::{
    Act, Networks,
    tests::{add, has, has_not, house, info, is_in, key, label, moving, page, rules},
};
use crate::{Action, Devices, wifi_tests::texts};

/// EvolOS does not reach it now.
fn away(view: &mut Devices, number: usize, name: &str, tags: &[&str], firmware: &str) {
    let mut info = info(number, name, tags);
    (info.is_connected, info.firmware) = (false, firmware.into());
    view.event(DevicesEvent::Device(info));
}

fn act(view: &mut Devices, act: Act) -> String {
    view.act(Action::Wifi(act));
    texts(view)
}

/// The list shows devices that were there last as there, so the button counts them, too.
#[test]
fn the_button_of_the_list_counts_what_it_shows() {
    let mut view = house();
    away(&mut view, 2, "Hall light", &[], "0.9.1");
    has(&page(&mut view), &["1 of 3 is in it"]);
    let shown = act(&mut view, Act::Filter(None, true));
    has(&shown, &["Hall light", "Show the one that is not there"]);
    let shown = act(&mut view, Act::Filter(None, false));
    has(&shown, &["Porch", "Show the 2 that are there"]);
    is_in(&mut view, 3, "Home", MoveState::Still);
    let shown = act(&mut view, Act::Filter(None, true));
    has(&shown, &["Desk lamp", "Hall light", "Porch"]);
    has_not(&shown, &["Show the"]);
}

/// Somebody helped it with the cable, and then pulled it out to carry it back.
#[test]
fn nobody_reads_that_a_device_did_not_get_there_after_it_was_there() {
    for end in [
        MoveEnd::First(key(2)),
        MoveEnd::Password(key(2)),
        MoveEnd::Lost(key(2)),
    ] {
        let mut view = house();
        away(&mut view, 2, "Hall light", &[], "0.9.1");
        moving(&mut view, "Home", 1, 3, MoveStep::Over(end));
        let shown = page(&mut view);
        has(&shown, &["EvolOS does not reach Hall light now."]);
        has_not(&shown, &["no other device was moved"]);
    }
}

#[test]
fn a_move_does_not_need_minutes_and_less_than_one() {
    let mut view = house();
    view.act(Action::Wifi(Act::Open));
    is_in(&mut view, 3, "Old", MoveState::Tries);
    moving(&mut view, "Home", 0, 2, MoveStep::At(key(3)));
    let slow = "This can take some minutes.";
    has(&texts(&mut view), &["Porch changes its Wi-Fi now.", slow]);
    view.tick(Duration::from_secs(20));
    is_in(&mut view, 3, "Home", MoveState::Still);
    is_in(&mut view, 2, "Old", MoveState::Tries);
    moving(&mut view, "Home", 1, 2, MoveStep::At(key(2)));
    let shown = texts(&mut view);
    has(
        &shown,
        &["Hall light changes its Wi-Fi now. Less than a minute left."],
    );
    has_not(&shown, &[slow]);
    // It takes longer than the one before.
    view.tick(Duration::from_secs(60));
    let shown = texts(&mut view);
    has(&shown, &["Hall light changes its Wi-Fi now.", slow]);
    has_not(&shown, &["left."]);
}

/// Nobody knows when the others come back, and one that failed has no turn any more.
#[test]
fn the_time_that_is_left_is_for_devices_that_are_reached() {
    let mut view = Devices::default();
    for number in 1..=40 {
        add(&mut view, number, "", &[], "Old");
        is_in(&mut view, number, "Old", MoveState::Waits);
        if number > 30 {
            away(&mut view, number, "", &[], "0.9.1");
        }
    }
    rules(&mut view, &[("", "Home")]);
    view.act(Action::Wifi(Act::Open));
    moving(&mut view, "Home", 0, 40, MoveStep::At(key(1)));
    for number in 1..=27 {
        is_in(&mut view, number, "Home", MoveState::Still);
    }
    view.tick(Duration::from_secs(27 * 60));
    moving(&mut view, "Home", 27, 40, MoveStep::At(key(28)));
    has(
        &texts(&mut view),
        &["About 3 minutes left for those that EvolOS reaches now."],
    );
    let failed = MoveState::Failed(NetworkProblem::NotFound);
    is_in(&mut view, 28, "Old", failed);
    moving(&mut view, "Home", 27, 40, MoveStep::At(key(29)));
    has(&texts(&mut view), &["About 2 minutes left for those"]);
    for number in 31..=40 {
        is_in(&mut view, number, "Old", MoveState::Still);
    }
    has(&texts(&mut view), &["About 2 minutes left."]);
}

/// One failed, and the others still move. The person presses the button for the one.
#[test]
fn the_dialog_does_not_say_that_a_device_is_there_which_waits() {
    let mut view = Devices::default();
    for number in 1..=40 {
        let is_there = number <= 10;
        add(&mut view, number, "", &[], "Old");
        let (has, state) = match number {
            _ if is_there => ("Home", MoveState::Still),
            11 => ("Old", MoveState::Failed(NetworkProblem::NotFound)),
            _ => ("Old", MoveState::Waits),
        };
        is_in(&mut view, number, has, state);
    }
    rules(&mut view, &[("", "Home")]);
    view.set_networks(Networks {
        usable: vec!["Home".into()],
        keys: KeysState::Open,
        ..Networks::default()
    });
    moving(&mut view, "Home", 10, 40, MoveStep::At(key(12)));
    has(&page(&mut view), &["10 of 40 are in it"]);
    let shown = act(&mut view, Act::Move(None));
    has(
        &shown,
        &[
            "Move Device 11 to \"Home\"?",
            "10 devices are in it already.",
            "29 other devices are part of the move that goes on.",
        ],
    );
}

/// The other one can have changed its mind, so this one managed them all the time.
#[test]
fn a_move_that_ended_for_another_computer_can_begin_again() {
    let mut view = house();
    moving(&mut view, "Home", 2, 3, MoveStep::Over(MoveEnd::Replaced));
    let shown = page(&mut view);
    has(
        &shown,
        &[
            "The move ended when another computer was chosen to manage your devices. Start it \
             again here.",
            "Move the other one",
        ],
    );
    has_not(&shown, &["manages your devices now"]);
}

/// A group can be inside of another one that has its own Wi-Fi.
#[test]
fn whoever_removes_a_wifi_reads_which_one_counts_then() {
    let mut view = house();
    let tags = ["Room: Garage", "Place: Cottage"];
    add(&mut view, 4, "Gate", &tags, "");
    let garage = label(&mut view, "Room: Garage");
    let all = [
        ("", "Home"),
        ("Room: Garage", "Garage"),
        ("Place: Cottage", "Cottage"),
    ];
    // The inner folder counts.
    view.event(DevicesEvent::Folders(vec!["Place".into(), "Room".into()]));
    rules(&mut view, &all);
    let shown = act(&mut view, Act::Remove(Some(garage)));
    has(
        &shown,
        &[
            "These devices then belong to \"Cottage\", the Wi-Fi of Place: Cottage.",
            "None of them moves before you say so.",
        ],
    );
    has_not(&shown, &["Home", "like all others"]);

    add(&mut view, 5, "Door", &["Room: Garage"], "Garage");
    let shown = texts(&mut view);
    has(
        &shown,
        &[
            "Gate then belongs to \"Cottage\", the Wi-Fi of Place: Cottage.",
            "Door then belongs to \"Home\", the Wi-Fi of all devices.",
            "None of them moves before you say so.",
        ],
    );
    rules(&mut view, &all[1..]);
    has(
        &texts(&mut view),
        &["Door stays in the Wi-Fi in which it is."],
    );
}

/// Nobody calls it back.
#[test]
fn whoever_removes_a_wifi_reads_who_still_goes_there() {
    let mut view = house();
    let garage = label(&mut view, "Room: Garage");
    act(&mut view, Act::Remove(Some(garage)));
    let before = view.wifi_question();
    let still = "Only Gate still changes its Wi-Fi, because EvolOS told it already.";
    has_not(&texts(&mut view), &[still]);
    is_in(&mut view, 4, "Old", MoveState::Tries);
    has(&texts(&mut view), &[still]);
    assert_ne!(view.wifi_question(), before, "it says something else now");
}

/// The router is a new one. Nothing can be installed on a device that is not reached.
#[test]
fn a_device_with_old_firmware_that_is_not_reached_needs_the_cable() {
    let mut view = Devices::default();
    for (number, name) in [(1, "Fan"), (2, "Pump")] {
        away(&mut view, number, name, &[], "0.9.0");
        is_in(&mut view, number, "Old", MoveState::Still);
    }
    let help = "EvolOS does not reach these now: Fan, Pump. Are they switched on? If their old \
                Wi-Fi is gone, plug each one in over USB, and say yes on the card that appears. To \
                move without a cable, they need newer firmware.";
    rules(&mut view, &[("", "New")]);
    let shown = page(&mut view);
    has(&shown, &["0 of 2 are in it", help]);
    has_not(&shown, &["see their pages"]);
    view.set_networks(Networks {
        usable: vec!["Third".into()],
        keys: KeysState::Open,
        ..Networks::default()
    });
    act(&mut view, Act::Change(None));
    let shown = act(&mut view, Act::Choose(0));
    has(&shown, &["No device can move there yet.", help]);
    has_not(&shown, &["see their pages"]);
}

/// The router is a new one, and EvolOS started again after the rule had changed.
#[test]
fn devices_that_nobody_heard_from_are_named_with_what_helps() {
    let mut view = Devices::default();
    for (number, name) in [(1, "Fan"), (2, "Pump")] {
        away(&mut view, number, name, &[], "0.9.1");
    }
    rules(&mut view, &[("", "New")]);
    let help = "EvolOS has not heard from these yet: Fan, Pump. Are they switched on? If their old \
                Wi-Fi is gone, plug each one in over USB, and say yes on the card that appears.";
    has(&page(&mut view), &["0 of 2 are in it", help]);
    // After a press, another sentence says that already.
    moving(&mut view, "New", 0, 2, MoveStep::Over(MoveEnd::Unreachable));
    let shown = texts(&mut view);
    has(
        &shown,
        &["EvolOS reached none of the missing ones", "Move them"],
    );
    has_not(&shown, &["If their old Wi-Fi is gone"]);
    // They come back one after the other.
    is_in(&mut view, 1, "New", MoveState::Still);
    add(&mut view, 1, "Fan", &[], "New");
    moving(&mut view, "New", 1, 2, MoveStep::Over(MoveEnd::Unreachable));
    let shown = texts(&mut view);
    has(
        &shown,
        &["1 of 2 is in it", "EvolOS reached none of the missing ones"],
    );
    has_not(&shown, &["none of them"]);
}

/// Another rule can count for it since it was told.
#[test]
fn a_lost_device_does_not_say_what_it_got_last() {
    let mut view = house();
    is_in(&mut view, 3, "Old", MoveState::Away);
    let shown = page(&mut view);
    has(
        &shown,
        &["EvolOS has not reached Porch since it got another Wi-Fi."],
    );
}

/// The first one moved, or nobody would have told the next one.
#[test]
fn a_move_that_stops_later_moved_somebody() {
    for (end, text) in [
        (
            MoveEnd::Password(key(3)),
            "The password was wrong for Porch, so no other device was moved after it.",
        ),
        (
            MoveEnd::Lost(key(3)),
            "it is not the only one. So no other device was moved after it.",
        ),
    ] {
        let mut view = house();
        moving(&mut view, "Home", 2, 3, MoveStep::Over(end));
        has(&page(&mut view), &[text]);
    }
}

/// The card for a new device proposes the Wi-Fi for all.
#[test]
fn a_new_device_gets_the_wifi_of_a_group_only_if_it_is_chosen() {
    let mut view = house();
    is_in(&mut view, 4, "Harbour", MoveState::Still);
    let garage = label(&mut view, "Room: Garage");
    act(&mut view, Act::Change(Some(garage)));
    let shown = act(&mut view, Act::Choose(2));
    has(
        &shown,
        &[
            "Use \"Harbour\" for Room: Garage?",
            "No device has to move now.",
            "For a new device, select \"Another Wi-Fi\" on its card, and then this group.",
        ],
    );
    has_not(&shown, &["with a single yes"]);
    assert_eq!(view.wanted_wifi(None), Some("Home"));
    view.act(Action::Cancel);
    for number in 1..=3 {
        is_in(&mut view, number, "Harbour", MoveState::Still);
    }
    act(&mut view, Act::Change(None));
    let shown = act(&mut view, Act::Choose(2));
    has(&shown, &["Each new one gets this Wi-Fi with a single yes."]);
}
