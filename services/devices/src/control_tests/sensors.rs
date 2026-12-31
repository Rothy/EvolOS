//! What Automation gets of the parts on the bus of a device.

mod slow;

use std::{
    collections::BTreeSet,
    sync::atomic::{AtomicU32, Ordering},
};

use evolos_device::{
    About, Health, Kept, LastUpdate, Part as BusPart, Refusal, Reply, Start, Value,
};
use evolos_fake_device::LIGHT_SENSOR;
use evolos_protocol::DeviceSensor;

use super::*;
use crate::{
    Devices, Input, Output, control::Control, device::sensing::MAX_SENSORS, tests::address,
};

const SECOND: Duration = Duration::from_secs(1);
const NEWEST: &str = "0.8.0";

fn sensors(events: &[ControlEvent]) -> Vec<&DeviceSensor> {
    let sensors = events.iter().filter_map(|event| match event {
        ControlEvent::Sensor(sensor) => Some(sensor),
        _ => None,
    });
    sensors.collect()
}

fn is_about_sensors(event: &ControlEvent) -> bool {
    matches!(event, ControlEvent::Sensor(_) | ControlEvent::SensorGone(_))
}

impl Home {
    /// The first of these devices have a light sensor on a bus, and a person accepted
    /// everything. Nobody listens yet.
    fn with_sensors(count: usize, sensors: usize, firmware: &'static str) -> Home {
        let mut home = Home::new(count);
        for number in 0..sensors {
            home.add_sensor(number, firmware);
        }
        home.seconds(if count > MOST_LINES { 60 } else { 1 });
        home.accept_all();
        for number in 0..sensors {
            home.accept(number, vec![output(LIGHT, PIN), bus()]);
        }
        home
    }

    fn add_sensor(&mut self, number: usize, firmware: &'static str) {
        let functions = Functions::from_slice(&[output(LIGHT, PIN), bus()]).unwrap();
        let device = &mut self.things[number].device;
        device.over_cable(Request::Describe(functions));
        device.board.set_firmware(firmware);
        device.board.plug(LIGHT_SENSOR);
        self.work(number);
    }

    /// The device looks for new parts and reads all of them.
    fn work(&mut self, number: usize) {
        for _ in 0..=10 {
            self.things[number].device.node.work();
        }
    }

    fn accept(&mut self, number: usize, functions: Vec<Function>) {
        let device = self.key(number);
        self.chat(DevicesRequest::Accept { device, functions });
    }

    fn describe(&mut self, number: usize, functions: &[Function]) {
        let functions = Functions::from_slice(functions).unwrap();
        let device = &mut self.things[number].device;
        device.over_cable(Request::Describe(functions));
    }

    fn sensor(&self, number: usize) -> ThingId {
        ThingId {
            owner: owner(&self.key(number)),
            name: "23:light".into(),
        }
    }

    /// The last thing that it heard of the only sensor since the last time.
    fn newest(&mut self) -> DeviceSensor {
        let events = hear(&mut self.center);
        assert!(
            !events
                .iter()
                .any(|event| matches!(event, ControlEvent::SensorGone(_)))
        );
        let newest = sensors(&events).pop().cloned();
        newest.expect("something new")
    }
}

#[test]
fn the_values_come_before_the_end_and_again_every_30_seconds() {
    let mut home = Home::with_sensors(2, 1, NEWEST);
    home.things[1].device.is_silent = |request| {
        assert!(!matches!(request, Request::Search), "it has no bus");
        false
    };
    let device = home.key(0);
    let tags = read_tags("room: Garden").unwrap();
    home.chat(DevicesRequest::Tag { device, tags });
    home.seconds(1);
    home.connect_control();
    let events = hear(&mut home.center);
    let [first] = sensors(&events)[..] else {
        panic!("{events:?}");
    };
    let expected = DeviceSensor {
        id: home.sensor(0),
        part: "BH1750".into(),
        is_certain: false,
        what: "light".into(),
        unit: "lx".into(),
        thousandths: Some(100_000),
        measured: first.measured,
        device: "Device 0".into(),
        room: Some("Garden".into()),
        is_reached: true,
    };
    assert_eq!(*first, expected);
    assert!(home.now - first.measured.unwrap() <= SECOND);
    assert_eq!(events.last(), Some(&ControlEvent::Complete));

    // The number is always the same.
    let mut times = Vec::from([first.measured.unwrap()]);
    for _ in 0..300 {
        home.seconds(1);
        let events = hear(&mut home.center);
        assert!(events.iter().all(is_about_sensors), "{events:?}");
        for sensor in sensors(&events) {
            assert_eq!(sensor.thousandths, Some(100_000));
            times.push(sensor.measured.unwrap());
        }
    }
    assert_eq!(times.len(), 11, "{times:?}");
    let mut gaps = times.windows(2).map(|pair| pair[1] - pair[0]);
    assert!(
        gaps.all(|gap| (29..=31).contains(&gap.as_secs())),
        "{times:?}"
    );
}

