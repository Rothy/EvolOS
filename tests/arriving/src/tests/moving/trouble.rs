//! A device does not get there, or something ends the move. Nobody else gets the password
//! then, and nothing goes on by itself.

use super::*;

/// What everybody needs whose move did not work out.
#[track_caller]
fn assert_only_one_was_told(home: &mut Home, name: &str) -> usize {
    let [told] = home.who_tried(name)[..] else {
        panic!("{:?}", home.been());
    };
    assert_eq!(home.questions(), 1);
    told
}

#[test]
fn if_the_first_one_goes_back_no_other_one_is_told() {
    let mut home = shed();
    // The access point is off.
    home.around.retain(|(name, _)| *name != NAME);
    choose_for_shed(&mut home, NAME, None);
    move_three(&mut home, NAME);
    let end = home.until_the_end(2 * TURN);
    let first = assert_only_one_was_told(&mut home, NAME);
    assert_eq!(end, MoveEnd::First(home.key_of(first)));
    home.wait_for(
        "went first and did not get there, so no other device was",
        5,
    );
    home.wait_for("does not find \"Harbour\" and is in its old Wi-Fi", 0);
    home.assert_rest();
    home.assert_all_in(&[0, 1, 2, 3], OLD.0, OLD.1);

    // Now it is on. Whoever failed comes last.
    home.around.push((NAME, PASSWORD));
    home.click("Move them");
    move_three(&mut home, NAME);
    assert!(home.wait(TURN, |home| home.who_tried(NAME).len() == 2));
    assert_eq!(home.sensors[first].network().as_deref(), Some(OLD.0));
    assert_eq!(home.until_the_end(3 * TURN), MoveEnd::Done);
    home.assert_all_in(&[0, 1, 2], NAME, PASSWORD);
}

/// The person mistypes the password. It must not stand in the way of the right one.
#[test]
fn a_password_with_a_mistake_is_typed_again() {
    let mut home = shed();
    choose_for_shed(&mut home, OTHER, Some("sevenbrownboats"));
    move_three(&mut home, OTHER);
    let end = home.until_the_end(2 * TURN);
    let first = assert_only_one_was_told(&mut home, OTHER);
    assert_eq!(end, MoveEnd::First(home.key_of(first)));
    home.wait_for("\"Garage\" did not take the password from", 5);
    home.assert_rest();
    assert_eq!(home.pc().stick.keys.as_deref(), Some(KEYS));

    home.click("Type the password again");
    home.wait_for("The password of \"Garage\"", 5);
    home.types(TYPED);
    home.types("\n");
    move_three(&mut home, OTHER);
    assert_eq!(home.until_the_end(3 * TURN), MoveEnd::Done);
    home.assert_all_in(&[0, 1, 2], OTHER, TYPED);
    home.pass(Duration::from_secs(5));
    assert_ne!(home.pc().stick.keys.as_deref(), Some(KEYS), "it is saved");
}

/// The new Wi-Fi is one for guests, which keeps devices apart.
#[test]
fn if_the_first_one_is_away_no_other_one_is_told() {
    let mut home = shed();
    for sensor in &mut home.sensors {
        sensor.apart_in = Some(OTHER);
    }
    choose_for_shed(&mut home, OTHER, Some(TYPED));
    move_three(&mut home, OTHER);
    let first = home.until_joined(OTHER);
    home.wait_for("changes its Wi-Fi now. This can take some minutes.", 5);
    let end = home.until_the_end(AWAY);
    assert_eq!(end, MoveEnd::First(home.key_of(first)));
    assert_only_one_was_told(&mut home, OTHER);
    home.wait_for("EvolOS has not reached", 5);
    home.wait_for("plug it in over USB", 0);
    home.assert_rest();
    let others: Vec<usize> = (0..4).filter(|&at| at != first).collect();
    home.assert_all_in(&others, OLD.0, OLD.1);
    assert_eq!(
        home.pc().stick.keys.as_deref(),
        Some(KEYS),
        "nothing proved it"
    );

    // The person repairs the access point, and it comes back by itself.
    for sensor in &mut home.sensors {
        sensor.apart_in = None;
    }
    home.wait_for("1 of 3 is in it", 300);
    home.never_says("EvolOS has not reached");
    home.assert_rest();
    home.click("Move the other 2");
    home.wait_for("Move 2 devices to \"Garage\"?", 5);
    home.click("Move them");
    assert_eq!(home.until_the_end(2 * TURN), MoveEnd::Done);
    home.assert_all_in(&[0, 1, 2], OTHER, TYPED);
}

