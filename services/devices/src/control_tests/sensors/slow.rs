//! Devices that need seconds for each answer, and those that get new firmware
//! meanwhile. They must not keep the lines, and nothing may look newer than it is.

use std::rc::Rc;

use evolos_device::{Firmware, Offer, PART};

use super::*;
use crate::device::updating::Image;

/// One round of 16 parts takes 45 seconds with this.
const SLOW: Duration = Duration::from_millis(2500);

/// As many parts as a device can have, and each of them works.
fn many_parts(request: &Request) -> Option<Reply> {
    match request {
        Request::Search => {
            let parts = (0..16).map(|at| part(at, "Slow"));
            Some(Reply::Found(parts.collect()))
        }
        Request::Measure(_) | Request::Health => Some(with_light_sensor(request)),
        _ => None,
    }
}

impl Home {
    fn slow_down(&mut self, number: usize, delay: Duration) {
        self.things[number].delay = delay;
        self.things[number].device.claims = many_parts;
    }

    fn is_unconfirmed(&self) -> bool {
        matches!(self.outcome(), Some(DevicesEvent::Failed { .. }))
    }
}

#[test]
fn slow_devices_with_many_parts_do_not_keep_all_lines() {
    for delay in [SLOW, Duration::from_millis(4900)] {
        let mut home = Home::with_sensors(MOST_LINES + 1, MOST_LINES, NEWEST);
        for number in 0..MOST_LINES {
            home.slow_down(number, delay);
        }
        home.connect_control();
        home.seconds(300);
        hear(&mut home.center);
        let last = home.light(MOST_LINES);
        let mut on = false;
        for _ in 0..12 {
            home.seconds(97);
            on = !on;
            home.switch(MOST_LINES, on);
            home.seconds(10);
            assert!(!home.is_unconfirmed(), "{delay:?}: {:?}", home.outcome());
            assert_eq!(home.is_on(MOST_LINES), on, "{delay:?}");
        }
        // Nobody wants anything now, and still each of them has its turn.
        home.seconds(100);
        hear(&mut home.center);
        let mut read = BTreeSet::new();
        let mut visits = 0;
        for _ in 0..600 {
            home.seconds(1);
            let events = hear(&mut home.center);
            visits += usize::from(things(&events).iter().any(|thing| thing.id == last));
            read.extend(sensors(&events).into_iter().map(|one| one.id.clone()));
        }
        assert_eq!(read.len(), 16 * MOST_LINES, "{delay:?}");
        assert!(visits >= 4, "{delay:?}: {visits}");
    }
}

#[test]
fn a_slow_device_is_still_compared() {
    let mut home = Home::with_sensors(1, 1, NEWEST);
    home.slow_down(0, SLOW);
    home.connect_control();
    home.seconds(120);
    hear(&mut home.center);
    // Somebody describes something else over the cable.
    home.describe(0, &[output("siren", PIN), bus()]);
    home.seconds(120);
    let events = hear(&mut home.center);
    let light = things(&events).pop().expect("the light");
    assert_eq!((light.on, light.may_switch), (None, false));
    let mut last = BTreeMap::new();
    for sensor in sensors(&events) {
        last.insert(sensor.id.clone(), sensor.thousandths);
    }
    assert_eq!(last.len(), 16);
    assert!(last.values().all(Option::is_none), "{last:?}");
    home.seconds(120);
    assert_eq!(hear(&mut home.center), [], "nobody accepted it");
}

/// The states of its functions do not get old either.
#[test]
fn a_slow_device_tells_what_somebody_else_switched() {
    let mut home = Home::with_sensors(1, 1, NEWEST);
    home.slow_down(0, SLOW);
    home.connect_control();
    home.seconds(120);
    hear(&mut home.center);
    home.things[0].device.over_cable(Request::Switch {
        name: LIGHT.try_into().unwrap(),
        on: true,
    });
    home.seconds(90);
    let events = hear(&mut home.center);
    assert_eq!(things(&events).pop().expect("the light").on, Some(true));
}

/// New firmware can take minutes, and nothing else is asked meanwhile.
#[test]
fn sensors_are_read_while_new_firmware_is_on_its_way() {
    fn takes_firmware(request: &Request) -> Option<Reply> {
        match request {
            Request::Update(_) => Some(Reply::Next(0)),
            Request::Part { start, data } => Some(Reply::Next(start + data.len() as u32)),
            _ => None,
        }
    }
    for is_open in [false, true] {
        let mut home = Home::with_sensors(1, 1, NEWEST);
        home.connect_control();
        let device = home.key(0);
        home.chat(DevicesRequest::Watch(is_open.then_some(device)));
        home.seconds(5);
        home.things[0].delay = Duration::from_millis(80);
        home.things[0].device.claims = takes_firmware;
        let content = vec![0; 2344 * PART];
        let firmware = Firmware {
            chip: "Fake".try_into().unwrap(),
            version: "0.9.0".try_into().unwrap(),
            length: content.len() as u32,
            hash: [0; 32],
        };
        let offers = vec![Offer {
            firmware,
            publisher: PublicKey([0; 32]),
            signature: [[0; 32]; 2],
        }];
        let image = Rc::new(Image { offers, content });
        let now = home.now;
        // This offer gets lost, and the next one follows.
        let start = |device: &mut crate::device::Device| device.send_firmware(image, now);
        home.center.devices.with(device, start);
        home.seconds(10);
        hear(&mut home.center);
        for _ in 0..5 {
            home.seconds(31);
            let measured = home.newest().measured.unwrap();
            assert!(home.now - measured <= 32 * SECOND, "open: {is_open}");
        }
        let all = &home.center.devices.all;
        assert!(all[0].is_updating(), "it was still on its way");
    }
}