#[test]
fn a_new_value_and_a_new_name_arrive() {
    let mut home = Home::with_sensors(1, 1, NEWEST);
    home.connect_control();
    home.seconds(1);
    let before = home.newest();
    home.things[0].device.board.shine(60);
    home.work(0);
    let device = home.key(0);
    let name = "Balcony".into();
    home.chat(DevicesRequest::Rename { device, name });
    let renamed = DeviceSensor {
        device: "Balcony".into(),
        ..before
    };
    assert_eq!(home.newest(), renamed);
    home.seconds(30);
    let new = home.newest();
    assert_eq!(new.thousandths, Some(50_000));
    assert!(new.measured > renamed.measured);
}

/// Only the newest firmware says it, and before 0.5.0 a part could go silent
/// without a word.
#[test]
fn the_age_is_as_honest_as_the_firmware() {
    let age = Duration::from_secs(7);
    let cases = [
        ("0.10.1", Some(age)),
        (NEWEST, Some(age)),
        ("0.7.9", Some(Duration::ZERO)),
        ("0.5.0", Some(Duration::ZERO)),
        ("0.4.9", None),
        ("something", None),
    ];
    for (firmware, expected) in cases {
        let mut home = Home::with_sensors(1, 1, firmware);
        // The first round was before that.
        home.seconds(29);
        home.connect_control();
        hear(&mut home.center);
        home.things[0].device.board.pass(age);
        home.seconds(3);
        let sensor = home.newest();
        assert_eq!(sensor.thousandths, Some(100_000), "{firmware}");
        let real = sensor.measured.map(|at| home.now - at);
        // Up to three seconds since the answer.
        let is_right = match (real, expected) {
            (Some(real), Some(expected)) => (expected..=expected + 4 * SECOND).contains(&real),
            (real, expected) => real == expected,
        };
        assert!(is_right, "{firmware}: {real:?}");
        // Also without an age, each answer is one more measurement.
        home.seconds(300);
        for _ in 0..3 {
            hear(&mut home.center);
            home.seconds(30);
            assert_eq!(home.newest().thousandths, Some(100_000), "{firmware}");
        }
    }
}

#[test]
fn a_part_that_is_gone_keeps_its_sensor_without_a_value() {
    let mut home = Home::with_sensors(1, 1, NEWEST);
    home.connect_control();
    home.seconds(1);
    let before = home.newest();
    home.things[0].device.board.unplug(LIGHT_SENSOR);
    home.work(0);
    home.seconds(30);
    let gone = DeviceSensor {
        thousandths: None,
        measured: None,
        ..before.clone()
    };
    assert_eq!(home.newest(), gone);
    home.seconds(120);
    assert_eq!(hear(&mut home.center), [], "once");
    home.things[0].device.board.plug(LIGHT_SENSOR);
    home.work(0);
    home.seconds(30);
    assert_eq!(home.newest().thousandths, before.thousandths);
}

