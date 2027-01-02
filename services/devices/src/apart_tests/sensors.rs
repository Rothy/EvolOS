//! What the sensors measure, on the way to Automation on another EvolOS.

use evolos_device::{Function, Functions, Kind};
use evolos_fake_device::LIGHT_SENSOR;

use super::{alone::Alone, *};
use crate::apart::{FromLeader, ToLeader};

impl Apart {
    /// A person accepts a bus with a light sensor on each of the devices.
    pub(super) fn with_sensors(mut self) -> Apart {
        let bus = Function {
            name: "sensors".try_into().unwrap(),
            pin: 4,
            kind: Kind::Bus { clock: 5 },
        };
        let functions = vec![crate::tests::output(LIGHT, PIN), bus];
        for thing in 0..self.home.things.len() {
            let device = &mut self.home.things[thing].0;
            let described = Functions::from_slice(&functions).unwrap();
            device.over_cable(Request::Describe(described));
            device.board.set_firmware("0.8.0");
            device.board.plug(LIGHT_SENSOR);
            device.node.work();
            device.node.work();
        }
        self.pass(15);
        for thing in 0..self.home.things.len() {
            let device = self.home.things[thing].0.key();
            let functions = functions.clone();
            self.ask(0, DevicesRequest::Accept { device, functions });
        }
        self.pass(1);
        self
    }

    fn the_sensor(&self, at: usize) -> &DeviceSensor {
        let sensors = &self.minds[at].sensors;
        assert_eq!(sensors.len(), 1);
        sensors.values().next().unwrap()
    }
}

fn count(events: &[ControlEvent]) -> usize {
    let sensors = events.iter();
    sensors
        .filter(|event| matches!(event, ControlEvent::Sensor(_)))
        .count()
}

#[test]
fn the_other_one_gets_the_values_with_the_time_on_its_own_clock() {
    let mut apart = Apart::separated(2, 1).with_sensors();
    apart.home.pcs[1].ahead = Duration::from_secs(5000);
    apart.pass(35);
    let sensor = apart.the_sensor(1);
    assert_eq!(
        (sensor.thousandths, sensor.is_reached),
        (Some(100_000), true)
    );
    let age = apart.home.now_of(1) - sensor.measured.unwrap();
    assert!(age <= Duration::from_secs(31), "{age:?}");
    assert_eq!(
        apart.the_sensor(0).thousandths,
        None,
        "it runs nothing here"
    );
    apart.minds[0].heard.clear();

    // Many more than may be on their way at once.
    apart.minds[1].heard.clear();
    apart.pass(1500);
    let heard = count(&apart.minds[1].heard);
    assert!((48..=52).contains(&heard), "{heard}");
    assert_eq!(apart.minds[0].heard, []);

    // All of it before the end, for a new Automation too.
    apart.start(1);
    apart.pass(1);
    let heard = &apart.minds[1].heard;
    assert_eq!(count(heard), 1);
    assert_eq!(heard.last(), Some(&ControlEvent::Complete));

    let device = apart.home.things[0].0.key();
    apart.ask(0, DevicesRequest::Remove { device });
    assert_eq!(apart.minds[1].sensors.len(), 0);
}

/// Nobody measured anything because the devices belong to somebody else now.
#[test]
fn a_handover_ends_no_sensor() {
    let mut apart = Apart::new(2, 1).with_sensors();
    apart.pass(1);
    let id = apart.the_sensor(0).id.clone();
    let kitchen = apart.home.own_key(1);
    apart.minds[0].heard.clear();
    apart.ask(0, DevicesRequest::ChangeActive(kitchen));
    apart.pass(5);
    let gone = |mind: &Mind| {
        let mut heard = mind.heard.iter();
        heard.any(|event| matches!(event, ControlEvent::SensorGone(_)))
    };
    assert!(!gone(&apart.minds[0]) && !gone(&apart.minds[1]));
    let before = apart.the_sensor(0);
    assert_eq!((before.thousandths, before.is_reached), (None, false));
    let new = apart.the_sensor(1);
    assert_eq!((&new.id, new.thousandths), (&id, Some(100_000)));
}

/// Nobody saved the sensors, but what can have one is known before the end.
#[test]
fn after_a_start_the_bus_comes_before_the_end_and_the_sensor_after_it() {
    let mut apart = Apart::new(2, 1).with_sensors();
    let owner = apart.the_sensor(0).id.owner;
    apart.home.switch_off(0);
    apart.home.switch_on(0);
    apart.start(0);
    apart.pass(1);
    // It takes a moment until the first device is there.
    apart.home.connect_things(0);
    apart.pass(3);
    let heard = &apart.minds[0].heard;
    let place = |is_it: &dyn Fn(&ControlEvent) -> bool| heard.iter().position(is_it).unwrap();
    let is_accepted = true;
    let bus = place(&|event| *event == ControlEvent::Bus { owner, is_accepted });
    let end = place(&|event| *event == ControlEvent::Complete);
    let sensor = place(&|event| matches!(event, ControlEvent::Sensor(_)));
    assert!(bus < end && end < sensor, "{heard:?}");
}

