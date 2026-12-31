//! A device from the list comes back to the cable.

use super::*;

fn paired(home: &mut Home) -> usize {
    let sensor = home.add(Sensor::thermometer(0));
    home.plug(0, sensor);
    agree(home);
    sensor
}

#[test]
fn a_device_that_is_well_needs_no_card() {
    let mut home = unlocked();
    let sensor = paired(&mut home);
    home.pull(sensor);
    home.pass(Duration::from_secs(5));
    home.plug(0, sensor);
    home.wait_for("Thermometer is already in your list.", 30);
    home.never_says("Use this device");
    assert_joined(&home, sensor, NAME, PASSWORD);
}

/// It moved to a house with another network.
#[test]
fn a_device_that_lost_its_wifi_gets_the_new_one() {
    let mut home = Home::new(Stick::default(), None, both());
    home.pass(Duration::from_secs(10));
    let sensor = home.add(Sensor::thermometer(0));
    home.plug(0, sensor);
    type_wifi(&mut home, OTHER, TYPED);
    home.wait_for(QUESTION, 60);
    let key = home.sensors[sensor].device.key();
    home.pull(sensor);
    home.around = vec![(NAME, PASSWORD)];
    home.pc().stick.keys = Some(KEYS.into());
    home.restart();
    open_keys(&mut home);

    home.plug(0, sensor);
    home.wait_for("Use this device again?", 90);
    home.wait_for("This says it is Thermometer. It is not in your Wi-Fi", 0);
    home.wait_for("Give it \"Harbour\"?", 0);
    home.click("Give it");
    home.wait_for("Thermometer is in your Wi-Fi again.", 90);
    assert_joined(&home, sensor, NAME, PASSWORD);
    assert_eq!(home.sensors[sensor].device.key(), key, "still the same one");
}

/// Its network has another password now, and the file knows only the old one.
#[test]
fn a_known_device_gets_the_new_password_of_its_network() {
    let mut home = at_a_cable();
    let sensor = paired(&mut home);
    home.pull(sensor);
    home.around = vec![(NAME, TYPED)];
    home.pass(Duration::from_secs(60));
    home.plug(0, sensor);
    home.wait_for("Give it \"Harbour\" again?", 90);
    home.click("Give it");
    home.wait_for("The Wi-Fi \"Harbour\" did not take the password.", 90);
    home.types(TYPED);
    home.types("\n");
    home.wait_for("Thermometer is in your Wi-Fi again.", 90);
    assert_joined(&home, sensor, NAME, TYPED);
}