#[test]
fn only_a_description_without_the_bus_ends_a_sensor() {
    let mut home = Home::with_sensors(1, 1, NEWEST);
    home.connect_control();
    home.seconds(1);
    let before = home.newest();
    let unknown = DeviceSensor {
        thousandths: None,
        measured: None,
        ..before.clone()
    };
    // Another bus could have other parts.
    let mut moved = bus();
    moved.pin += 2;
    home.describe(0, std::slice::from_ref(&moved));
    home.work(0);
    home.seconds(15);
    assert_eq!(home.newest(), unknown);
    home.seconds(60);
    assert_eq!(hear(&mut home.center), [], "nobody accepted it");
    home.accept(0, vec![moved]);
    home.seconds(1);
    let events = hear(&mut home.center);
    assert_eq!(
        sensors(&events).pop().unwrap().thousandths,
        before.thousandths
    );

    let functions = vec![output(LIGHT, PIN)];
    home.describe(0, &functions);
    home.seconds(15);
    assert_eq!(home.newest(), unknown);
    home.accept(0, functions);
    let events = hear(&mut home.center);
    let gone = ControlEvent::SensorGone(home.sensor(0));
    assert_eq!(events.iter().filter(|event| **event == gone).count(), 1);
    assert_eq!(sensors(&events).len(), 0);
    assert_eq!(events.last(), Some(&home.has_bus(0, false)));
    home.seconds(60);
    assert_eq!(hear(&mut home.center), []);
}

#[test]
fn a_bus_that_nobody_accepted_tells_nothing() {
    let mut home = Home::new(1);
    home.add_sensor(0, NEWEST);
    home.connect_control();
    // The page shows it already, because this only looks.
    let device = home.key(0);
    home.chat(DevicesRequest::Watch(Some(device)));
    home.seconds(60);
    let is_part = |event: &DevicesEvent| matches!(event, DevicesEvent::Part { .. });
    assert!(home.events.iter().any(is_part));
    let events = hear(&mut home.center);
    let [first, second] = begin();
    let all = [first, second, home.named(0), ControlEvent::Complete];
    assert_eq!(events, all);
}

#[test]
fn without_the_right_to_observe_nobody_knows_a_value() {
    let mut home = Home::with_sensors(1, 1, NEWEST);
    home.connect_control();
    home.seconds(1);
    let before = home.newest();
    let observe = false;
    home.allow(
        0,
        Rights {
            observe,
            ..Rights::ALL
        },
    );
    let new = home.newest();
    assert_eq!((new.thousandths, new.measured), (None, None));
    home.things[0].device.is_silent = |request| {
        assert!(!matches!(request, Request::Search | Request::Measure(_)));
        false
    };
    home.seconds(60);
    assert_eq!(sensors(&hear(&mut home.center)).len(), 0);
    home.things[0].device.is_silent = |_| false;
    home.allow(0, Rights::ALL);
    home.seconds(1);
    assert_eq!(home.newest().thousandths, before.thousandths);
}

#[test]
fn a_device_that_is_away_keeps_its_value_and_a_removed_one_nothing() {
    type Case = fn(&mut Home);
    let cases: [Case; 2] = [
        |home| home.pull_out(0),
        // It was unpaired there.
        |home| {
            let private = home.center.devices.private_key().unwrap();
            let me = evolos_secure::Identity::from_private(private);
            let me = PublicKey(*me.public());
            home.things[0].device.over_cable(Request::RemoveOwner(me));
        },
    ];
    for end in cases {
        let mut home = Home::with_sensors(1, 1, NEWEST);
        home.connect_control();
        home.seconds(1);
        let before = home.newest();
        end(&mut home);
        home.seconds(120);
        let away = DeviceSensor {
            is_reached: false,
            ..home.newest()
        };
        assert_eq!(away.thousandths, before.thousandths);
        let silent = home.now - away.measured.unwrap();
        assert!(silent > Duration::from_secs(60), "it says how old it is");
        home.connect_control();
        assert_eq!(home.newest(), away, "also to a new Automation");

        let device = home.key(0);
        home.chat(DevicesRequest::Remove { device });
        let gone = [
            ControlEvent::Gone(home.light(0)),
            ControlEvent::SensorGone(home.sensor(0)),
            home.has_bus(0, false),
            ControlEvent::DeviceGone(owner(&device)),
        ];
        assert_eq!(hear(&mut home.center), gone);
        home.seconds(60);
        assert_eq!(hear(&mut home.center), []);
    }
}

