//! What can go wrong while devices move, and when nobody else is told any more.

use super::*;
use evolos_device::{Change, Link, NetworkStatus, Refusal, Reply, Right};
use evolos_protocol::DeviceSetup;
use evolos_unit::Part;

/// The longest that a device can need until EvolOS gives it up, with some room.
const LONGEST: u64 = 10 * 60;

impl World {
    /// Devices in it are not reached any more.
    fn hide(&mut self, network: &str) {
        self.networks.get_mut(network).unwrap().is_reached = false;
    }

    /// The other one of two.
    fn other(&self) -> usize {
        1 - self.told[0]
    }
}

#[test]
fn if_the_first_one_goes_back_no_other_one_is_told() {
    for (trouble, verdicts) in [
        (NetworkProblem::NotFound, &[][..]),
        (NetworkProblem::NoAddress, &[]),
        (NetworkProblem::Password, &[false]),
    ] {
        let mut world = World::new(3);
        for radio in &mut world.radios {
            radio.trouble = Some(trouble);
        }
        world.press_all();
        let end = world.until_the_end();
        let first = world.told[0];
        assert_eq!(end, MoveEnd::First(world.key(first)));
        assert_eq!(world.state(first), MoveState::Failed(trouble));
        assert!(world.is_in(first, "Old"));
        for number in (0..3).filter(|number| *number != first) {
            assert_eq!(world.state(number), MoveState::Still);
        }
        assert_eq!((world.told.len(), world.counts()), (1, (0, 3)));
        assert_eq!(world.verdicts(), verdicts);
        world.assert_quiet();
        // It stays on the page until somebody presses again.
        assert_eq!(world.state(first), MoveState::Failed(trouble));
    }
}

/// A person repairs it and presses again. The one that failed comes last.
#[test]
fn after_a_failure_another_one_goes_first() {
    let mut world = World::new(2);
    world.networks.get_mut("New").unwrap().password = "what-it-is-now";
    world.keys = Keys::KnowsNothing;
    world.press_all();
    assert_eq!(world.until_the_end(), MoveEnd::NoPassword);
    world.keys = Keys::Answers(Duration::ZERO);
    for radio in &mut world.radios {
        radio.trouble = Some(NetworkProblem::NotFound);
    }
    world.press_all();
    world.until_the_end();
    for radio in &mut world.radios {
        radio.trouble = None;
    }
    let (first, other) = (world.told[0], world.other());
    world.press_all();
    assert_eq!(world.state(first), MoveState::Waits);
    assert_eq!(world.until_the_end(), MoveEnd::Done);
    assert_eq!(world.told, [first, other, first]);
    assert_eq!(world.counts(), (2, 2));
}

/// The new Wi-Fi works, but EvolOS does not reach it. The device keeps it.
#[test]
fn if_the_first_one_is_away_no_other_one_is_told() {
    let mut world = World::new(3);
    world.hide("New");
    world.press_all();
    let start = world.home.now;
    let end = world.until_the_end();
    let first = world.told[0];
    assert_eq!(end, MoveEnd::First(world.key(first)));
    assert!(world.home.now - start < Duration::from_secs(LONGEST));
    assert_eq!(world.state(first), MoveState::Away);
    assert_eq!((world.told.len(), world.verdicts()), (1, vec![]));
    world.assert_quiet();

    // Somebody connects the two networks. Still, nobody else is told.
    world.home.things[first].is_on = true;
    world.assert_quiet();
    assert_eq!(world.state(first), MoveState::Still);
    assert_eq!(world.wifi_of(first).has, Some(wifi("New")));
}

