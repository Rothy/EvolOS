//! The net from its parts to what a person does with it.

mod keyboard;
mod places;

use std::time::Duration;

use evolos_protocol::{AutomationEvent, DevicesState, Sensor, Side, Use, Watched};

use super::{
    Days, Does, Link, Net, Node, Pause, Start, State, Step, What,
    columns::neighbors,
    example,
    words::{self, Clock},
};
use crate::{
    Action, Automation,
    tests::{
        SIZE,
        cards::{freezer, measuring, sensor},
        says, texts,
    },
};

/// A view that shows this net, at 16:40 on its clock.
fn showing(net: Net) -> Automation {
    let mut view = Automation::default();
    view.tick(example::NOW);
    view.set_clock(Some(example::WALL));
    view.show_net(net);
    view
}

fn own_net(sensors: impl IntoIterator<Item = Sensor>) -> Automation {
    let mut view = measuring(sensors);
    view.act(Action::Net(Step::Open));
    view
}

fn at(hour: u16, days: Days) -> Node {
    let minute = hour * 60;
    Node::new(What::Start(Start::Clock { minute, days }), "")
}

#[test]
fn the_same_start_is_there_once() {
    let mut net = Net::default();
    let morning = net.add(at(6, Days::ALL));
    let things = [1, 2, 3].map(|number| net.add(Node::new(What::Thing(number), "Lamp")));
    for thing in things {
        assert_eq!(net.add(at(6, Days::ALL)), morning);
        net.link(Link::new(morning, Does::TurnsOn, thing));
    }
    assert_eq!(neighbors(&net, morning)[1].len(), 3);
    assert_ne!(net.add(at(6, Days::range(0, 4))), morning, "other days");
    // Two freezers have the same limit, but each has its own value.
    let value = |source| {
        let limit = "Above -12 °C".into();
        Node::new(What::Start(Start::Value { source, limit }), "")
    };
    assert_ne!(net.add(value(1)), net.add(value(2)));
    net.link(Link::new(morning, Does::TurnsOn, 99));
    assert_eq!(net.links().len(), 3, "nothing leads to what is not there");
}

#[test]
fn starts_stand_in_the_order_of_the_day() {
    let mut net = Net::default();
    let thing = net.add(Node::new(What::Thing(1), "Pump"));
    let other = net.add(Node::new(What::Thing(2), "Tank"));
    let event = What::Start(Start::Event {
        source: 1,
        what: "Button pressed".into(),
    });
    let value = What::Start(Start::Value {
        source: 1,
        limit: "Below 50 lx".into(),
    });
    let sun = |start| Node::new(What::Start(start), "");
    let starts = [
        other,
        net.add(Node::new(event, "")),
        net.add(Node::new(value, "")),
        net.add(at(20, Days::ALL)),
        net.add(sun(Start::Sunset)),
        net.add(at(11, Days::range(5, 6))),
        net.add(at(11, Days::range(0, 4))),
        net.add(sun(Start::Sunrise)),
        net.add(at(6, Days::ALL)),
    ];
    for start in starts {
        net.link(Link::new(start, Does::TurnsOn, thing));
    }
    let names = |net: &Net| {
        let left = &neighbors(net, thing)[0];
        let nodes = left.iter().map(|one| &net.nodes()[one.node as usize]);
        let names = nodes.map(|node| {
            let about = words::about(node);
            format!("{} {about}", words::name(net, node))
                .trim()
                .to_string()
        });
        names.collect::<Vec<_>>()
    };
    (net.sunrise, net.sunset) = (Some(8 * 60 + 12), Some(16 * 60 + 21));
    let known = [
        "06:00 Every day",
        "Sunrise, 08:12",
        "11:00 Mon to Fri",
        "11:00 Sat and Sun",
        "Sunset, 16:21",
        "20:00 Every day",
        "Below 50 lx",
        "Button pressed",
        "Tank",
    ];
    assert_eq!(names(&net), known);
    (net.sunrise, net.sunset) = (None, None);
    assert_eq!(names(&net)[3..6], ["20:00 Every day", "Sunrise", "Sunset"]);
}