#[test]
fn an_open_page_brings_more_and_its_end_no_break() {
    let mut home = Home::with_sensors(1, 1, NEWEST);
    home.connect_control();
    home.seconds(1);
    hear(&mut home.center);
    let device = home.key(0);
    home.chat(DevicesRequest::Watch(Some(device)));
    let mut count = 0;
    for _ in 0..60 {
        home.seconds(1);
        count += sensors(&hear(&mut home.center)).len();
    }
    assert!((25..=35).contains(&count), "{count}");
    home.chat(DevicesRequest::Watch(None));
    home.events.clear();
    for _ in 0..4 {
        home.seconds(31);
        assert!(home.now - home.newest().measured.unwrap() <= 32 * SECOND);
    }
    let is_page = |event: &DevicesEvent| {
        matches!(
            event,
            DevicesEvent::Details { .. } | DevicesEvent::Picture { .. }
        )
    };
    assert!(!home.events.iter().any(is_page), "nobody looks at it");
}

/// With more devices than lines, those with sensors come back sooner, and all
/// others still get their visits.
#[test]
fn in_a_crowd_sensors_are_read_as_often_as_the_lines_allow() {
    let mut home = Home::with_sensors(30, 5, NEWEST);
    home.connect_control();
    home.seconds(60);
    hear(&mut home.center);
    let start = home.now;
    let mut values = [0; 5];
    let mut lights: BTreeMap<ThingId, Duration> = BTreeMap::new();
    for _ in 0..300 {
        home.seconds(1);
        let events = hear(&mut home.center);
        for sensor in sensors(&events) {
            let at = (0..5).find(|at| home.sensor(*at) == sensor.id).unwrap();
            values[at] += 1;
        }
        for thing in things(&events) {
            assert!(thing.is_reached);
            if let Some(measured) = thing.measured {
                lights.insert(thing.id.clone(), measured);
            }
        }
    }
    // Not 10, because each visit lasts a moment and leaves with the next one.
    assert!(values.iter().all(|count| *count >= 7), "{values:?}");
    for number in 5..30 {
        let last = lights.get(&home.light(number)).copied().unwrap_or(start);
        assert!(
            home.now - last < Duration::from_secs(150),
            "{number}: {last:?}"
        );
    }
}

#[test]
fn many_sensors_share_the_lines() {
    let mut home = Home::with_sensors(40, 40, NEWEST);
    home.connect_control();
    home.seconds(120);
    hear(&mut home.center);
    let mut read = BTreeSet::new();
    for _ in 0..120 {
        home.seconds(1);
        let events = hear(&mut home.center);
        read.extend(sensors(&events).into_iter().map(|one| one.id.clone()));
    }
    assert_eq!(read.len(), 40);
    // A person does not wait for all of them.
    home.switch(39, true);
    home.seconds(8);
    assert!(home.is_on(39));
}

/// A list, and an Automation that listens to it. The devices answer whatever a test
/// wants.
struct Talk {
    devices: Devices,
    control: Control,
    now: Duration,
    answer: fn(&Request) -> Reply,
    /// In thousandths of a lux.
    light: i32,
    asked: Vec<Request>,
}

fn part(address: u8, name: &str) -> BusPart {
    BusPart {
        address,
        name: name.try_into().unwrap(),
        certain: true,
        works: true,
    }
}

fn value(what: &str, unit: &str) -> Value {
    Value {
        what: what.try_into().unwrap(),
        unit: unit.try_into().unwrap(),
        thousandths: 1,
    }
}

fn with_light_sensor(request: &Request) -> Reply {
    match request {
        Request::About => Reply::About(About {
            name: "Fake".try_into().unwrap(),
            chip: "Fake".try_into().unwrap(),
            firmware: NEWEST.try_into().unwrap(),
            id: [1; 6],
            uptime_seconds: 1,
            free_memory: 1,
            start: Start::Power,
            description: Kept::Description,
            update: LastUpdate::Fine,
        }),
        Request::Functions => Reply::Functions(Functions::from_slice(&[bus()]).unwrap()),
        Request::Search => Reply::Found([part(LIGHT_SENSOR, "BH1750")].into_iter().collect()),
        Request::Health => {
            let health = Health {
                address: LIGHT_SENSOR,
                name: "BH1750".try_into().unwrap(),
                works: true,
                age: Some(0),
                since: 1,
                losses: 0,
            };
            Reply::Health([health].into_iter().collect())
        }
        Request::Measure(_) => Reply::Measured([value("light", "lx")].into_iter().collect()),
        _ => Reply::Refused(Refusal::NotUnderstood),
    }
}