/// It says so later, if it was only slow.
#[test]
fn a_device_that_was_away_says_what_went_wrong() {
    let mut world = World::new(2);
    world.hide("New");
    world.press_all();
    world.until_the_end();
    let first = world.told[0];
    world.home.things[first].device.claims = |request| {
        matches!(request, Request::Network).then(|| {
            Reply::Network(NetworkStatus {
                kept: Some("Old".try_into().unwrap()),
                link: Link::Connected {
                    name: "Old".try_into().unwrap(),
                    addresses: addresses(1, 0),
                    signal: -50,
                },
                change: Change::Failed("New".try_into().unwrap(), NetworkProblem::Silent),
            })
        })
    };
    world.home.things[first].is_on = true;
    world.seconds(120);
    let state = MoveState::Failed(NetworkProblem::Silent);
    assert_eq!(world.state(first), state);
    assert_eq!(world.told.len(), 1);
}

#[test]
fn a_later_failure_does_not_stop_the_others() {
    let mut world = World::new(4);
    world.press_all();
    world.until(|world| world.told.len() == 1);
    let first = world.told[0];
    let bad = (0..4).filter(|number| *number != first).take(2);
    let bad: Vec<usize> = bad.collect();
    for number in &bad {
        world.radios[*number].trouble = Some(NetworkProblem::NotFound);
    }
    assert_eq!(world.until_the_end(), MoveEnd::Done);
    assert_eq!((world.told.len(), world.counts()), (4, (2, 4)));
    for number in bad {
        assert!(world.is_in(number, "Old"));
        assert_eq!(
            world.state(number),
            MoveState::Failed(NetworkProblem::NotFound)
        );
    }
    world.assert_quiet();
}

/// Devices with a weak signal say that, too. But if not, the network got a new password.
#[test]
fn a_wrong_password_after_the_proof_stops_it() {
    let mut world = World::new(4);
    world.press_all();
    world.until(|world| world.counts().0 == 1);
    let first = world.told[0];
    for radio in &mut world.radios {
        radio.trouble = Some(NetworkProblem::Password);
    }
    let end = world.until_the_end();
    let wrong = world.told[1];
    assert_ne!(wrong, first);
    assert_eq!(end, MoveEnd::Password(world.key(wrong)));
    assert_eq!((world.told.len(), world.counts()), (2, (1, 4)));
    // `keys` heard already that it is right.
    assert_eq!(world.verdicts(), [true]);
    world.assert_quiet();
}

#[test]
fn it_stops_when_a_second_one_is_away() {
    let mut world = World::new(5);
    world.press_all();
    world.until(|world| world.counts().0 == 1);
    world.hide("New");
    let end = world.until_the_end();
    assert_eq!(world.told.len(), 3);
    let (one, two) = (world.told[1], world.told[2]);
    assert_eq!(end, MoveEnd::Lost(world.key(two)));
    for number in [one, two] {
        assert_eq!(world.state(number), MoveState::Away);
    }
    world.assert_quiet();
}

#[test]
fn it_goes_on_when_one_is_away() {
    let mut world = World::new(4);
    world.press_all();
    world.until(|world| world.counts().0 == 1);
    world.hide("New");
    world.until(|world| world.told.len() == 2 && world.is_in(world.told[1], "New"));
    world.networks.get_mut("New").unwrap().is_reached = true;
    assert_eq!(world.until_the_end(), MoveEnd::Done);
    assert_eq!((world.told.len(), world.counts()), (4, (3, 4)));
    assert_eq!(world.state(world.told[1]), MoveState::Away);
}

/// The power goes at each second of a turn, and once more while nobody moves. What was
/// told before ends by itself, but nobody else is told, and nobody asks for a password.
#[test]
fn nothing_goes_on_by_itself_after_a_restart() {
    let mut turns = BTreeSet::new();
    for after in 0..30 {
        let mut world = World::new(3);
        world.press_all();
        world.seconds(after);
        let (told, gives) = (world.told.len(), world.gives());
        turns.insert((told, gives));
        world.home.start_again();
        world.home.events.clear();
        // What was on its way to the old cell arrives at the new one.
        world.seconds(LONGEST);
        assert_eq!((world.told.len(), world.gives()), (told, gives), "{after}");
        assert_eq!(world.moving(), None);
        let there = (0..3).filter(|number| world.is_in(*number, "New"));
        assert_eq!(there.count(), told, "whoever was told arrives");
        for number in 0..3 {
            assert_eq!(world.state(number), MoveState::Still);
        }
        // A press goes on with the rest.
        world.press_all();
        assert_eq!(world.until_the_end(), MoveEnd::Done);
        assert_eq!((world.told.len(), world.counts()), (3, (3, 3)));
    }
    for part in [(0, 1), (1, 1), (1, 2), (2, 2), (2, 3), (3, 3)] {
        assert!(turns.contains(&part), "{part:?} is not in {turns:?}");
    }
}

