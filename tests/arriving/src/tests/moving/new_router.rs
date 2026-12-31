//! The router is a new one, or somebody takes care of a device in the middle of a move. The
//! page says what is true then, and no other device gets lost.

use super::*;

/// The first one is in a Wi-Fi in which nobody reaches it, and the person gets it back with
/// the cable before EvolOS has given it up.
#[test]
fn whoever_helps_the_first_one_loses_no_other_one() {
    let mut home = shed();
    for sensor in &mut home.sensors {
        sensor.apart_in = Some(OTHER);
    }
    choose_for_shed(&mut home, OTHER, Some(TYPED));
    move_three(&mut home, OTHER);
    let first = home.until_joined(OTHER);
    home.sensors[first].power(false);
    home.plug(0, first);
    home.wait_for("but this computer does not reach it there.", 60);
    assert_eq!(home.end(), None, "it is still its turn");
    home.click("Another Wi-Fi");
    home.click("A Wi-Fi that is not here");
    type_wifi(&mut home, OLD.0, OLD.1);
    home.wait_for("is in your Wi-Fi again.", 90);
    assert_eq!(home.end(), Some(MoveEnd::First(home.key_of(first))));
    home.pass(Duration::from_secs(AWAY));
    assert_eq!(home.who_tried(OTHER), [first]);
    home.assert_all_in(&[0, 1, 2, 3], OLD.0, OLD.1);
}

/// The old one is gone since this computer was off, so EvolOS has heard from nobody.
#[test]
fn a_new_router_leaves_the_person_with_a_way_on() {
    let mut home = house(3);
    home.around.retain(|one| *one != OLD);
    for sensor in &mut home.sensors {
        sensor.power(false);
        sensor.power(true);
    }
    home.restart();
    open_keys(&mut home);
    home.pass(Duration::from_secs(120));
    open_page(&mut home);
    home.click("Choose a Wi-Fi");
    choose(&mut home, NAME, None);
    home.wait_for("Leave the old Wi-Fi on until all are there.", 0);
    move_three(&mut home, NAME);
    assert_eq!(home.until_the_end(TURN), MoveEnd::Unreachable);
    home.wait_for("EvolOS reached none of the missing ones, so none was", 5);
    home.wait_for("is their old Wi-Fi still on?", 0);
    home.assert_rest();

    // The person turns the old one on again.
    home.around.push(OLD);
    assert!(home.wait(300, all_are_reached));
    home.click("Move them");
    move_three(&mut home, NAME);
    assert_eq!(home.until_the_end(3 * TURN), MoveEnd::Done);
    home.wait_for("3 of 3 are in it", 5);
    home.never_says("EvolOS reached none");
}

/// This computer is in the new one already. The card names both, and the person changes the
/// rule before anything else.
#[test]
fn the_card_leads_to_the_rule_of_the_old_router() {
    let mut home = house_with(1, air(), |_, _| {});
    open_page(&mut home);
    home.click("Choose a Wi-Fi");
    choose(&mut home, OTHER, Some(TYPED));
    home.click("Move it");
    assert_eq!(home.until_the_end(2 * TURN), MoveEnd::Done);
    home.around = vec![(NAME, PASSWORD)];
    home.sensors[0].power(false);
    home.plug(0, 0);
    home.wait_for("Give it \"Garage\" again?", 120);
    home.wait_for("this computer is in \"Harbour\".", 0);
    home.click("Change it for all");
    home.wait_for("Wi-Fi of your devices", 5);
    home.click("Change");
    choose(&mut home, NAME, None);
    home.click("Move it");
    home.wait_for("Give it \"Harbour\"?", 30);
    home.never_says("this computer is in");
    home.click("Give it");
    home.wait_for("Thermometer is in your Wi-Fi again.", 90);
    assert_joined(&home, 0, NAME, PASSWORD);
}

/// All of them were in it, so nobody can move them. The page does not say that all is well.
#[test]
fn a_new_password_at_the_router_is_seen_on_the_page() {
    let mut home = shed();
    choose_for_shed(&mut home, NAME, None);
    move_three(&mut home, NAME);
    assert_eq!(home.until_the_end(3 * TURN), MoveEnd::Done);
    home.wait_for("3 of 3 are in it", 5);
    home.around = vec![OLD, (NAME, TYPED)];
    for sensor in &mut home.sensors[..3] {
        sensor.power(false);
        sensor.power(true);
    }
    home.wait_for("0 of 3 are in it", 300);
    home.wait_for("If the Wi-Fi has a new password, plug each one in", 0);
    home.assert_rest();
    // The list shows all three, and no button for others.
    home.click("Show");
    home.wait_for("In \"Harbour\"", 5);
    home.wait_for("Thermometer 3", 0);
    home.never_says("not there");
}