impl Talk {
    fn new(count: usize, answer: fn(&Request) -> Reply) -> Talk {
        let mut talk = Talk {
            devices: Devices::default(),
            control: Control::default(),
            now: Duration::from_secs(5000),
            answer,
            light: 1,
            asked: Vec::new(),
        };
        for at in 0..count {
            let key = managers_tests::device(at);
            let name = format!("Device {at}");
            talk.devices.add(key, &name, &[]).unwrap();
            talk.devices.know(key, &[bus()], "");
        }
        talk.control.serve(true, &mut talk.devices);
        for at in 0..count {
            let device = managers_tests::device(at);
            let address = address("192.168.1.40:4000");
            talk.input(Input::Connected { device, address });
        }
        talk.input(Input::Nothing);
        talk
    }

    fn input(&mut self, input: Input) {
        let mut outputs = std::collections::VecDeque::from(self.devices.handle(input, self.now));
        while let Some(output) = outputs.pop_front() {
            match output {
                Output::Chat(event) => self.control.heard(&event),
                Output::Measured(device) => self.control.measured(device),
                Output::Control { number, result } => self.control.answered(number, result),
                Output::Disconnect(_)
                | Output::HangUp(_)
                | Output::Keys(_)
                | Output::Leave { .. }
                | Output::LeaveLater { .. } => {}
                Output::Send {
                    device,
                    number,
                    request,
                } => {
                    let mut reply = (self.answer)(&request);
                    if let Reply::Measured(values) = &mut reply {
                        values
                            .iter_mut()
                            .for_each(|one| one.thousandths *= self.light);
                    }
                    self.asked.push(*request);
                    let reply = Box::new(reply);
                    let input = Input::Reply {
                        device,
                        number,
                        reply,
                    };
                    outputs.extend(self.devices.handle(input, self.now));
                }
            }
        }
    }

    /// One more round of all devices.
    fn measure(&mut self, light: i32) {
        self.light = light;
        self.now += Duration::from_secs(30);
        self.input(Input::Nothing);
    }

    fn next(&mut self) -> Option<ControlEvent> {
        self.control.next(&self.devices)
    }

    fn hear(&mut self) -> Vec<ControlEvent> {
        std::iter::from_fn(|| self.next()).collect()
    }
}

#[test]
fn an_automation_that_does_not_read_costs_nothing_and_gets_the_newest() {
    let mut talk = Talk::new(3, with_light_sensor);
    talk.control.connected(&mut talk.devices);
    assert_eq!(sensors(&talk.hear()).len(), 3);
    for light in 2..500 {
        talk.measure(light);
    }
    // One of them is on its way already.
    let first = talk.next();
    assert!(matches!(first, Some(ControlEvent::Sensor(_))));
    talk.measure(500);
    let events = talk.hear();
    let new = sensors(&events);
    assert_eq!((new.len(), events.len()), (3, 3));
    assert!(new.iter().all(|one| one.thousandths == Some(500)));
    assert!(!talk.control.has_news());
}

/// While it reads one event, all devices have measured again.
#[test]
fn a_slow_automation_hears_the_end_and_every_device() {
    const COUNT: usize = 20;
    let mut talk = Talk::new(COUNT, with_light_sensor);
    talk.control.connected(&mut talk.devices);
    let mut first = Vec::new();
    while first.last() != Some(&ControlEvent::Complete) {
        first.push(talk.next().unwrap());
        talk.measure(first.len() as i32);
        assert!(first.len() < 100, "the end never comes");
    }
    assert_eq!(sensors(&first).len(), COUNT);
    let mut heard = BTreeSet::new();
    for light in 0..COUNT {
        let Some(ControlEvent::Sensor(sensor)) = talk.next() else {
            panic!("no sensor");
        };
        heard.insert(sensor.id);
        talk.measure(light as i32);
    }
    assert_eq!(heard.len(), COUNT);
}