/// One of them is lost, and the dialog names it again. The move does not wait for it, and the
/// page still says what helps.
#[test]
fn a_lost_device_does_not_hold_up_the_next_move() {
    let mut home = shed();
    for sensor in &mut home.sensors {
        sensor.apart_in = Some(OTHER);
    }
    choose_for_shed(&mut home, OTHER, Some(TYPED));
    move_three(&mut home, OTHER);
    let first = home.until_joined(OTHER);
    assert!(matches!(home.until_the_end(AWAY), MoveEnd::First(_)));
    for (at, sensor) in home.sensors.iter_mut().enumerate() {
        sensor.apart_in = (at == first).then_some(OTHER);
    }
    home.click("Move them");
    move_three(&mut home, OTHER);
    assert_eq!(home.until_the_end(3 * TURN), MoveEnd::Done);
    home.wait_for("2 of 3 are in it", 5);
    home.wait_for("EvolOS has not reached", 0);
    home.wait_for("If it does not come back, plug it in over USB.", 0);
    home.assert_rest();
}

/// Nobody calls it back, and the person reads that before the rule goes.
#[test]
fn whoever_removes_the_rule_reads_that_one_device_still_goes() {
    let mut home = shed();
    choose_for_shed(&mut home, NAME, None);
    move_three(&mut home, NAME);
    let first = home.until_told(NAME);
    home.pc().click("Remove");
    home.settle();
    home.wait_for(
        "still changes its Wi-Fi, because EvolOS told it already.",
        1,
    );
    home.click("Remove");
    assert_eq!(home.until_the_end(TURN), MoveEnd::Done);
    home.assert_rest();
    assert_eq!(home.who_tried(NAME), [first]);
    assert_joined(&home, first, NAME, PASSWORD);
}

/// Nobody repairs the access point. The person carries the device to this computer.
#[test]
fn the_cable_brings_back_a_device_that_nobody_reaches() {
    let mut home = shed();
    for sensor in &mut home.sensors {
        sensor.apart_in = Some(OTHER);
    }
    choose_for_shed(&mut home, OTHER, Some(TYPED));
    move_three(&mut home, OTHER);
    let first = home.until_joined(OTHER);
    assert!(matches!(home.until_the_end(AWAY), MoveEnd::First(_)));
    home.sensors[first].power(false);
    home.plug(0, first);
    home.wait_for("but this computer does not reach it there.", 60);
    home.click("Another Wi-Fi");
    home.click("A Wi-Fi that is not here");
    type_wifi(&mut home, OLD.0, OLD.1);
    home.wait_for("is in your Wi-Fi again.", 90);
    home.assert_all_in(&[0, 1, 2, 3], OLD.0, OLD.1);
    assert_eq!(home.who_tried(OTHER), [first]);
}

/// Somebody changes the password at the router in the middle.
#[test]
fn a_wrong_password_later_stops_it() {
    let mut home = shed();
    choose_for_shed(&mut home, OTHER, Some(TYPED));
    move_three(&mut home, OTHER);
    let first = home.until_joined(OTHER);
    home.around = vec![OLD, (NAME, PASSWORD), (OTHER, "sevenbrownboats")];
    let end = home.until_the_end(2 * TURN);
    let told = home.who_tried(OTHER);
    assert_eq!((told.len(), home.questions()), (2, 2));
    let second = told.into_iter().find(|&at| at != first).unwrap();
    assert_eq!(end, MoveEnd::Password(home.key_of(second)));
    home.wait_for("The password was wrong for", 5);
    home.wait_for("Type the password again", 0);
    home.assert_rest();
    assert_eq!(home.sensors[second].been, [OLD.0, OTHER, OLD.0]);
    assert_joined(&home, second, OLD.0, OLD.1);
}