/// Automation can know a sensor from before that, and nobody else does any more.
#[test]
fn what_ended_during_a_break_has_no_bus() {
    // Automation was off when the device was removed.
    let mut apart = Apart::separated(2, 1).with_sensors();
    apart.pass(35);
    assert_eq!(apart.minds[1].buses.len(), 1);
    apart.home.switch_off(1);
    let device = apart.home.things[0].0.key();
    apart.ask(0, DevicesRequest::Remove { device });
    apart.home.switch_on(1);
    apart.start(1);
    apart.pass(60);
    let mind = &apart.minds[1];
    assert!(mind.is_complete);
    assert_eq!((mind.buses.len(), mind.sensors.len()), (0, 0));

    // The PC was off when somebody took the bus out of the description.
    let mut apart = Apart::new(2, 1).with_sensors();
    let owner = apart.the_sensor(0).id.owner;
    apart.home.switch_off(0);
    let functions = vec![crate::tests::output(LIGHT, PIN)];
    let device = &mut apart.home.things[0].0;
    let described = Functions::from_slice(&functions).unwrap();
    device.over_cable(Request::Describe(described));
    let device = device.key();
    apart.home.switch_on(0);
    apart.home.connect_things(0);
    apart.start(0);
    apart.pass(15);
    assert!(apart.minds[0].buses.contains(&owner), "nobody accepted it");
    apart.ask(0, DevicesRequest::Accept { device, functions });
    let is_accepted = false;
    let gone = ControlEvent::Bus { owner, is_accepted };
    assert_eq!(apart.minds[0].heard.last(), Some(&gone));
}

/// The second PC does nothing more by itself after that.
fn leader() -> Alone {
    let mut alone = Alone::leader();
    alone.apart = alone.apart.with_sensors();
    alone.go_on();
    alone
}

fn events(said: &[FromLeader]) -> Vec<ControlEvent> {
    let events = said.iter().filter_map(|message| match message {
        FromLeader::Event { event, .. } => Some(event.clone()),
        _ => None,
    });
    events.collect()
}

/// It cannot read these events, so it would never say that it took them, and soon
/// none at all would be on their way any more.
#[test]
fn an_older_evolos_gets_no_sensors_and_goes_on() {
    let mut alone = leader();
    let begin = events(&alone.begin(1));
    assert_eq!(count(&begin), 0);
    assert_eq!(begin.last(), Some(&ControlEvent::Complete));
    let taken = begin.len() as u8;
    let heard = |count| ToLeader::Heard { stream: 1, count };
    alone.send(&heard(taken));
    for _ in 0..50 {
        assert!(alone.pass(30).is_empty());
        let now = alone.apart.home.now_of(0);
        let deadline = alone.apart.center(0).deadline(now);
        assert!(deadline.is_some_and(|deadline| deadline > now), "it rests");
    }
    let question = alone.asked(1, 1, 0);
    alone.answer(1, question);
    assert!(alone.apart.is_on(0));
}

#[test]
fn only_a_new_enough_evolos_gets_them_and_never_too_many() {
    let mut alone = leader();
    alone.send(&ToLeader::Sensors { stream: 1 });
    let begin = events(&alone.begin(1));
    assert_eq!(count(&begin), 2);
    assert_eq!(begin.last(), Some(&ControlEvent::Complete));
    // It takes nothing, and later all at once.
    let mut on_way = begin.len();
    for _ in 0..50 {
        on_way += from(alone.pass(30)).len();
    }
    assert_eq!(on_way, usize::from(ON_WAY));
    alone.apart.home.things[0].0.board.shine(60);
    for _ in 0..2 {
        alone.apart.home.things[0].0.node.work();
    }
    assert!(alone.pass(30).is_empty());
    let heard = ToLeader::Heard {
        stream: 1,
        count: ON_WAY,
    };
    let new = events(&from(alone.send(&heard)));
    assert_eq!(count(&new), 2, "only the newest ones waited");
    let has_newest = |event: &ControlEvent| matches!(event, ControlEvent::Sensor(one) if one.thousandths == Some(50_000));
    assert!(new.iter().any(has_newest));
    // What was said for one visit says nothing about the next.
    assert_eq!(count(&events(&alone.begin(2))), 0);
}

fn from(said: Vec<Vec<u8>>) -> Vec<FromLeader> {
    let said = said.iter().map(|data| postcard::from_bytes(data).unwrap());
    said.collect()
}

/// An older active manager skips the first messages, because it cannot read them.
#[test]
fn whoever_runs_automation_says_first_that_it_knows_sensors() {
    let mut alone = Alone::member();
    alone.fake().ways[0].1 += 1;
    let said = alone.go_on();
    let said = said.iter().map(|data| postcard::from_bytes(data).unwrap());
    let said: Vec<ToLeader> = said.collect();
    let [
        ToLeader::Sensors { stream: first },
        ToLeader::Confirms { stream: second },
        ToLeader::Names { stream: third },
        ToLeader::Rules { stream: fourth },
        ToLeader::Begin { stream, .. },
    ] = said[..]
    else {
        panic!("{said:?}");
    };
    assert_eq!([first, second, third, fourth], [stream; 4]);

    let sensor = |measured| {
        ControlEvent::Sensor(DeviceSensor {
            id: ThingId {
                owner: [7; 16],
                name: "23:light".into(),
            },
            part: "BH1750".into(),
            is_certain: false,
            what: "light".into(),
            unit: "lx".into(),
            thousandths: Some(1),
            measured: Some(measured),
            device: "Hall".into(),
            room: None,
            is_reached: true,
        })
    };
    let now = alone.apart.home.now_of(1);
    // An hour ago, this PC was not on yet.
    let hour = Duration::from_secs(3600);
    for (age, expected) in [
        (
            Duration::from_millis(500),
            Some(now - Duration::from_millis(500)),
        ),
        (hour, None),
    ] {
        let sent = 2 * hour;
        let event = sensor(sent - age);
        alone.send(&FromLeader::Event {
            stream,
            sent,
            event,
        });
        alone.apart.listen(1);
        assert_eq!(alone.apart.the_sensor(1).measured, expected);
    }
}
