//! Devices go to another Wi-Fi over the network, from the page to the last device.

mod new_router;
mod others;
mod secrets;
mod trouble;

use evolos_device::PublicKey;

use super::*;
use crate::{DevicesEvent, DevicesRequest, MoveEnd, MoveStep, Moving, Service, Tag, keys};

/// All devices are in it at first. The file of keys does not have it.
const OLD: (&str, &str) = ("Meadow", "fivebluetrains");
/// No Wi-Fi has a name like this.
const GROUP: &str = "Room: Shed";
/// The dialog names them.
const THREE: &str = "Thermometer, Thermometer 2, Thermometer 3";
/// Until a device is in a network, or back in the old one.
const TURN: u64 = 60;
/// Until EvolOS gives up a device that it told, and some more.
const AWAY: u64 = 9 * 60;

fn all_around() -> crate::sensor::Around {
    vec![OLD, (NAME, PASSWORD), (OTHER, TYPED)]
}

/// So many devices are at home, have power there and are in the list. Nobody has chosen a
/// Wi-Fi for them.
fn house(count: u8) -> Home {
    house_with(count, None, |_, _| {})
}

fn house_with(count: u8, air: Option<Air>, prepare: fn(u8, &mut Sensor)) -> Home {
    let mut home = Home::new(with_keys(), air, all_around());
    open_keys(&mut home);
    for number in 0..count {
        let mut sensor = Sensor::thermometer(number).living_in(OLD);
        prepare(number, &mut sensor);
        let sensor = home.add(sensor);
        home.plug(0, sensor);
        home.wait_for("It stays in the Wi-Fi \"Meadow\"", 30);
        home.click("Use it");
        let is_paired = |home: &mut Home| {
            let heard = home.pc().heard.iter();
            let paired = heard.filter(|event| matches!(event, DevicesEvent::Paired { .. }));
            paired.count() == usize::from(number) + 1
        };
        assert!(home.wait(60, is_paired), "{}", home.pc().sees());
        home.pass(Duration::from_secs(5));
        home.hang_up(sensor);
    }
    assert!(home.wait(180, all_are_reached));
    home
}

fn all_are_reached(home: &mut Home) -> bool {
    let mut sensors = home.sensors.iter();
    sensors.all(|sensor| !sensor.lines.is_empty())
}

/// As on the page of each device.
fn tag(home: &mut Home, sensors: &[usize]) {
    for &sensor in sensors {
        let device = home.sensors[sensor].device.key();
        let tags = vec![Tag::read(GROUP).unwrap()];
        let request = DevicesRequest::Tag { device, tags };
        home.pc().devices.send(&request).unwrap();
    }
    home.pass(Duration::from_secs(3));
}

/// Three devices in the shed, and one that is somewhere else.
fn shed() -> Home {
    let mut home = house(4);
    tag(&mut home, &[0, 1, 2]);
    home
}

/// Whatever is open, the person goes back to the chat and from there to the page.
fn open_page(home: &mut Home) {
    for _ in 0..4 {
        home.pc().key(keys::ESCAPE, false);
        home.pass(Duration::from_secs(1));
    }
    home.types("show devices\n");
    home.pass(Duration::from_secs(1));
    // In a unit, EvolOS asks this once.
    if home.pc().place_of("Allow nothing").is_some() {
        home.click("Allow nothing");
    }
    home.click("Wi-Fi");
    home.wait_for("Wi-Fi of your devices", 5);
}

/// The shed gets another Wi-Fi, until the dialog names the devices.
fn choose_for_shed(home: &mut Home, name: &str, typed: Option<&str>) {
    open_page(home);
    home.click("Another Wi-Fi for a group");
    home.click(GROUP);
    choose(home, name, typed);
}

fn choose(home: &mut Home, name: &str, typed: Option<&str>) {
    let asked = home.questions();
    match typed {
        Some(password) => {
            home.click("A Wi-Fi that is not here");
            type_wifi(home, name, password);
        }
        None => home.click(name),
    }
    home.pass(Duration::from_secs(2));
    assert_eq!(home.questions(), asked, "nobody has agreed");
}

/// The person reads the names, and agrees.
#[track_caller]
fn move_three(home: &mut Home, name: &str) {
    home.wait_for(&format!("Move 3 devices to \"{name}\"?"), 5);
    home.wait_for(THREE, 0);
    home.click("Move them");
}

impl Home {
    fn moving(&self) -> Option<&Moving> {
        self.pcs[self.seat].moving()
    }

    fn end(&self) -> Option<MoveEnd> {
        self.pcs[self.seat].end()
    }