#[test]
fn a_second_one_that_is_away_stops_it() {
    let mut home = house(5);
    open_page(&mut home);
    home.click("Choose a Wi-Fi");
    choose(&mut home, OTHER, Some(TYPED));
    home.wait_for("Move 5 devices to \"Garage\"?", 5);
    home.click("Move them");
    let first = home.until_joined(OTHER);
    for (at, sensor) in home.sensors.iter_mut().enumerate() {
        sensor.apart_in = (at != first).then_some(OTHER);
    }
    let end = home.until_the_end(2 * AWAY);
    assert!(matches!(end, MoveEnd::Lost(_)), "{end:?}");
    assert_eq!((home.who_tried(OTHER).len(), home.questions()), (3, 3));
    home.wait_for(
        "and it is not the only one. So no other device was moved after it.",
        5,
    );
    home.assert_rest();
}

#[test]
fn a_person_stops_it() {
    let mut home = shed();
    choose_for_shed(&mut home, NAME, None);
    move_three(&mut home, NAME);
    let first = home.until_told(NAME);
    home.pc().click("Stop");
    home.settle();
    assert_eq!(home.end(), Some(MoveEnd::Stopped));
    // Nobody calls back the one that was told, and the page says where it is.
    home.wait_for("1 of 3 is in it", TURN);
    home.wait_for("You stopped the move. The others stay where they are.", 0);
    home.assert_rest();
    assert_eq!(assert_only_one_was_told(&mut home, NAME), first);
    assert_joined(&home, first, NAME, PASSWORD);
}

/// Lets something happen in the middle of a move, at another moment each time, until the
/// move is over before it happens. Returns how often it did.
fn at_every_moment(happens: impl Fn(&mut Home)) -> usize {
    for moment in 0.. {
        let mut home = shed();
        choose_for_shed(&mut home, NAME, None);
        move_three(&mut home, NAME);
        home.pass(Duration::from_millis(500) * moment);
        if home.end().is_some() {
            return moment as usize;
        }
        happens(&mut home);
        // Whoever was told is there, and nobody lost its way.
        for at in 0..4 {
            let is_there = home.who_tried(NAME).contains(&at);
            let (name, password) = if is_there { (NAME, PASSWORD) } else { OLD };
            assert_joined(&home, at, name, password);
        }
        // A person goes on.
        open_page(&mut home);
        let there = home.who_tried(NAME).len();
        let label = match there {
            0 => "Move them",
            1 => "Move the other 2",
            2 => "Move the other one",
            _ => continue,
        };
        home.click(label);
        home.pass(Duration::from_secs(2));
        if home
            .pc()
            .sees()
            .contains("The Wi-Fi is in your file of keys.")
        {
            home.types(PASSPHRASE);
            home.types("\n");
            home.wait_for("Harbour\"?", 30);
        }
        home.click(if there == 2 { "Move it" } else { "Move them" });
        assert_eq!(home.until_the_end(3 * TURN), MoveEnd::Done);
        home.assert_all_in(&[0, 1, 2], NAME, PASSWORD);
        assert_joined(&home, 3, OLD.0, OLD.1);
    }
    unreachable!("a move has an end");
}

#[test]
fn after_a_power_cut_nothing_goes_on_by_itself() {
    let count = at_every_moment(|home| {
        home.restart();
        let (asked, tried) = (home.questions(), home.who_tried(NAME));
        open_keys(home);
        assert!(home.wait(180, all_are_reached));
        home.assert_rest();
        assert_eq!(home.moving(), None);
        assert_eq!(home.questions(), asked);
        // One can have had the request already.
        assert!(home.who_tried(NAME).len() <= tried.len() + 1);
        assert!(
            home.who_tried(NAME).len() <= asked,
            "each one has its question"
        );
    });
    assert!(count > 10, "{count}");
}

