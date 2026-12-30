//! Invented automations for the tests and the preview. EvolOS never shows them.

use std::time::Duration;

use super::{Addition, Days, Does, Link, Net, Node, Pause, Start, State, What};

pub const HOUR: u64 = 3600;
/// On the steady clock.
pub const NOW: Duration = Duration::from_secs(20 * HOUR);
/// Milliseconds since 1970: a Monday, 16:40.
pub const WALL: u64 = (20_451 * 24 * HOUR + 16 * HOUR + 40 * 60) * 1000;
/// 14:05 on this clock.
pub const SINCE: Duration = Duration::from_secs(20 * HOUR - 2 * HOUR - 35 * 60);

fn clock(net: &mut Net, hour: u16, minute: u16, days: Days) -> u32 {
    let minute = hour * 60 + minute;
    net.add(Node::new(What::Start(Start::Clock { minute, days }), ""))
}

fn thing(number: u32, name: &str, about: &str, room: &str, value: &str) -> Node {
    Node {
        about: about.into(),
        room: (!room.is_empty()).then(|| room.into()),
        value: value.into(),
        ..Node::new(What::Thing(number), name)
    }
}

fn you() -> Node {
    Node {
        about: "On the screen of this EvolOS".into(),
        ..Node::new(What::Person(0), "You")
    }
}

/// A pump with each kind of start, state and connection. Returns its number too.
pub fn garden() -> (Net, u32) {
    let mut net = Net::default();
    net.sunrise = Some(8 * 60 + 12);
    net.sunset = Some(16 * 60 + 21);
    let pump = net.add(thing(1, "Pump", "Shed", "Garden", "On"));
    let valve = net.add(Node {
        state: State::NotReached { since: Some(SINCE) },
        ..thing(2, "Valve", "Greenhouse", "Garden", "Closed")
    });
    let light = net.add(Node {
        state: State::Differs {
            should: "off".into(),
            is: "on".into(),
        },
        ..thing(3, "Garden light", "Shed", "Garden", "On")
    });
    let fountain = net.add(Node {
        state: State::Paused(Pause::Until("Sunday".into())),
        ..thing(4, "Fountain", "Shed", "Garden", "Off")
    });
    let lamp = net.add(thing(5, "Hall lamp", "Hall board", "Hall", "Off"));
    let you = net.add(you());
    let refill = net.add(Node::new(What::Task(1), "Fill up the water"));
    let value = What::Start(Start::Value {
        source: 9,
        limit: "Below 20 % damp".into(),
    });
    let dry = net.add(Node {
        about: "Soil in the greenhouse".into(),
        ..Node::new(value, "")
    });
    let button = What::Start(Start::Event {
        source: 8,
        what: "Button pressed".into(),
    });
    let button = net.add(Node {
        about: "Beside the back door".into(),
        ..Node::new(button, "")
    });
    let noon = clock(&mut net, 11, 37, Days::ALL);
    let morning = clock(&mut net, 6, 30, Days::range(0, 4));
    let sunset = net.add(Node::new(What::Start(Start::Sunset), ""));
    let mut link = |from, does, to, addition: Option<Addition>, sentence: &str| {
        net.link(Link {
            addition,
            sentence: sentence.into(),
            ..Link::new(from, does, to)
        });
    };
    let waters = "The garden gets water in the morning and at noon.";
    let ten = Some(Addition::For(10));
    link(noon, Does::TurnsOn, pump, ten.clone(), waters);
    link(morning, Does::TurnsOn, pump, ten, waters);
    let night = "Nothing runs in the garden at night.";
    link(sunset, Does::TurnsOff, pump, None, night);
    link(sunset, Does::TurnsOff, fountain, None, night);
    let evening = "The garden and the hall are lit in the evening.";
    link(sunset, Does::TurnsOn, light, None, evening);
    link(sunset, Does::TurnsOn, lamp, None, evening);
    let dark = Some(Addition::OnlyIf("not raining".into()));
    let soil = "The greenhouse never dries out.";
    link(dry, Does::TurnsOn, pump, dark, soil);
    let on = Some(Addition::When("on".into()));
    link(pump, Does::Opens, valve, on, soil);
    let empty = Some(Addition::When("out of water".into()));
    let dry_run = "The pump never runs without water.";
    link(pump, Does::AsksFor, refill, empty.clone(), dry_run);
    link(pump, Does::Tells, you, empty, dry_run);
    let long = Some(Addition::After(30));
    let limit = "The pump stops after 30 minutes at the latest.";
    link(pump, Does::TurnsOff, pump, long, limit);
    net.link(Link {
        system: Some("Home Assistant".into()),
        sentence: "The button at the back door starts the pump.".into(),
        ..Link::new(button, Does::TurnsOn, pump)
    });
    (net, pump)
}