    #[track_caller]
    fn until_the_end(&mut self, seconds: u64) -> MoveEnd {
        self.wait(seconds, |home| home.end().is_some());
        let sees = self.pc().sees();
        self.end().unwrap_or_else(|| panic!("it goes on: {sees}"))
    }

    /// Until the first device was told.
    fn until_told(&mut self, name: &str) -> usize {
        assert!(self.wait(30, |home| !home.who_tried(name).is_empty()));
        self.who_tried(name)[0]
    }

    /// Until this device is the one that joined.
    fn until_joined(&mut self, name: &str) -> usize {
        let first = self.until_told(name);
        assert!(self.wait(30, |home| home.sensors[first].is_connected()));
        first
    }

    /// The devices that got a request to join this network.
    fn who_tried(&self, name: &str) -> Vec<usize> {
        let sensors = self.sensors.iter().enumerate();
        let tried = sensors.filter(|(_, sensor)| sensor.been.iter().any(|one| one == name));
        tried.map(|(at, _)| at).collect()
    }

    /// How often `devices` asked `keys` for a password, on all computers.
    fn questions(&self) -> usize {
        self.count_sent(Service::DeviceWifi, "devices", |data| data[0] == GIVE)
    }

    fn key_of(&self, sensor: usize) -> PublicKey {
        self.sensors[sensor].device.key()
    }

    #[track_caller]
    fn assert_all_in(&self, sensors: &[usize], name: &str, password: &str) {
        for &sensor in sensors {
            assert_joined(self, sensor, name, password);
        }
    }

    /// Nobody asks for a password and nobody is told anything for a long time.
    #[track_caller]
    fn assert_rest(&mut self) {
        let before = (self.questions(), self.been());
        self.pass(Duration::from_secs(300));
        assert_eq!((self.questions(), self.been()), before);
    }

    fn been(&self) -> Vec<Vec<String>> {
        let sensors = self.sensors.iter();
        sensors.map(|sensor| sensor.been.clone()).collect()
    }
}

/// The first byte of a message that says `DeviceWifiRequest::Give`.
const GIVE: u8 = 0;

impl crate::pc::Pc {
    fn moving(&self) -> Option<&Moving> {
        let mut heard = self.heard.iter().rev();
        heard.find_map(|event| match event {
            DevicesEvent::Moving(moving) => Some(moving),
            _ => None,
        })
    }

    fn end(&self) -> Option<MoveEnd> {
        match self.moving()?.step {
            MoveStep::Over(end) => Some(end),
            _ => None,
        }
    }
}

#[test]
fn all_devices_get_a_wifi_from_the_file() {
    let mut home = house(3);
    open_page(&mut home);
    home.wait_for("No Wi-Fi is chosen for them yet", 0);
    home.click("Choose a Wi-Fi");
    choose(&mut home, NAME, None);
    move_three(&mut home, NAME);
    assert_eq!(home.until_the_end(3 * TURN), MoveEnd::Done);
    home.assert_all_in(&[0, 1, 2], NAME, PASSWORD);
    assert_eq!(home.questions(), 3, "one password for each");
    home.wait_for("3 of 3 are in it", 5);
    home.never_says("Move them");
    assert_eq!(home.pc().stick.keys.as_deref(), Some(KEYS), "it had it");
    home.assert_rest();
}

#[test]
fn a_group_gets_a_wifi_from_the_file() {
    let mut home = shed();
    choose_for_shed(&mut home, NAME, None);
    move_three(&mut home, NAME);
    // One after the other.
    for done in 1..=3 {
        assert!(home.wait(TURN, |home| home.who_tried(NAME).len() == done));
        let tried = home.who_tried(NAME);
        let there = |home: &Home| {
            let there = tried.iter().filter(|&&at| home.sensors[at].is_connected());
            there.count()
        };
        assert_eq!(there(&home), done - 1);
        let sees = home.pc().sees();
        let is_slow = sees.contains("This can take some minutes.");
        assert!(!is_slow || !sees.contains("minute left."), "{sees}");
        assert!(home.wait(TURN, |home| there(home) == done));
    }
    assert_eq!(home.until_the_end(TURN), MoveEnd::Done);
    home.wait_for("Room: Shed: Harbour", 5);
    home.wait_for("3 of 3 are in it", 0);
    home.assert_all_in(&[0, 1, 2], NAME, PASSWORD);
    assert_joined(&home, 3, OLD.0, OLD.1);
    assert_eq!(home.sensors[3].been, [OLD.0], "nobody told it anything");
}

