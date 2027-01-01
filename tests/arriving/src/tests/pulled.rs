//! Somebody pulls out the device, at every moment of its way.

use super::*;
use crate::DevicesEvent;

/// What a person presses who wants the device in the Wi-Fi.
const YES: [&str; 3] = ["Use it", "Give it", "Try again"];
/// What a card says that asks something, or that says to wait.
const CARDS: [&str; 6] = [
    "Connecting the device",
    "Use this device?",
    "Use this device again?",
    "Which Wi-Fi?",
    "Your Wi-Fi",
    "Use another port",
];

/// Whether everything has its end, and the device is where it belongs.
fn is_done(home: &mut Home, sensor: usize) -> bool {
    let sees = home.pc().sees();
    let end = match home.seat {
        0 => QUESTION,
        // Its first value comes to the computer that keeps the list.
        _ => "Thermometer is ready.",
    };
    let ends = [
        end,
        "Thermometer is already in your list.",
        "Thermometer is in your Wi-Fi again.",
    ];
    home.sensors[sensor].is_connected() && ends.iter().any(|end| sees.contains(end))
}

/// Does whatever leads to the end, until then or until somebody pulls it out.
pub fn drive(home: &mut Home, sensor: usize) -> bool {
    home.wait(120, |home| {
        let is_out = home.sensors[sensor].cable.is_none();
        if is_out || is_done(home, sensor) {
            return true;
        }
        if home.pc().sees().contains("Name of the Wi-Fi") {
            for words in [OTHER, "\n", TYPED, "\n"] {
                // Nobody writes on when the card is gone.
                if home.pc().sees().contains("Name of the Wi-Fi") {
                    home.types(words);
                }
            }
            return false;
        }
        for label in YES {
            if home.pc().place_of(label).is_some() {
                home.pc().click(label);
                home.settle();
                break;
            }
        }
        false
    })
}

/// `begin` returns a home and the device that is plugged in then. Returns at how many
/// moments it was pulled out, and at how many of them it was paired already.
pub fn pull_everywhere(begin: fn() -> (Home, usize), name: &str, password: &str) -> (usize, usize) {
    let (mut pulled, mut paired) = (0, 0);
    for rounds in 0.. {
        let (mut home, sensor) = begin();
        home.pc().heard.clear();
        home.pull_after = Some((rounds, sensor));
        home.plug(home.seat, sensor);
        assert!(drive(&mut home, sensor), "after {rounds}");
        if home.sensors[sensor].cable.is_some() {
            break;
        }
        pulled += 1;
        home.pass(Duration::from_secs(100));
        CARDS.iter().for_each(|text| home.never_says(text));
        let mut heard = home.pc().heard.iter();
        paired += usize::from(heard.any(|event| matches!(event, DevicesEvent::Paired { .. })));

        home.plug(home.seat, sensor);
        let is_done = drive(&mut home, sensor);
        assert!(is_done, "after {rounds}: {}", home.pc().sees());
        assert_joined(&home, sensor, name, password);
    }
    (pulled, paired)
}

#[test]
fn a_new_device_ends_well_at_every_moment() {
    let begin = || {
        let mut home = unlocked();
        let sensor = home.add(Sensor::thermometer(0));
        (home, sensor)
    };
    let (pulled, paired) = pull_everywhere(begin, NAME, PASSWORD);
    assert!(pulled > 20, "only {pulled} moments");
    assert!(paired > 0 && paired < pulled, "{paired} of {pulled}");
}

/// There is no file, so the password is lost for nobody while the computer is on.
#[test]
fn a_typed_wifi_ends_well_at_every_moment() {
    let begin = || {
        let mut home = Home::new(Stick::default(), None, both());
        home.pass(Duration::from_secs(10));
        let sensor = home.add(Sensor::thermometer(0));
        (home, sensor)
    };
    let (pulled, paired) = pull_everywhere(begin, OTHER, TYPED);
    assert!(pulled > 20, "only {pulled} moments");
    assert!(paired > 0 && paired < pulled, "{paired} of {pulled}");
}

/// It is in the list, but its old network is gone.
#[test]
fn a_known_device_ends_well_at_every_moment() {
    let begin = || {
        let mut home = at_a_cable();
        let sensor = home.add(Sensor::thermometer(0));
        home.plug(0, sensor);
        agree(&mut home);
        home.pull(sensor);
        home.sensors[sensor].forget_network();
        home.pass(Duration::from_secs(40));
        (home, sensor)
    };
    // It is in its place as soon as it has the Wi-Fi.
    let (pulled, _) = pull_everywhere(begin, NAME, PASSWORD);
    assert!(pulled > 20, "only {pulled} moments");
}

/// The rest of what somebody writes must not end up in the conversation.
#[test]
fn half_a_password_never_reaches_the_model() {
    let mut home = Home::new(Stick::default(), None, both());
    home.pass(Duration::from_secs(10));
    let sensor = home.add(Sensor::thermometer(0));
    home.plug(0, sensor);
    home.wait_for("Name of the Wi-Fi", 10);
    home.types(OTHER);
    home.types("\n");
    home.types("seven");
    home.pull(sensor);
    home.settle();
    for letter in "redboats\n".chars() {
        home.pass(Duration::from_millis(250));
        home.pc().letter(letter);
        home.settle();
    }
    home.pass(Duration::from_secs(5));
    let wanted = home.pc().wanted.clone();
    assert!(
        !wanted.iter().any(|line| line.contains("boats")),
        "{wanted:?}"
    );
    home.never_says("redboats");
}