/// The same, while the first one is away or goes back.
#[test]
fn a_failure_is_not_repeated_after_a_restart() {
    for after in [10, 60, 150, 250, 400] {
        for is_reached in [true, false] {
            let mut world = World::new(2);
            world.networks.get_mut("New").unwrap().is_reached = is_reached;
            if is_reached {
                world.radios[0].trouble = Some(NetworkProblem::NotFound);
                world.radios[1].trouble = Some(NetworkProblem::NotFound);
            }
            world.press_all();
            world.seconds(after);
            assert_eq!(world.told.len(), 1);
            world.home.start_again();
            world.assert_quiet();
        }
    }
}

#[test]
fn a_stop_before_the_request_tells_nobody() {
    let mut world = World::new(3);
    world.keys = Keys::Answers(Duration::from_secs(20));
    world.press_all();
    world.until(|world| world.gives() == 1);
    world.home.chat(DevicesRequest::StopMoving);
    world.seconds(1);
    assert_eq!(world.end(), Some(MoveEnd::Stopped));
    // The answer comes after that.
    world.assert_quiet();
    assert_eq!((world.told.len(), world.verdicts()), (0, vec![]));
    for number in 0..3 {
        assert_eq!(world.state(number), MoveState::Still);
    }
}

#[test]
fn a_stop_does_not_call_back_whoever_was_told() {
    let mut world = World::new(3);
    world.press_all();
    world.until(|world| world.told.len() == 1);
    world.home.chat(DevicesRequest::StopMoving);
    world.seconds(1);
    let first = world.told[0];
    assert_eq!(world.end(), Some(MoveEnd::Stopped));
    assert_eq!(world.state(first), MoveState::Tries);
    world.seconds(60);
    assert_eq!(world.state(first), MoveState::Still);
    assert_eq!(world.counts(), (1, 3));
    assert_eq!(world.verdicts(), [true], "it is right all the same");
    assert_eq!(world.end(), Some(MoveEnd::Stopped));
    world.assert_quiet();
}

/// A person changes the mind twice, while the first one still tries.
#[test]
fn a_new_move_waits_for_the_last_device_of_the_old_one() {
    let mut world = World::new(2);
    world.networks.remove("Third");
    world.rule("", Some("Third"));
    let all = world.keys();
    assert_eq!(world.press("Third", &all), None);
    world.until(|world| world.told.len() == 1);
    world.home.chat(DevicesRequest::StopMoving);
    world.rule("", Some("New"));
    let first = world.told[0];
    assert_eq!(world.press("New", &all), None);
    world.seconds(30);
    assert_eq!(world.state(first), MoveState::Tries);
    assert_eq!(world.told.len(), 1, "it is still on its way");
    let step = MoveStep::Before(world.key(first));
    assert_eq!(world.moving().map(|it| it.step), Some(step));
    assert_eq!(world.until_the_end(), MoveEnd::Done);
    assert_eq!((world.told.len(), world.counts()), (3, (2, 2)));
    assert!(world.is_in(0, "New") && world.is_in(1, "New"));
}

#[test]
fn without_a_password_nobody_is_told() {
    for keys in [Keys::KnowsNothing, Keys::Silent] {
        let mut world = World::new(2);
        world.keys = keys;
        world.press_all();
        assert_eq!(world.until_the_end(), MoveEnd::NoPassword);
        assert_eq!((world.told.len(), world.gives()), (0, 1));
        assert_eq!(world.state(0), MoveState::Still);
        world.assert_quiet();
    }
    // The cell `keys` starts again. The new one counts from the beginning.
    let mut world = World::new(2);
    world.keys = Keys::Answers(Duration::from_secs(10));
    world.press_all();
    world.until(|world| world.gives() == 1);
    world.home.center.keys_lost();
    world.assert_quiet();
    assert_eq!(world.end(), Some(MoveEnd::NoPassword));
    assert_eq!(world.told.len(), 0);
}