/// A device that somebody took over makes up what it wants.
#[test]
fn a_hostile_device_gets_no_strange_names_and_little_room() {
    static COUNT: AtomicU32 = AtomicU32::new(0);
    let new_names = |request: &Request| match request {
        Request::Search => {
            let parts = (0..16).map(|at| part(at, "\u{1b}[31mBad\n\u{202e}"));
            Reply::Found(parts.collect())
        }
        Request::Measure(_) => {
            let names = (0..8).map(|_| {
                let count = COUNT.fetch_add(1, Ordering::Relaxed);
                value(&format!("new {count}"), "\n\u{202e}°/s")
            });
            Reply::Measured(names.collect())
        }
        request => with_light_sensor(request),
    };
    let mut talk = Talk::new(1, new_names);
    talk.control.connected(&mut talk.devices);
    let mut ids = BTreeSet::new();
    for light in 0..100 {
        talk.measure(light);
        for sensor in sensors(&talk.hear()) {
            assert_eq!((&*sensor.part, &*sensor.unit), ("31mBad", "°/s"));
            ids.insert(sensor.id.clone());
        }
    }
    assert_eq!(ids.len(), MAX_SENSORS);

    let bad_names = |request: &Request| match request {
        Request::Measure(_) => {
            let names = ["", " light", "a:b", "a\nb", "\u{202e}x", "23:light", "°"];
            Reply::Measured(names.map(|name| value(name, "")).into_iter().collect())
        }
        request => with_light_sensor(request),
    };
    let mut talk = Talk::new(1, bad_names);
    talk.control.connected(&mut talk.devices);
    assert_eq!(sensors(&talk.hear()), Vec::<&DeviceSensor>::new());
}

#[test]
fn an_age_that_cannot_be_is_none() {
    let too_old = |request: &Request| match with_light_sensor(request) {
        Reply::Health(mut health) => {
            health[0].age = Some(u32::MAX);
            Reply::Health(health)
        }
        reply => reply,
    };
    let without_health = |request: &Request| match request {
        Request::Health => Reply::Refused(Refusal::NotUnderstood),
        request => with_light_sensor(request),
    };
    let answers: [fn(&Request) -> Reply; 2] = [too_old, without_health];
    for answer in answers {
        let mut talk = Talk::new(1, answer);
        talk.control.connected(&mut talk.devices);
        let events = talk.hear();
        let new = sensors(&events)[0];
        assert_eq!((new.thousandths, new.measured), (Some(1), None));
    }
}

/// A sensor and a function never share a name, so a wish cannot hit the wrong one.
#[test]
fn a_function_with_the_name_of_a_sensor_does_not_exist() {
    let same_name = |request: &Request| match request {
        Request::Functions => {
            let functions = [bus(), output("23:light", PIN)];
            Reply::Functions(Functions::from_slice(&functions).unwrap())
        }
        request => with_light_sensor(request),
    };
    let mut talk = Talk::new(1, same_name);
    let key = managers_tests::device(0);
    let functions = vec![bus(), output("23:light", PIN)];
    talk.input(Input::Chat(DevicesRequest::Accept {
        device: key,
        functions: functions.clone(),
    }));
    talk.input(Input::Chat(DevicesRequest::Describe {
        id: 1,
        device: key,
        functions: functions.clone(),
    }));
    // Not from the stick either.
    talk.devices.know(key, &functions, "");
    talk.control.connected(&mut talk.devices);
    let events = talk.hear();
    assert_eq!(things(&events), Vec::<&DeviceThing>::new());

    let mut home = Home::with_sensors(1, 1, NEWEST);
    home.connect_control();
    home.seconds(1);
    hear(&mut home.center);
    home.wish(1, home.sensor(0), true);
    assert_eq!(home.hear_answers(), [failed(1, ControlProblem::Unknown)]);
}