/// A house or a company with so many things, eight in each room.
pub fn many(count: usize) -> Net {
    const ROOMS: [&str; 7] = [
        "Kitchen",
        "Living room",
        "Bathroom",
        "Bedroom",
        "Hall",
        "Cellar",
        "Garden",
    ];
    const WHAT: [&str; 8] = [
        "Ceiling light",
        "Blind",
        "Heating",
        "Fan",
        "Socket",
        "Table lamp",
        "Freezer",
        "Water sensor",
    ];
    let mut net = Net::default();
    net.sunrise = Some(8 * 60 + 12);
    net.sunset = Some(16 * 60 + 21);
    let you = net.add(you());
    let sunset = net.add(Node::new(What::Start(Start::Sunset), ""));
    let sunrise = net.add(Node::new(What::Start(Start::Sunrise), ""));
    let mut last_lamp = None;
    for at in 0..count {
        let (what, room) = (at % WHAT.len(), at / WHAT.len());
        let floor = room / ROOMS.len();
        let room = match floor {
            0 => ROOMS[room % ROOMS.len()].into(),
            _ => format!("{} {}", ROOMS[room % ROOMS.len()], floor + 1),
        };
        let about = format!("Board {}", at / 4 + 1);
        let state = match at {
            _ if at % 37 == 11 => State::NotReached { since: Some(SINCE) },
            _ if at % 53 == 20 => State::Differs {
                should: "off".into(),
                is: "on".into(),
            },
            _ => State::Works,
        };
        let thing = net.add(Node {
            state,
            ..thing(at as u32, WHAT[what], &about, &room, "Off")
        });
        let source = at as u32;
        let hour = 6 + (at / WHAT.len() % 5) as u16;
        let (start, does, to) = match what {
            0 => (sunset, Does::TurnsOn, thing),
            1 => {
                net.link(Link::new(sunrise, Does::Opens, thing));
                (sunset, Does::Closes, thing)
            }
            2 => {
                let start = clock(&mut net, hour, 0, Days::range(0, 4));
                (start, Does::SetsTo("21 °C".into()), thing)
            }
            3 => {
                let limit = "Above 60 % damp".into();
                let start = Start::Value { source, limit };
                let start = net.add(Node::new(What::Start(start), ""));
                (start, Does::TurnsOn, thing)
            }
            4 => {
                let start = clock(&mut net, 22, 30, Days::ALL);
                (start, Does::TurnsOff, thing)
            }
            5 => {
                let what = "Button pressed".into();
                let start = Start::Event { source, what };
                let start = net.add(Node::new(What::Start(start), ""));
                // Some lamps go on together with the one in the room before.
                if let Some(lamp) = last_lamp.filter(|_| at % 3 == 0) {
                    net.link(Link::new(lamp, Does::TurnsOn, thing));
                }
                last_lamp = Some(thing);
                (start, Does::TurnsOn, thing)
            }
            6 => {
                let limit = "Above -12 °C".into();
                let start = Start::Value { source, limit };
                let start = net.add(Node::new(What::Start(start), ""));
                net.link(Link::new(start, Does::TooWarm, thing));
                (thing, Does::Tells, you)
            }
            _ => (thing, Does::Tells, you),
        };
        net.link(Link::new(start, does, to));
    }
    net
}