/// Another network than the one that was asked for, or a password that no device takes.
#[test]
fn an_answer_that_does_not_fit_tells_nobody() {
    let long = "x".repeat(64);
    for (name, password) in [
        ("Third", SECRET),
        ("New", ""),
        ("New", "short"),
        ("New", &long),
    ] {
        let mut world = World::new(1);
        world.keys = Keys::Silent;
        world.press_all();
        world.until(|world| world.gives() == 1);
        let number = world.last_question();
        for number in [number + 1, number] {
            let (name, password) = (name.into(), password.into());
            let login = WifiLogin { name, password };
            let event = DeviceWifiEvent::Given { number, login };
            let effects = world.home.center.keys(event, world.home.now);
            world.home.follow(effects);
        }
        world.seconds(5);
        assert_eq!(world.end(), Some(MoveEnd::NoPassword), "{password}");
        world.assert_quiet();
        assert_eq!(world.told.len(), 0);
    }
}

/// It belongs to a press that a person took back. The next press has a question of its own.
#[test]
fn an_old_answer_does_not_count_for_a_new_question() {
    let mut world = World::new(1);
    world.keys = Keys::Silent;
    world.press_all();
    world.until(|world| world.gives() == 1);
    let old = world.last_question();
    world.home.chat(DevicesRequest::StopMoving);
    world.press_all();
    world.until(|world| world.gives() == 2);
    let new = world.last_question();
    world.give(old);
    world.seconds(5);
    assert_eq!((world.told.len(), world.end()), (0, None));
    world.give(new);
    assert_eq!(world.until_the_end(), MoveEnd::Done);
    assert_eq!(world.told, [0]);
}

/// The device never gets the request, and still says what went wrong the time before.
#[test]
fn an_old_failure_does_not_count_for_a_new_move() {
    let mut world = World::new(1);
    world.radios[0].trouble = Some(NetworkProblem::NotFound);
    world.press_all();
    world.until_the_end();
    world.radios[0].trouble = None;
    world.keys = Keys::Silent;
    world.press_all();
    world.until(|world| world.gives() == 2);
    world.home.things[0].is_deaf = true;
    world.give(world.last_question());
    world.seconds(8);
    world.home.things[0].is_deaf = false;
    world.keys = Keys::Answers(Duration::ZERO);
    assert_eq!(world.until_the_end(), MoveEnd::Done);
    assert_eq!((world.told.len(), world.gives()), (2, 3));
    assert!(world.is_in(0, "New"));
}

/// A handover can wait for something else. From its start on, nobody is told any more.
#[test]
fn a_move_ends_as_soon_as_the_devices_change_hands() {
    let mut world = World::new(3);
    world.press_all();
    world.until(|world| world.told.len() == 1);
    world.home.center.devices.seat_mut().pause(true);
    world.seconds(1);
    assert_eq!(world.end(), Some(MoveEnd::Replaced));
    // The other one does not take them after all.
    world.home.center.devices.seat_mut().pause(false);
    world.assert_quiet();
    assert_eq!(world.told.len(), 1);
    assert_eq!(world.counts(), (1, 3), "the one that was told arrives");
}

#[test]
fn if_nobody_is_reached_nothing_begins() {
    let mut world = World::new(2);
    world.home.pull_out(0);
    world.home.pull_out(1);
    world.seconds(10);
    world.press_all();
    world.seconds(1);
    assert_eq!(world.end(), Some(MoveEnd::Unreachable));
    world.home.things[0].is_on = true;
    world.home.things[1].is_on = true;
    world.assert_quiet();
    assert_eq!((world.told.len(), world.gives()), (0, 0));
}