#[test]
fn days_are_read_at_a_glance() {
    let days = |on: &[usize]| {
        let mut days = Days([false; 7]);
        on.iter().for_each(|&day| days.0[day] = true);
        words::about(&at(6, days)).to_string()
    };
    assert_eq!(days(&[0, 1, 2, 3, 4]), "Mon to Fri");
    assert_eq!(days(&[5, 6]), "Sat and Sun");
    assert_eq!(days(&[0, 2, 4]), "Mon, Wed, Fri");
    assert_eq!(days(&[6]), "Sun");
    assert_eq!(days(&[]), "On no day");
}

#[test]
fn a_state_says_since_when() {
    let hours = |hours: u64| Duration::from_secs(hours * example::HOUR);
    let text = |ago: Duration, wall: Option<Duration>| {
        let now = hours(100);
        let since = Some(now - ago);
        words::state(&State::NotReached { since }, &Clock { now, wall }).unwrap()
    };
    let wall = Some(hours(24 * 20_451 + 14) + Duration::from_secs(300));
    assert_eq!(text(hours(1), wall), "Not reached since 13:05");
    assert_eq!(text(hours(15), wall), "Not reached since 23:05 yesterday");
    assert_eq!(text(hours(50), wall), "Not reached for 2 days");
    assert_eq!(text(hours(1), None), "Not reached for 1 hour");
    assert_eq!(text(Duration::from_secs(5), None), "Not reached");
}

#[test]
fn what_leads_back_is_marked_on_the_right() {
    let mut net = Net::default();
    let [one, two, three] = [1, 2, 3].map(|n| net.add(Node::new(What::Thing(n), "Pump")));
    net.link(Link::new(one, Does::TurnsOff, one));
    net.link(Link::new(one, Does::Starts, two));
    net.link(Link::new(two, Does::Starts, one));
    net.link(Link::new(one, Does::Starts, three));
    let [left, right] = neighbors(&net, one);
    assert_eq!(left.len(), 1, "it does not start itself on the left");
    let marks: Vec<_> = right.iter().map(|one| one.leads_back).collect();
    let (itself, back) = (super::columns::Loop::Itself, super::columns::Loop::Back);
    assert_eq!(marks, [Some(itself), Some(back), None]);
    let mut view = showing(net);
    view.act(Action::Net(Step::Select(one)));
    assert!(says(&mut view, words::ITSELF) && says(&mut view, words::LEADS_BACK));
}

#[test]
fn a_freezer_is_one_sentence_from_left_to_right() {
    let mut view = own_net([freezer(1, Watched::Well), sensor(1, "humidity", 40_000)]);
    let shown = texts(&mut view, SIZE);
    let place = |text: &str| {
        let place = shown.iter().position(|one| one == text);
        place.unwrap_or_else(|| panic!("{text}: {shown:?}"))
    };
    for text in [
        "Above -12 °C",
        "is too warm for",
        "after 20 min",
        "Freezer",
        "tells",
        "You",
    ] {
        place(text);
    }
    assert!(says(&mut view, "EvolOS tells you before the freezer thaws"));
    assert!(!says(&mut view, "humidity"));
    // Only one thing, so the whole net would say nothing more.
    assert!(!says(&mut view, words::TO_WHOLE));
}

#[test]
fn only_what_exists_is_in_the_net() {
    let outside = Sensor {
        what_for: Some(Use::Outside),
        ..sensor(2, "temperature", 9_000)
    };
    let mut view = own_net([sensor(1, "temperature", 21_000), outside]);
    assert!(view.net.net.nodes().is_empty());
    assert!(says(&mut view, "No automations yet"));
    view.event(AutomationEvent::Sensor(freezer(1, Watched::Well)));
    texts(&mut view, SIZE);
    assert_eq!(view.net.net.nodes().len(), 3);
    view.event(AutomationEvent::SensorGone(freezer(1, Watched::Well).id));
    texts(&mut view, SIZE);
    assert!(view.net.net.nodes().is_empty());
}

