//! What Automation knows of the devices themselves, also of those without anything
//! connected to them.

use evolos_device::Functions;
use evolos_protocol::Tag;

use super::{alone::Alone, *};
use crate::apart::{FromLeader, ToLeader};

impl Apart {
    /// The devices as their own page shows them.
    fn known_to(&self, leader: usize) -> BTreeMap<[u8; 16], NetDevice> {
        let devices = self.home.pcs[leader].center.devices.all.iter();
        let devices = devices.map(|device| NetDevice {
            owner: owner(&device.key),
            name: device.name.clone(),
            tags: device.tags().into(),
        });
        devices.map(|device| (device.owner, device)).collect()
    }

    pub(super) fn assert_named(&self, at: usize, leader: usize) {
        assert_eq!(self.minds[at].devices, self.known_to(leader));
    }

    fn tag(&mut self, thing: usize, tags: &[&str]) {
        let device = self.home.things[thing].0.key();
        let tags = tags.iter().map(|tag| Tag::read(tag).unwrap()).collect();
        self.ask(0, DevicesRequest::Tag { device, tags });
    }

    fn rename(&mut self, thing: usize, name: &str) {
        let device = self.home.things[thing].0.key();
        let name = name.into();
        self.ask(0, DevicesRequest::Rename { device, name });
    }

    /// The names that it heard since the last time.
    fn news(&mut self, at: usize) -> Vec<ControlEvent> {
        let heard = core::mem::take(&mut self.minds[at].heard).into_iter();
        heard.filter(is_named).collect()
    }
}

fn is_named(event: &ControlEvent) -> bool {
    matches!(event, ControlEvent::Device(_) | ControlEvent::DeviceGone(_))
}

#[test]
fn automation_knows_each_device_before_the_end_and_then_each_change() {
    for at in [0, 1] {
        let mut apart = match at {
            0 => Apart::new(2, 3),
            _ => Apart::separated(2, 3),
        };
        // One of them has nothing connected.
        let thing = &mut apart.home.things[2].0;
        thing.over_cable(Request::Describe(Functions::new()));
        let device = thing.key();
        apart.pass(15);
        let functions = Vec::new();
        apart.ask(0, DevicesRequest::Accept { device, functions });
        apart.tag(1, &["Room:Kitchen", "new"]);
        apart.start(at);
        apart.pass(60);
        apart.assert_named(at, 0);
        let mind = &apart.minds[at];
        assert_eq!((mind.devices.len(), mind.things.len()), (3, 2));
        let last = mind.heard.iter().rposition(is_named);
        let is_end = |event: &ControlEvent| *event == ControlEvent::Complete;
        assert!(
            last < mind.heard.iter().position(is_end),
            "{:?}",
            mind.heard
        );

        apart.news(at);
        apart.rename(2, "Shed");
        assert_eq!(apart.news(at).len(), 1);
        apart.tag(2, &["Room:Garden"]);
        assert_eq!(apart.news(at).len(), 1);
        apart.tag(2, &["Room:Garden"]);
        apart.say(0, "a lamp", Harm::Harmless);
        apart.wish(at, 1, 0, true);
        apart.pass(60);
        assert_eq!(apart.news(at), [], "nothing about them is new");
        apart.assert_named(at, 0);

        apart.ask(0, DevicesRequest::Remove { device });
        let gone = ControlEvent::DeviceGone(owner(&device));
        assert_eq!(apart.news(at), [gone]);
        apart.assert_named(at, 0);
    }
}

#[test]
fn whoever_was_away_gets_all_names_anew() {
    let mut apart = Apart::separated(2, 2);
    apart.assert_named(1, 0);
    apart.home.switch_off(0);
    apart.pass(60);
    assert!(apart.minds[1].devices.is_empty(), "nobody is there to ask");
    apart.home.switch_on(0);
    apart.home.connect_things(0);
    apart.start(0);
    apart.pass(60);
    assert_eq!(apart.minds[1].devices.len(), 2);
    apart.assert_named(1, 0);
}

/// It could not read them, and then nothing would be on its way any more.
#[test]
fn an_older_evolos_gets_no_names_and_goes_on() {
    let mut alone = Alone::leader();
    let named = |said: &[FromLeader]| {
        let named = said.iter().filter(
            |message| matches!(message, FromLeader::Event { event, .. } if is_named(event)),
        );
        named.count()
    };
    assert_eq!(named(&alone.begin(1)), 0);
    let device = alone.apart.home.things[0].0.key();
    // Only that, or the real second PC would begin a visit of its own.
    alone.apart.home.ask(0, DevicesRequest::Remove { device });
    let said = alone.go_on();
    let said = said.iter().map(|data| postcard::from_bytes(data).unwrap());
    let said: Vec<FromLeader> = said.collect();
    assert_eq!(named(&said), 0, "{said:?}");
    assert!(!said.is_empty(), "its light is gone");

    alone.send(&ToLeader::Names { stream: 2 });
    assert_eq!(named(&alone.begin(2)), 1);
    // What was said for one visit says nothing about the next.
    assert_eq!(named(&alone.begin(3)), 0);
}

/// Without that, it would wait and save nothing for some seconds.
#[test]
fn automation_hears_at_once_that_nothing_was_saved() {
    for at in [0, 1] {
        let mut apart = match at {
            0 => Apart::new(2, 1),
            _ => Apart::separated(2, 1),
        };
        for saved in [&b""[..], b"something"] {
            if !saved.is_empty() {
                apart.keep(at, saved);
                apart.pass(15);
            }
            apart.start(at);
            apart.pass(5);
            let mind = &apart.minds[at];
            assert_eq!(mind.state.as_deref(), Some(saved));
            let mut heard = mind.heard.iter();
            heard.find(|event| **event == ControlEvent::Active(true));
            assert!(matches!(heard.next(), Some(ControlEvent::State { .. })));
        }
    }
}