/// No question for a password leads to nothing.
#[test]
fn a_device_that_cannot_move_keeps_nobody_waiting() {
    let mut world = World::new(3);
    world.allow(0, Rights::default());
    world.home.things[1].device.board.set_firmware("0.9.0");
    world.home.start_again();
    world.seconds(20);
    world.press_all();
    assert_eq!(world.until_the_end(), MoveEnd::Done);
    let unseen = DeviceProblem::Missing(Right::Observe);
    assert_eq!(world.state(0), MoveState::NotMoved(unseen));
    let old = MoveState::NotMoved(DeviceProblem::OldFirmware);
    assert_eq!(world.state(1), old);
    assert_eq!((world.told.as_slice(), world.gives()), (&[2][..], 1));
    assert_eq!(world.counts(), (1, 3));
}

#[test]
fn a_device_that_refuses_keeps_nobody_waiting() {
    let mut world = World::new(3);
    for number in [0, 1] {
        world.radios[number].refuses = true;
        world.home.things[number].device.claims = |request| {
            matches!(request, Request::Join(_)).then_some(Reply::Refused(Refusal::NotSaved))
        };
        world.home.things[number].device.is_silent = |_| false;
    }
    world.press_all();
    assert_eq!(world.until_the_end(), MoveEnd::Done);
    let refused = DeviceProblem::Refused(Refusal::NotSaved);
    for number in [0, 1] {
        assert_eq!(world.state(number), MoveState::NotMoved(refused.clone()));
    }
    assert_eq!((world.told.as_slice(), world.counts()), (&[2][..], (1, 3)));
}

/// It starts again before it joins, so it forgets the new Wi-Fi. That can be bad luck
/// once.
#[test]
fn a_device_that_starts_again_is_told_twice() {
    let mut world = World::new(2);
    world.press_all();
    world.radios[0].restarts = true;
    world.radios[1].restarts = true;
    world.until(|world| world.told.len() == 1);
    world.radios[0].restarts = false;
    world.radios[1].restarts = false;
    assert_eq!(world.until_the_end(), MoveEnd::Done);
    assert_eq!((world.told.len(), world.counts()), (3, (2, 2)));
    assert_eq!(world.told[0], world.told[1]);

    let mut world = World::new(2);
    world.radios[0].restarts = true;
    world.radios[1].restarts = true;
    world.press_all();
    let end = world.until_the_end();
    let first = world.told[0];
    assert_eq!(end, MoveEnd::First(world.key(first)));
    assert_eq!(world.told, [first, first]);
    let unknown = MoveState::NotMoved(DeviceProblem::Unconfirmed);
    assert_eq!(world.state(first), unknown);
    assert_eq!(world.verdicts(), []);
}

#[test]
fn a_device_that_is_removed_does_not_hold_up_the_others() {
    let mut world = World::new(4);
    world.press_all();
    world.until(|world| world.told.len() == 2);
    world.take(world.told[1], Hand::Removes);
    assert_eq!(world.until_the_end(), MoveEnd::Done);
    assert_eq!((world.told.len(), world.counts()), (4, (3, 3)));
}

/// How a person takes care of a device.
#[derive(Clone, Copy, Debug)]
enum Hand {
    Cable,
    Page,
    Removes,
}

impl World {
    fn take(&mut self, number: usize, hand: Hand) {
        let device = self.key(number);
        match hand {
            Hand::Cable => self.home.center.at_cable(device),
            Hand::Page => {
                let access = Access {
                    name: "Third".try_into().unwrap(),
                    password: Password(SECRET.try_into().unwrap()),
                };
                let setup = DeviceSetup::Join(access);
                let id = 1;
                self.home.chat(DevicesRequest::Setup { id, device, setup });
            }
            Hand::Removes => {
                (self.radios[number].is_gone, self.radios[number].next) = (true, None);
                self.home.chat(DevicesRequest::Remove { device });
            }
        }
    }