#[test]
fn each_state_of_a_sensor_has_its_look() {
    let since = Duration::from_secs(10_000 - 25 * 60);
    for (watched, state, text) in [
        (Watched::Well, State::Works, ""),
        (Watched::Beyond { since }, State::Works, ""),
        (
            Watched::New,
            State::Paused(Pause::NotBegun),
            "Does not watch yet",
        ),
        (
            Watched::Alert { since },
            State::Differs {
                should: "below -12 °C".into(),
                is: "-18 °C".into(),
            },
            "Should be below -12 °C, is -18 °C",
        ),
        (
            Watched::Silent { since },
            State::NotReached { since: Some(since) },
            "Not reached for 25 minutes",
        ),
        (Watched::Gone, State::Gone, "Its device was removed"),
        (
            Watched::Unproven,
            State::Unsure,
            "Nobody knows how old this is",
        ),
    ] {
        let mut view = own_net([freezer(1, watched)]);
        assert!(says(&mut view, text), "{text}");
        let thing = |node: &&Node| node.what.is_thing();
        let nodes = view.net.net.nodes();
        assert_eq!(nodes.iter().find(thing).unwrap().state, state);
    }
    let quiet = Sensor {
        is_quiet: true,
        ..freezer(1, Watched::Well)
    };
    assert!(says(&mut own_net([quiet]), "Alerts are off"));
    let mut cold = freezer(1, Watched::Well);
    let limit = cold.limit.as_mut().unwrap();
    (limit.side, limit.at) = (Side::Below, 3_000);
    let mut view = own_net([cold]);
    assert!(says(&mut view, "Below 3 °C") && says(&mut view, "is too cold for"));
}

#[test]
fn one_cause_is_said_once() {
    let since = |minutes: u64| Duration::from_secs(10_000 - minutes * 60);
    let away = [(1, 5), (2, 25), (3, 10)];
    let away = away.map(|(owner, ago)| freezer(owner, Watched::Away { since: since(ago) }));
    let mut view = own_net(away);
    let text = "EvolOS has not reached your devices for 25 minutes.";
    assert!(says(&mut view, text));
    assert_eq!(view.net.net.away.len(), 1);
    assert!(!says(&mut view, "Not reached"), "its things are only pale");
}

#[test]
fn a_rule_of_another_system_has_its_name() {
    let (net, pump) = example::garden();
    let links = net.links();
    let foreign = links.iter().position(|link| link.system.is_some()).unwrap();
    let mut view = showing(net);
    view.act(Action::Net(Step::Select(pump)));
    assert!(says(&mut view, "in Home Assistant"));
    assert!(!says(&mut view, "EvolOS only shows it"));
    view.act(Action::Net(Step::Explain(foreign as u32)));
    assert!(says(
        &mut view,
        "This rule is in Home Assistant. EvolOS only shows it."
    ));
}

#[test]
fn the_way_into_the_net_and_back() {
    let mut view = measuring([freezer(1, Watched::Well), freezer(2, Watched::Well)]);
    assert!(says(&mut view, words::SHOW));
    view.act(Action::Net(Step::Open));
    assert!(says(&mut view, words::TO_LIST) && !says(&mut view, words::SHOW));
    view.act(Action::Net(Step::ToList));
    assert!(says(&mut view, words::SHOW));
    view.act(Action::Net(Step::Open));
    view.act(Action::Close);
    assert!(says(&mut view, words::SHOW), "the list comes first again");
    // Without anything to show, the view says why.
    view.act(Action::Net(Step::Open));
    view.lost();
    assert!(says(&mut view, "Automation is starting"));
    view.connected();
    view.event(AutomationEvent::Devices(DevicesState::Active));
    view.event(AutomationEvent::Sensor(freezer(1, Watched::Well)));
    assert!(says(&mut view, words::TITLE));
}

#[test]
fn words_come_only_when_they_can_be_read() {
    let mut view = showing(example::many(50));
    let far = texts(&mut view, SIZE);
    assert!(far.iter().any(|text| text == "Kitchen"));
    assert!(
        !far.iter()
            .any(|text| text == "Freezer" || text == "turns on")
    );
    view.act(Action::Net(Step::Room(0)));
    assert!(texts(&mut view, SIZE).iter().any(|text| text == "Freezer"));
    for _ in 0..4 {
        view.act(Action::Net(Step::Closer));
    }
    let close = texts(&mut view, SIZE);
    assert!(close.iter().any(|text| text == "turns on"), "{close:?}");
}

#[test]
fn red_never_stands_alone() {
    let mut view = showing(example::many(50));
    assert!(
        texts(&mut view, SIZE)
            .iter()
            .any(|text| text == "1 not reached")
    );
    let (net, pump) = example::garden();
    let mut view = showing(net);
    view.act(Action::Net(Step::Select(pump)));
    assert!(says(&mut view, "Not reached since 14:05"));
}