/// The cell `keys` crashes. It has let nothing after that.
#[test]
fn no_other_device_moves_after_the_keys_crashed() {
    let count = at_every_moment(|home| {
        home.crash_keys();
        let asked = home.questions();
        let end = home.until_the_end(2 * TURN);
        assert!(
            matches!(end, MoveEnd::NoPassword | MoveEnd::Done),
            "{end:?}"
        );
        assert!(home.questions() <= asked + 1);
        let given = home.count_sent(Service::DeviceWifi, "keys", |_| true);
        home.assert_rest();
        assert!(home.who_tried(NAME).len() <= given);
    });
    assert!(count > 10, "{count}");
}

/// The cell `keys` crashes, so the file is closed and nothing is let any more.
#[test]
fn closed_keys_end_it_and_a_person_goes_on() {
    let mut home = shed();
    choose_for_shed(&mut home, NAME, None);
    move_three(&mut home, NAME);
    let first = home.until_told(NAME);
    home.crash_keys();
    assert_eq!(home.until_the_end(2 * TURN), MoveEnd::NoPassword);
    assert_eq!(home.who_tried(NAME), [first]);
    home.assert_rest();

    home.wait_for("EvolOS had no password for \"Harbour\" any more", 0);
    home.click("Move the other 2");
    home.wait_for("The Wi-Fi is in your file of keys.", 5);
    home.types(PASSPHRASE);
    home.types("\n");
    // Whoever opens them has not agreed to anything yet.
    home.wait_for("Move 2 devices to \"Harbour\"?", 30);
    home.assert_rest();
    home.click("Move them");
    assert_eq!(home.until_the_end(2 * TURN), MoveEnd::Done);
    home.assert_all_in(&[0, 1, 2], NAME, PASSWORD);
}

/// The dialog of the page opens the file, too.
#[test]
fn keys_that_are_closed_from_the_start_open_on_the_way() {
    let mut home = shed();
    home.restart();
    home.wait_for("Open your keys", 10);
    home.click("Continue without your keys");
    assert!(home.wait(180, all_are_reached));
    open_page(&mut home);
    home.click("Another Wi-Fi for a group");
    home.click(GROUP);
    home.wait_for("The Wi-Fi is in your file of keys.", 5);
    home.types(PASSPHRASE);
    home.types("\n");
    home.wait_for("Which Wi-Fi for Room: Shed?", 30);
    home.click(NAME);
    move_three(&mut home, NAME);
    assert_eq!(home.until_the_end(3 * TURN), MoveEnd::Done);
    home.assert_all_in(&[0, 1, 2], NAME, PASSWORD);
}

/// It could keep a Wi-Fi in which it never was.
#[test]
fn a_device_with_old_firmware_stays_and_holds_up_nobody() {
    let mut home = house_with(3, None, |number, sensor| {
        if number == 1 {
            sensor.device.board.set_firmware("0.9.0");
        }
    });
    tag(&mut home, &[0, 1, 2]);
    choose_for_shed(&mut home, NAME, None);
    home.wait_for("Move 2 devices to \"Harbour\"?", 5);
    home.wait_for("Thermometer, Thermometer 3", 0);
    home.wait_for(
        "Thermometer 2 stays where it is until it has newer firmware",
        0,
    );
    home.click("Move them");
    assert_eq!(home.until_the_end(2 * TURN), MoveEnd::Done);
    home.assert_all_in(&[0, 2], NAME, PASSWORD);
    home.wait_for("2 of 3 are in it", 5);
    home.wait_for(
        "Thermometer 2 stays where it is until it has newer firmware",
        0,
    );
    home.never_says("Move the other one");
    home.assert_rest();
    assert_eq!(home.sensors[1].been, [OLD.0]);
}