#[test]
fn a_group_gets_a_wifi_that_a_person_types_once() {
    let mut home = shed();
    choose_for_shed(&mut home, OTHER, Some(TYPED));
    move_three(&mut home, OTHER);
    let first = home.until_told(OTHER);
    assert!(!home.sensors[first].is_connected());
    assert_eq!(home.pc().stick.keys.as_deref(), Some(KEYS));
    assert_eq!(home.until_the_end(3 * TURN), MoveEnd::Done);
    home.assert_all_in(&[0, 1, 2], OTHER, TYPED);
    assert_joined(&home, 3, OLD.0, OLD.1);
    // It works, so it is in the file, and nobody types it after the next start.
    assert_ne!(home.pc().stick.keys.as_deref(), Some(KEYS));
    home.restart();
    open_keys(&mut home);
    assert!(home.wait(180, all_are_reached));
    tag(&mut home, &[3]);
    open_page(&mut home);
    home.wait_for("3 of 4 are in it", 10);
    home.click("Move the other one");
    home.click("Move it");
    assert!(
        home.wait(2 * TURN, |home| home.sensors[3].network().as_deref()
            == Some(OTHER))
    );
    assert_eq!(home.until_the_end(TURN), MoveEnd::Done);
    assert_joined(&home, 3, OTHER, TYPED);
}

/// The rule goes before the Wi-Fi of this computer.
#[test]
fn a_new_device_gets_the_wifi_of_the_rule() {
    let mut home = house_with(1, air(), |_, _| {});
    assert!(home.wait(30, |home| home.pc().is_in_wifi()));
    open_page(&mut home);
    home.click("Choose a Wi-Fi");
    choose(&mut home, OTHER, Some(TYPED));
    home.wait_for("Move Thermometer to \"Garage\"?", 5);
    home.wait_for("This computer is in \"Harbour\".", 0);
    home.click("Move it");
    assert_eq!(home.until_the_end(2 * TURN), MoveEnd::Done);
    home.pc().key(keys::ESCAPE, false);

    let new = home.add(Sensor::thermometer(1));
    home.plug(0, new);
    home.wait_for("Use this device?", 10);
    home.wait_for("It joins your Wi-Fi \"Garage\"", 0);
    assert_eq!(home.sensors[new].login(), None, "nobody has agreed");
    agree(&mut home);
    assert_joined(&home, new, OTHER, TYPED);

    // A group can have another one. The card gives the tag along with it.
    open_page(&mut home);
    tag(&mut home, &[0]);
    home.click("Another Wi-Fi for a group");
    home.click(GROUP);
    choose(&mut home, NAME, None);
    home.click("Move it");
    assert!(
        home.wait(2 * TURN, |home| home.sensors[0].network().as_deref()
            == Some(NAME))
    );
    assert_eq!(home.until_the_end(TURN), MoveEnd::Done);
    home.pc().key(keys::ESCAPE, false);
    let third = home.add(Sensor::thermometer(2));
    home.plug(0, third);
    home.wait_for("It joins your Wi-Fi \"Garage\"", 10);
    home.click("Another Wi-Fi");
    home.click(GROUP);
    agree(&mut home);
    assert_joined(&home, third, NAME, PASSWORD);
    home.pass(Duration::from_secs(20));
    open_page(&mut home);
    home.wait_for("2 of 2 are in it", 10);
    home.wait_for("1 of 1 is in it", 0);
}

/// The person sets the tag on the page of the device. Only a yes moves it.
#[test]
fn a_tag_asks_and_moves_nothing_by_itself() {
    let mut home = house(2);
    tag(&mut home, &[0]);
    choose_for_shed(&mut home, NAME, None);
    home.click("Move it");
    assert_eq!(home.until_the_end(2 * TURN), MoveEnd::Done);
    let asked = home.questions();
    let set_tag = |home: &mut Home| {
        for _ in 0..4 {
            home.pc().key(keys::ESCAPE, false);
            home.pass(Duration::from_secs(1));
        }
        home.types("show devices\n");
        home.click("Thermometer 2");
        home.click("Add tags");
        home.types("Room: Shed\n");
        home.wait_for("Move Thermometer 2 to \"Harbour\"?", 5);
        home.wait_for("It is in \"Room: Shed\" now", 0);
    };
    set_tag(&mut home);
    home.click("Cancel");
    home.assert_rest();
    assert_eq!(home.sensors[1].been, [OLD.0]);
    open_page(&mut home);
    home.wait_for("1 of 2 is in it", 0);
    home.click("Move the other one");
    home.click("Move it");
    assert!(
        home.wait(2 * TURN, |home| home.sensors[1].network().as_deref()
            == Some(NAME))
    );
    assert_eq!(home.until_the_end(TURN), MoveEnd::Done);
    assert_eq!(home.questions(), asked + 1);
    assert_joined(&home, 1, NAME, PASSWORD);
}
