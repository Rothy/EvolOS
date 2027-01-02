//! What a person does with a new device, from the cable to the first value.

mod elsewhere;
mod known;
mod moving;
mod on_device;
mod other_ways;
mod pulled;
mod secrets;
mod together;

use std::time::Duration;

use evolos_wifi::fake::{Air, Login};

use crate::{home::Home, pc::Stick, sensor::Sensor};

/// The file has one network. It opens with [`PASSPHRASE`].
const KEYS: &[u8] = include_bytes!("../../keys/one-wifi.kdbx");
const PASSPHRASE: &str = "correct horse";
const NAME: &str = "Harbour";
const PASSWORD: &str = "sevengreenboats";
/// The file does not have this one.
const OTHER: &str = "Garage";
const TYPED: &str = "sevenredboats";
/// Where the way of a device that measures ends.
const QUESTION: &str = "What is this for?";

fn with_keys() -> Stick {
    Stick {
        keys: Some(KEYS.into()),
        ..Stick::default()
    }
}

/// The access point has WPA2 and WPA3, as most do.
fn air() -> Option<Air> {
    Some(Air::new(NAME, PASSWORD, Some(Login::Password)))
}

fn both() -> crate::sensor::Around {
    vec![(NAME, PASSWORD), (OTHER, TYPED)]
}

/// The person opens the file at the start, as every day.
fn open_keys(home: &mut Home) {
    home.wait_for("Open your keys", 10);
    home.types(PASSPHRASE);
    home.types("\n");
    home.pass(Duration::from_secs(5));
}

/// This computer is in the Wi-Fi with the password from its file.
fn unlocked() -> Home {
    let mut home = Home::new(with_keys(), air(), both());
    open_keys(&mut home);
    assert!(home.wait(30, |home| home.pc().is_in_wifi()), "it joined");
    home
}

/// A computer at a network cable, whose file is open.
fn at_a_cable() -> Home {
    let mut home = Home::new(with_keys(), None, both());
    open_keys(&mut home);
    home
}

/// Agrees, and waits for the first value.
fn agree(home: &mut Home) {
    home.wait_for("Use this device?", 10);
    home.click("Use it");
    home.wait_for(QUESTION, 60);
}

/// Fills the card for a network that EvolOS does not know.
fn type_wifi(home: &mut Home, name: &str, password: &str) {
    home.wait_for("Name of the Wi-Fi", 10);
    home.types(name);
    home.types("\n");
    home.types(password);
    home.types("\n");
}

#[track_caller]
fn assert_joined(home: &Home, sensor: usize, name: &str, password: &str) {
    let sensor = &home.sensors[sensor];
    assert!(sensor.is_connected());
    assert_eq!(sensor.login(), Some((name.into(), password.into())));
}

#[test]
fn one_yes_leads_to_the_question() {
    for start in [unlocked, at_a_cable] {
        let mut home = start();
        let sensor = home.add(Sensor::thermometer(0));
        home.plug(0, sensor);
        home.wait_for("Use this device?", 10);
        home.wait_for("It measures temperature", 0);
        home.wait_for("It joins your Wi-Fi \"Harbour\"", 0);
        assert_eq!(home.sensors[sensor].login(), None, "nobody has agreed");
        agree(&mut home);
        home.wait_for("Thermometer", 0);
        assert_joined(&home, sensor, NAME, PASSWORD);
        assert_eq!(home.pc().stick.keys.as_deref(), Some(KEYS), "it had it");
        // The next one is as easy.
        let next = home.add(Sensor::thermometer(1));
        home.plug(0, next);
        home.wait_for("Use this device?", 10);
        home.click("Use it");
        assert!(home.wait(60, |home| home.sensors[next].is_connected()));
        assert_joined(&home, next, NAME, PASSWORD);
    }
}

#[test]
fn whoever_does_not_agree_keeps_the_password() {
    let mut home = unlocked();
    let sensor = home.add(Sensor::thermometer(0));
    home.plug(0, sensor);
    home.wait_for("Use this device?", 10);
    home.click("Not now");
    home.pass(Duration::from_secs(60));
    home.never_says("Use this device?");
    assert_eq!(home.sensors[sensor].login(), None);
    // Plugged in again, it asks again.
    home.pull(sensor);
    home.pass(Duration::from_secs(5));
    home.plug(0, sensor);
    agree(&mut home);
}