#[test]
fn wishes_come_before_the_sensors() {
    let mut talk = Talk::new(1, with_light_sensor);
    let device = managers_tests::device(0);
    talk.devices.know(device, &[output(LIGHT, PIN), bus()], "");
    talk.answer = |request| match request {
        Request::Functions => {
            Reply::Functions(Functions::from_slice(&[output(LIGHT, PIN), bus()]).unwrap())
        }
        Request::Search => Reply::Found((0..4).map(|at| part(at, "x")).collect()),
        Request::Switch { on, .. } => Reply::State { on: *on },
        Request::Read { .. } => Reply::State { on: false },
        request => with_light_sensor(request),
    };
    let rights = Rights::ALL;
    talk.input(Input::Chat(DevicesRequest::Allow { device, rights }));
    let address = address("192.168.1.40:4000");
    talk.input(Input::Connected { device, address });
    talk.now += Duration::from_secs(60);
    talk.asked.clear();
    // The search is on its way, and its answer leads to a question for each part.
    let mut sent = talk.devices.handle(Input::Nothing, talk.now);
    while let [
        Output::Send {
            number, request, ..
        },
    ] = &sent[..]
        && **request != Request::Search
    {
        let (number, reply) = (*number, Box::new((talk.answer)(request)));
        let input = Input::Reply {
            device,
            number,
            reply,
        };
        sent = talk.devices.handle(input, talk.now);
        sent.retain(|output| matches!(output, Output::Send { .. }));
    }
    let [
        Output::Send {
            number, request, ..
        },
    ] = &sent[..]
    else {
        panic!("{sent:?}");
    };
    assert_eq!(**request, Request::Search);
    let (function, on, agreed) = (LIGHT.into(), true, true);
    let wish = DevicesRequest::Switch {
        id: 1,
        device,
        function,
        on,
        agreed,
    };
    assert_eq!(talk.devices.handle(Input::Chat(wish), talk.now), []);
    let reply = Box::new((talk.answer)(request));
    let number = *number;
    talk.input(Input::Reply {
        device,
        number,
        reply,
    });
    let is_switch = |request: &Request| matches!(request, Request::Switch { .. });
    let is_measure = |request: &Request| matches!(request, Request::Measure(_));
    let switch = talk.asked.iter().position(is_switch).unwrap();
    let measure = talk.asked.iter().position(is_measure).unwrap();
    assert!(switch < measure, "{:?}", talk.asked);
}

#[test]
fn another_list_does_not_end_a_sensor() {
    let mut talk = Talk::new(1, with_light_sensor);
    talk.control.connected(&mut talk.devices);
    let events = talk.hear();
    let before = sensors(&events)[0].clone();
    let saved = talk.devices.save();
    talk.devices.load(&saved).unwrap();
    talk.input(Input::ChatConnected);
    let unknown = DeviceSensor {
        thousandths: None,
        measured: None,
        is_reached: false,
        ..before
    };
    assert_eq!(sensors(&talk.hear()), [&unknown]);
}

/// A person has to agree first, whenever somebody describes it.
#[test]
fn no_value_of_a_bus_that_nobody_accepted_arrives() {
    for wait in 0..32 {
        let mut home = Home::with_sensors(1, 1, NEWEST);
        home.connect_control();
        home.seconds(40 + wait);
        hear(&mut home.center);
        let mut moved = bus();
        moved.pin += 2;
        home.describe(0, &[output(LIGHT, PIN), moved]);
        home.things[0].device.board.shine(60);
        home.work(0);
        let mut events = Vec::new();
        for _ in 0..60 {
            home.seconds(1);
            events.extend(hear(&mut home.center));
        }
        let told = sensors(&events);
        let is_old = |one: &&DeviceSensor| one.thousandths == Some(100_000);
        assert!(told.iter().rev().skip(1).all(is_old), "{wait}: {told:?}");
        assert_eq!(told.last().expect("the end").thousandths, None, "{wait}");
    }
}