    /// The last one that was told is in the new Wi-Fi, and nobody has judged it.
    fn until_lost(&mut self, count: usize) -> usize {
        self.until(|world| {
            let last = world.told.last();
            world.told.len() == count && last.is_some_and(|last| world.is_in(*last, "New"))
        });
        self.told[count - 1]
    }
}

/// Nobody has proved the Wi-Fi then, so the next one would only get lost, too.
#[test]
fn a_person_who_takes_the_first_one_ends_the_move() {
    for hand in [Hand::Cable, Hand::Page, Hand::Removes] {
        let mut world = World::new(5);
        world.hide("New");
        world.press_all();
        let first = world.until_lost(1);
        let key = world.key(first);
        world.take(first, hand);
        world.assert_quiet();
        assert_eq!(world.end(), Some(MoveEnd::First(key)), "{hand:?}");
        assert_eq!(world.told, [first], "{hand:?}");
    }
}

/// It came back to the cable, or is gone for good. Either way EvolOS lost it.
#[test]
fn a_device_that_a_person_takes_counts_as_away() {
    for hand in [Hand::Cable, Hand::Page, Hand::Removes] {
        for is_judged in [false, true] {
            let mut world = World::new(5);
            world.press_all();
            world.until(|world| world.counts().0 == 1);
            world.hide("New");
            let one = world.until_lost(2);
            if is_judged {
                world.until(|world| world.state(one) == MoveState::Away);
            }
            world.take(one, hand);
            let two = world.until_lost(3);
            let key = world.key(two);
            world.take(two, hand);
            world.assert_quiet();
            assert_eq!(world.end(), Some(MoveEnd::Lost(key)), "{hand:?}");
            assert_eq!(world.told.len(), 3, "{hand:?}");
        }
    }
}

/// It got the new Wi-Fi at the cable, and EvolOS reaches it there.
#[test]
fn a_device_that_a_person_brings_there_is_not_away() {
    let mut world = World::new(5);
    world.press_all();
    world.until(|world| world.counts().0 == 1);
    world.hide("New");
    for count in [2, 3] {
        let one = world.until_lost(count);
        world.take(one, Hand::Cable);
        world.home.things[one].is_on = true;
        world.until(|world| world.wifi_of(one).has == Some(wifi("New")));
    }
    world.networks.get_mut("New").unwrap().is_reached = true;
    assert_eq!(world.until_the_end(), MoveEnd::Done);
    assert_eq!(world.told.len(), 5);
}

/// What the first one showed was true for the first yes, maybe days ago.
#[test]
fn each_yes_needs_a_first_one_of_its_own() {
    let begin = || {
        let mut world = World::new(5);
        world.home.pull_out(3);
        let all = world.keys();
        assert_eq!(world.press("New", &[all[0], all[3]]), None);
        world.until(|world| world.moving().is_some_and(|it| it.step == MoveStep::Waits));
        assert_eq!((&world.told[..], world.verdicts()), (&[0][..], vec![true]));
        world.seconds(3600);
        (world, [all[1], all[2], all[4]])
    };
    let (mut world, others) = begin();
    world.hide("New");
    assert_eq!(world.press("New", &others), None);
    let end = world.until_the_end();
    assert_eq!(world.told.len(), 2, "one got lost, and no other one");
    assert_eq!(end, MoveEnd::First(world.key(world.told[1])));

    let (mut world, others) = begin();
    assert_eq!(world.press("New", &others), None);
    world.until(|world| world.counts().0 == 4);
    assert_eq!(world.verdicts(), [true, true], "`keys` saves what is new");

    // Somebody mistyped it.
    let (mut world, others) = begin();
    world.networks.get_mut("New").unwrap().password = "what-it-is-now";
    for number in [1, 2, 4] {
        world.radios[number].trouble = Some(NetworkProblem::Password);
    }
    assert_eq!(world.press("New", &others), None);
    let end = world.until_the_end();
    assert_eq!(end, MoveEnd::First(world.key(world.told[1])));
    assert_eq!(world.verdicts(), [true, false], "`keys` forgets it");
}

