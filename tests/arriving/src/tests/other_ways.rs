//! When one yes is not enough, or not allowed.

use super::*;

#[test]
fn closed_keys_open_on_the_card() {
    let mut home = Home::new(with_keys(), None, both());
    home.wait_for("Open your keys", 10);
    home.click("Continue without your keys");
    let sensor = home.add(Sensor::thermometer(0));
    home.plug(0, sensor);
    home.wait_for("The Wi-Fi is in your file of keys.", 10);
    home.types("wrong horse");
    home.types("\n");
    home.wait_for("That passphrase does not open your keys.", 30);
    assert_eq!(home.sensors[sensor].login(), None);
    // The keys take no other try for a moment.
    home.pass(Duration::from_secs(10));
    home.types(PASSPHRASE);
    home.types("\n");
    agree(&mut home);
    assert_joined(&home, sensor, NAME, PASSWORD);
}

#[test]
fn without_a_file_the_wifi_is_typed_once() {
    let mut home = Home::new(Stick::default(), None, both());
    let sensor = home.add(Sensor::thermometer(0));
    home.pass(Duration::from_secs(10));
    home.plug(0, sensor);
    home.wait_for("Your Wi-Fi", 10);
    home.wait_for("until you switch this PC off", 0);
    type_wifi(&mut home, OTHER, TYPED);
    home.wait_for(QUESTION, 60);
    home.wait_for("EvolOS forgets the Wi-Fi password", 0);
    assert_joined(&home, sensor, OTHER, TYPED);
    assert_eq!(home.pc().stick.keys, None, "nobody wanted a file");

    let next = home.add(Sensor::thermometer(1));
    home.plug(0, next);
    home.wait_for("It joins your Wi-Fi \"Garage\"", 10);
    home.click("Use it");
    assert!(home.wait(60, |home| home.sensors[next].is_connected()));
    assert_joined(&home, next, OTHER, TYPED);

    home.restart();
    home.pass(Duration::from_secs(10));
    let last = home.add(Sensor::thermometer(2));
    home.plug(0, last);
    home.wait_for("Name of the Wi-Fi", 10);
}

/// The first network keeps devices apart, as one for guests does.
#[test]
fn a_device_that_is_not_reached_gets_another_wifi() {
    let mut home = unlocked();
    let sensor = home.add(Sensor::thermometer(0));
    home.sensors[sensor].is_apart = true;
    home.plug(0, sensor);
    home.wait_for("Use this device?", 10);
    home.click("Use it");
    home.wait_for("but this computer does not reach it there", 120);
    assert_joined(&home, sensor, NAME, PASSWORD);
    home.click("Another Wi-Fi");
    home.click("A Wi-Fi that is not here");
    home.sensors[sensor].is_apart = false;
    type_wifi(&mut home, OTHER, TYPED);
    home.wait_for("Thermometer is in your Wi-Fi again.", 90);
    assert_joined(&home, sensor, OTHER, TYPED);
}

/// The person chooses a network that is not in the file, and types it wrong once.
#[test]
fn only_a_password_that_works_gets_into_the_file() {
    let mut home = unlocked();
    let sensor = home.add(Sensor::thermometer(0));
    home.plug(0, sensor);
    home.wait_for("Use this device?", 10);
    home.click("Another Wi-Fi");
    home.click("A Wi-Fi that is not here");
    type_wifi(&mut home, OTHER, "sevenbrownboats");
    home.wait_for("The Wi-Fi \"Garage\" did not take the password.", 90);
    assert!(!home.sensors[sensor].is_connected());
    assert_eq!(home.pc().stick.keys.as_deref(), Some(KEYS));
    // The name is still there.
    home.types(TYPED);
    home.types("\n");
    home.wait_for(QUESTION, 60);
    assert_joined(&home, sensor, OTHER, TYPED);
    home.pass(Duration::from_secs(5));
    assert_ne!(home.pc().stick.keys.as_deref(), Some(KEYS));

    // After the next start, nobody types it again.
    home.restart();
    open_keys(&mut home);
    let next = home.add(Sensor::thermometer(1));
    home.plug(0, next);
    home.wait_for("Use this device?", 10);
    home.click("Another Wi-Fi");
    home.click(OTHER);
    agree(&mut home);
    assert_joined(&home, next, OTHER, TYPED);
}

/// The file still has the old password of the router.
#[test]
fn a_new_password_of_the_router_replaces_the_old_one() {
    let around = vec![(NAME, TYPED)];
    let mut home = Home::new(with_keys(), None, around.clone());
    open_keys(&mut home);
    let sensor = home.add(Sensor::thermometer(0));
    home.plug(0, sensor);
    home.wait_for("Use this device?", 10);
    home.click("Use it");
    home.wait_for("The Wi-Fi \"Harbour\" did not take the password.", 90);
    home.types(TYPED);
    home.types("\n");
    home.wait_for(QUESTION, 60);
    assert_joined(&home, sensor, NAME, TYPED);
    home.pass(Duration::from_secs(5));
    home.restart();
    open_keys(&mut home);
    let next = home.add(Sensor::thermometer(1));
    home.plug(0, next);
    agree(&mut home);
    assert_joined(&home, next, NAME, TYPED);
}

#[test]
fn a_device_with_an_output_shows_its_page() {
    let mut home = unlocked();
    let sensor = home.add(Sensor::with_light(0));
    home.plug(0, sensor);
    home.wait_for("It can switch things.", 10);
    home.click("Use it");
    home.wait_for("garden light", 60);
    assert_joined(&home, sensor, NAME, PASSWORD);
    home.pass(Duration::from_secs(30));
    let pin = home.sensors[sensor].device.board.pin(8);
    assert_ne!(pin, Some(true), "nobody switched it on");
    // Nobody let Automation have it.
    let told = home.pc().told.iter();
    let lights: Vec<_> = told.filter(|line| line.contains("garden light")).collect();
    assert!(
        lights.iter().all(|line| !line.starts_with("Thing")),
        "{lights:?}"
    );
}

/// It could have pressed "yes" by itself.
#[test]
fn beside_a_keyboard_no_known_password_leaves() {
    let mut home = unlocked();
    let sensor = home.add(Sensor::thermometer(0));
    home.plug_beside(0, sensor, true);
    home.wait_for("Use another port", 10);
    home.never_says("Use it");
    home.pass(Duration::from_secs(60));
    assert_eq!(home.sensors[sensor].login(), None);

    // What a person types for it goes straight there, and nowhere else.
    home.click("Type the Wi-Fi");
    type_wifi(&mut home, OTHER, TYPED);
    home.wait_for(QUESTION, 60);
    assert_joined(&home, sensor, OTHER, TYPED);
    let senders = home.senders_of(TYPED);
    let cells: Vec<_> = senders.iter().map(|(_, cell)| *cell).collect();
    assert_eq!(cells, ["chat", "devices"], "{senders:?}");
    assert_eq!(home.pc().stick.keys.as_deref(), Some(KEYS));

    let next = home.add(Sensor::thermometer(1));
    home.plug(0, next);
    home.wait_for("Use this device?", 10);
    home.click("Use it");
    assert!(home.wait(60, |home| home.sensors[next].is_connected()));
    assert_joined(&home, next, NAME, PASSWORD);
}