/// Nobody turns the old one on again. The person brings one device after the other.
#[test]
fn a_new_router_needs_the_cable_once_for_each_device() {
    let mut home = house(3);
    home.around.retain(|one| *one != OLD);
    for sensor in &mut home.sensors {
        sensor.power(false);
        sensor.power(true);
    }
    home.restart();
    open_keys(&mut home);
    home.pass(Duration::from_secs(120));
    open_page(&mut home);
    home.click("Choose a Wi-Fi");
    choose(&mut home, NAME, None);
    move_three(&mut home, NAME);
    assert_eq!(home.until_the_end(TURN), MoveEnd::Unreachable);
    home.sensors[0].power(false);
    home.plug(0, 0);
    home.wait_for("Give it \"Harbour\"", 120);
    home.click("Give it");
    home.wait_for("Thermometer is in your Wi-Fi again.", 90);
    open_page(&mut home);
    home.wait_for("1 of 3 is in it", 30);
    home.never_says("reached none of them");
    home.hang_up(0);

    // Also after the next start, the page says who is missing and what helps.
    home.restart();
    open_keys(&mut home);
    assert!(home.wait(180, |home| home.sensors[0].is_connected()));
    open_page(&mut home);
    home.wait_for("1 of 3 is in it", 30);
    home.wait_for(
        "has not heard from these yet: Thermometer 2, Thermometer 3.",
        0,
    );
    home.wait_for("plug each one in over USB", 0);
}

/// The first one failed, and the person helped it with the cable. Then it goes back to its
/// place.
#[test]
fn a_device_from_the_cable_is_not_blamed_when_it_is_pulled_out() {
    let mut home = shed();
    home.around.retain(|(name, _)| *name != NAME);
    choose_for_shed(&mut home, NAME, None);
    move_three(&mut home, NAME);
    let end = home.until_the_end(2 * TURN);
    let first = home.who_tried(NAME)[0];
    assert_eq!(end, MoveEnd::First(home.key_of(first)));
    home.wait_for("went first and did not get there", 5);
    home.around.push((NAME, PASSWORD));
    home.sensors[first].forget_network();
    home.sensors[first].power(false);
    home.plug(0, first);
    home.wait_for("Give it \"Harbour\"", 120);
    home.click("Give it");
    home.wait_for("is in your Wi-Fi again.", 90);
    open_page(&mut home);
    home.wait_for("1 of 3 is in it", 30);
    home.pull(first);
    home.wait_for("0 of 3 are in it", 60);
    home.wait_for("EvolOS does not reach Thermometer", 0);
    home.never_says("did not get there");
}

/// The first one never gets back in time, and the new move has to wait for it.
#[test]
fn after_a_stop_a_new_move_says_for_whom_it_waits() {
    let mut home = shed();
    for sensor in &mut home.sensors {
        sensor.apart_in = Some(OTHER);
    }
    choose_for_shed(&mut home, OTHER, Some(TYPED));
    move_three(&mut home, OTHER);
    let first = home.until_joined(OTHER);
    home.click("Stop");
    home.wait_for(
        "was told before the move was stopped, so it can still change",
        5,
    );
    home.click("Move the other 2");
    home.click("Move them");
    home.wait_for("First, EvolOS waits for", 5);
    home.never_says("once EvolOS reaches it");
    assert_eq!(home.who_tried(OTHER), [first]);
    // Now each yes has lost one device, and no more.
    assert!(matches!(home.until_the_end(2 * AWAY), MoveEnd::First(_)));
    assert_eq!(home.who_tried(OTHER).len(), 2);
}

/// One of them is switched off. Nobody would ever move it after the rule went.
#[test]
fn a_move_ends_with_its_rule() {
    let mut home = shed();
    home.sensors[2].power(false);
    choose_for_shed(&mut home, NAME, None);
    move_three(&mut home, NAME);
    home.wait_for("Each of the others moves once EvolOS reaches it", 3 * TURN);
    home.click("Remove");
    home.click("Remove");
    assert_eq!(home.until_the_end(5), MoveEnd::Done);
    home.never_says("Moving to");
    home.sensors[2].power(true);
    home.assert_rest();
    assert_eq!(home.who_tried(NAME).len(), 2);
}