/// The one on its way had the first yes, so it says nothing about the second one.
#[test]
fn a_device_on_its_way_proves_nothing_for_a_later_yes() {
    let mut world = World::new(4);
    let all = world.keys();
    assert_eq!(world.press("New", &all[..1]), None);
    world.until(|world| world.told.len() == 1);
    assert_eq!(world.press("New", &all[1..]), None);
    world.until(|world| world.counts().0 == 1);
    world.hide("New");
    let end = world.until_the_end();
    assert_eq!(
        (end, world.told.len()),
        (MoveEnd::First(world.key(world.told[1])), 2)
    );
}

/// Nobody would ever move it there, so nobody waits for it.
#[test]
fn a_device_that_waits_is_left_out_as_soon_as_its_rule_goes() {
    for change in [0, 1, 2] {
        let mut world = World::without_rule(3);
        for number in 0..3 {
            world.tag(number, "Room: Garage");
        }
        world.rule("Room: Garage", Some("New"));
        world.home.pull_out(2);
        world.press_all();
        world.until(|world| world.moving().is_some_and(|it| it.step == MoveStep::Waits));
        match change {
            0 => world.rule("Room: Garage", None),
            1 => world.rule("Room: Garage", Some("Third")),
            _ => world.tag(2, ""),
        }
        world.seconds(2);
        assert_eq!(world.end(), Some(MoveEnd::Done));
        assert_eq!((world.counts(), world.state(2)), ((2, 2), MoveState::Still));
    }
}

/// What a person does at the device itself is newer than the press.
#[test]
fn a_wi_fi_from_the_page_or_the_cable_goes_first() {
    for is_cable in [false, true] {
        let mut world = World::new(1);
        world.keys = Keys::Answers(Duration::from_secs(20));
        world.press_all();
        world.until(|world| world.gives() == 1);
        let device = world.key(0);
        if is_cable {
            world.home.center.at_cable(device);
        } else {
            let access = Access {
                name: "Third".try_into().unwrap(),
                password: Password(SECRET.try_into().unwrap()),
            };
            let setup = DeviceSetup::Join(access);
            world.home.chat(DevicesRequest::Setup {
                id: 1,
                device,
                setup,
            });
        }
        assert_eq!(world.until_the_end(), MoveEnd::Done);
        world.seconds(60);
        assert!(!world.is_in(0, "New"));
        assert_eq!(world.is_in(0, "Third"), !is_cable);
        assert_eq!((world.gives(), world.state(0)), (1, MoveState::Still));
    }
}

/// While EvolOS has no network itself, it cannot say that a device is away.
#[test]
fn no_time_passes_while_evolos_has_no_network() {
    let mut world = World::new(2);
    world.press_all();
    world.until(|world| world.told.len() == 1);
    let effects = world.home.center.network_lost(world.home.now);
    world.home.follow(effects);
    world.seconds(3600);
    assert_eq!((world.end(), world.told.len()), (None, 1));
    let effects = world.home.center.network_connected(world.home.now);
    world.home.follow(effects);
    assert_eq!(world.until_the_end(), MoveEnd::Done);
    assert_eq!(world.counts(), (2, 2));
}

/// Automation and a person can still use the others meanwhile, and the one whose turn it is
/// answers after it.
#[test]
fn devices_can_be_used_while_others_move() {
    let mut world = World::new(3);
    world.home.accept_all();
    world.press_all();
    world.until(|world| world.told.len() == 1);
    let other = (0..3).find(|number| *number != world.told[0]).unwrap();
    let device = world.key(other);
    let light = world
        .home
        .infos()
        .into_iter()
        .find(|info| info.key == device);
    assert!(light.is_some_and(|info| info.is_connected));
    world.home.chat(DevicesRequest::Switch {
        id: 7,
        device,
        function: "light".into(),
        on: true,
        agreed: true,
    });
    assert!(world.home.is_on(other));
    assert_eq!(world.until_the_end(), MoveEnd::Done);
}