/// It got good firmware again, and a person accepted what it has now.
#[test]
fn made_up_names_make_room_after_a_person_accepted_the_device_anew() {
    static COUNT: AtomicU32 = AtomicU32::new(0);
    let new_names = |request: &Request| match request {
        Request::Measure(_) => {
            let names = (0..8).map(|_| {
                let count = COUNT.fetch_add(1, Ordering::Relaxed);
                value(&format!("new {count}"), "")
            });
            Reply::Measured(names.collect())
        }
        request => with_light_sensor(request),
    };
    let moved = || Function { pin: 9, ..bus() };
    let mut talk = Talk::new(1, new_names);
    talk.control.connected(&mut talk.devices);
    let mut known = BTreeSet::new();
    let mut follow = |talk: &mut Talk| {
        let mut newest = None;
        for event in talk.hear() {
            match event {
                ControlEvent::Sensor(sensor) => {
                    known.insert(sensor.id.name.clone());
                    newest = Some(sensor);
                }
                ControlEvent::SensorGone(id) => assert!(known.remove(&id.name)),
                _ => {}
            }
        }
        (known.clone(), newest)
    };
    for light in 0..10 {
        talk.measure(light);
    }
    let (made_up, _) = follow(&mut talk);
    assert_eq!(made_up.len(), MAX_SENSORS);

    talk.answer = with_light_sensor;
    talk.measure(5);
    assert_eq!(follow(&mut talk).0, made_up, "nobody has accepted that");
    talk.answer = |request| match request {
        Request::Functions => {
            let functions = [Function { pin: 9, ..bus() }];
            Reply::Functions(Functions::from_slice(&functions).unwrap())
        }
        request => with_light_sensor(request),
    };
    talk.measure(5);
    let device = managers_tests::device(0);
    let functions = vec![moved()];
    talk.input(Input::Chat(DevicesRequest::Accept { device, functions }));
    talk.input(Input::Nothing);
    let (now, newest) = follow(&mut talk);
    let newest = newest.expect("the light");
    assert_eq!(
        (&*newest.id.name, newest.thousandths),
        ("23:light", Some(5))
    );
    // Only as many as the new ones need.
    assert_eq!(now.len(), MAX_SENSORS);
    assert_eq!(made_up.difference(&now).count(), 1);
    // Whoever takes it over now does not get more either.
    talk.answer = |request| match request {
        Request::Functions => {
            let functions = [Function { pin: 9, ..bus() }];
            Reply::Functions(Functions::from_slice(&functions).unwrap())
        }
        Request::Measure(_) => {
            let count = COUNT.fetch_add(1, Ordering::Relaxed);
            let new = value(&format!("more {count}"), "");
            Reply::Measured([new].into_iter().collect())
        }
        request => with_light_sensor(request),
    };
    let mut all = BTreeSet::new();
    for light in 0..200 {
        talk.measure(light);
        all.extend(follow(&mut talk).0);
    }
    assert!(all.len() < 2 * MAX_SENSORS, "{}", all.len());
}

/// The search was on its way when the person took the right away.
#[test]
fn the_page_shows_no_parts_without_the_right_to_observe() {
    let mut talk = Talk::new(1, with_light_sensor);
    let device = managers_tests::device(0);
    talk.input(Input::Chat(DevicesRequest::Watch(Some(device))));
    let outputs = talk.devices.handle(Input::Nothing, talk.now);
    let mut waiting = std::collections::VecDeque::from(outputs);
    let mut parts = 0;
    let mut is_allowed = true;
    for _ in 0..200 {
        let Some(output) = waiting.pop_front() else {
            talk.now += SECOND;
            waiting.extend(talk.devices.handle(Input::Nothing, talk.now));
            continue;
        };
        match output {
            Output::Chat(DevicesEvent::Part { .. }) if !is_allowed => parts += 1,
            Output::Send {
                number, request, ..
            } => {
                if is_allowed && *request == Request::Search {
                    is_allowed = false;
                    let observe = false;
                    let rights = Rights {
                        observe,
                        ..Rights::ALL
                    };
                    let allow = DevicesRequest::Allow { device, rights };
                    waiting.extend(talk.devices.handle(Input::Chat(allow), talk.now));
                }
                let reply = Box::new((talk.answer)(&request));
                let input = Input::Reply {
                    device,
                    number,
                    reply,
                };
                waiting.extend(talk.devices.handle(input, talk.now));
            }
            _ => {}
        }
    }
    assert!(!is_allowed);
    assert_eq!(parts, 0);
}
