//! What a net is: starts, things and what follows, with the connections between
//! them. It does not know where they come from.

use alloc::{collections::BTreeMap, string::String, vec::Vec};
use core::{
    cmp::{Ordering, Reverse},
    time::Duration,
};

use evolos_elements::names::in_order;

/// Days of the week.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct Days(pub [bool; 7]);

impl Days {
    pub const ALL: Days = Days([true; 7]);

    /// From one day to another one, both included. Monday is 0.
    pub fn range(from: usize, to: usize) -> Days {
        let mut days = [false; 7];
        for (day, is_in) in days.iter_mut().enumerate() {
            *is_in = (from..=to).contains(&day);
        }
        Days(days)
    }
}

/// What starts something.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Start {
    /// In minutes since midnight.
    Clock {
        minute: u16,
        days: Days,
    },
    Sunrise,
    Sunset,
    /// A value that is reached, such as "Below 50 lx". Values of two devices are two
    /// starts, also if they read the same.
    Value {
        source: u32,
        limit: String,
    },
    /// Such as "Button pressed".
    Event {
        source: u32,
        what: String,
    },
    /// Something about any of the things in a group, such as "One is open".
    OfGroup {
        group: u32,
        what: String,
    },
}

/// What a node is. The number tells two of the same kind apart.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum What {
    Start(Start),
    Thing(u32),
    /// Several things that a person uses as one.
    Group(u32),
    /// A thing that is only there because its group is open.
    Member(u32),
    Task(u32),
    /// Somebody who hears of it.
    Person(u32),
}

impl What {
    pub fn is_start(&self) -> bool {
        matches!(self, What::Start(_))
    }

    pub fn is_thing(&self) -> bool {
        matches!(self, What::Thing(_) | What::Group(_) | What::Member(_))
    }

    /// Things come before tasks and people.
    fn rank(&self) -> u8 {
        match self {
            What::Start(_) => 0,
            What::Thing(_) | What::Group(_) | What::Member(_) => 1,
            What::Task(_) => 2,
            What::Person(_) => 3,
        }
    }
}

/// How it goes with a node or a connection. All times are on the steady clock of
/// all cells.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub enum State {
    #[default]
    Works,
    NotReached {
        since: Option<Duration>,
    },
    /// Its device was removed, but something still needs it.
    Gone,
    /// The same is true for something in this group.
    Incomplete,
    /// Desired and reported, such as "off" and "on".
    Differs {
        should: String,
        is: String,
    },
    /// The same, and a person has to do something about it.
    Wrong {
        should: String,
        is: String,
    },
    /// There is a value, but nobody knows how old it is.
    Unsure,
    Paused(Pause),
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Pause {
    /// Such as "Sunday".
    Until(String),
    /// A person wants to hear nothing about it.
    Quiet,
    /// It waits for its first good value.
    NotBegun,
}

/// How strongly something calls for a person.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Mood {
    Pale,
    Well,
    Amber,
    Red,
}

impl State {
    pub fn mood(&self) -> Mood {
        match self {
            State::Works => Mood::Well,
            State::NotReached { .. } | State::Gone | State::Incomplete | State::Wrong { .. } => {
                Mood::Red
            }
            State::Differs { .. } | State::Unsure => Mood::Amber,
            State::Paused(_) => Mood::Pale,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Node {
    pub what: What,
    /// Starts at a time have none, because the words for it are in the view.
    pub name: String,
    /// Such as the device that it belongs to.
    pub about: String,
    /// What was measured last.
    pub value: String,
    pub room: Option<String>,
    /// The other system that it comes from.
    pub system: Option<String>,
    pub state: State,
}

impl Node {
    pub fn new(what: What, name: &str) -> Node {
        Node {
            what,
            name: name.into(),
            about: String::new(),
            value: String::new(),
            room: None,
            system: None,
            state: State::Works,
        }
    }
}

/// The word on a connection. With what is left and right of it, it is a sentence.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Does {
    TurnsOn,
    TurnsOff,
    /// Such as "21 °C".
    SetsTo(String),
    Opens,
    Closes,
    Starts,
    Tells,
    AsksFor,
    TooWarm,
    TooCold,
    /// Between a start and the group in which it happens.
    In,
    /// From a member to its group.
    BelongsTo,
}

/// The one thing that a connection says besides its action.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Addition {
    /// In minutes.
    For(u32),
    /// In minutes.
    After(u32),
    /// Such as "dark".
    OnlyIf(String),
    /// Such as "on".
    When(String),
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Link {
    pub from: u32,
    pub to: u32,
    pub does: Does,
    pub addition: Option<Addition>,
    pub state: State,
    /// The other system whose rule this is.
    pub system: Option<String>,
    /// The whole automation in one sentence.
    pub sentence: String,
}

impl Link {
    pub fn new(from: u32, does: Does, to: u32) -> Link {
        Link {
            from,
            to,
            does,
            addition: None,
            state: State::Works,
            system: None,
            sentence: String::new(),
        }
    }
}

/// A whole system that is not reached. That is one cause, so its things are only
/// pale.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Away {
    /// `None` for the devices of EvolOS itself.
    pub system: Option<String>,
    pub since: Option<Duration>,
}

/// The number of a node or a connection is its place here.
#[derive(Clone, Debug, Default)]
pub struct Net {
    nodes: Vec<Node>,
    links: Vec<Link>,
    known: BTreeMap<What, u32>,
    /// Which connections lead to a node, and which ones begin there.
    ends: Vec<[Vec<u32>; 2]>,
    pub away: Vec<Away>,
    /// Of today, in minutes since midnight.
    pub sunrise: Option<u16>,
    pub sunset: Option<u16>,
}

impl Net {
    /// The same start, thing or person appears once, however often it is added.
    pub fn add(&mut self, node: Node) -> u32 {
        if let Some(&known) = self.known.get(&node.what) {
            return known;
        }
        let number = self.nodes.len() as u32;
        self.known.insert(node.what.clone(), number);
        self.nodes.push(node);
        self.ends.push([Vec::new(), Vec::new()]);
        number
    }

    /// Ignores a connection to something that is not in the net.
    pub fn link(&mut self, link: Link) {
        let (from, to) = (link.from as usize, link.to as usize);
        if from.max(to) < self.nodes.len() {
            let number = self.links.len() as u32;
            self.ends[to][0].push(number);
            self.ends[from][1].push(number);
            self.links.push(link);
        }
    }

    pub fn nodes(&self) -> &[Node] {
        &self.nodes
    }

    pub fn links(&self) -> &[Link] {
        &self.links
    }

    pub(super) fn node(&self, number: u32) -> Option<&Node> {
        self.nodes.get(number as usize)
    }

    pub(super) fn find(&self, what: &What) -> Option<u32> {
        self.known.get(what).copied()
    }

    pub(super) fn links_to(&self, node: u32) -> &[u32] {
        self.ends.get(node as usize).map_or(&[], |ends| &ends[0])
    }

    pub(super) fn links_from(&self, node: u32) -> &[u32] {
        self.ends.get(node as usize).map_or(&[], |ends| &ends[1])
    }

    /// Whether the whole system of a node is not reached.
    pub(super) fn is_away(&self, node: &Node) -> bool {
        node.what.is_thing() && self.away.iter().any(|away| away.system == node.system)
    }

    pub(super) fn mood(&self, node: &Node) -> Mood {
        if self.is_away(node) {
            Mood::Pale
        } else {
            node.state.mood()
        }
    }

    /// Both nets have the same nodes and connections at the same places. Their
    /// states can differ.
    pub(super) fn is_built_like(&self, other: &Net) -> bool {
        let nodes = |net: &Net| net.nodes.len();
        let links = |net: &Net| net.links.len();
        let is_same = |(one, two): (&Node, &Node)| {
            one.what == two.what && one.room == two.room && one.name == two.name
        };
        nodes(self) == nodes(other)
            && links(self) == links(other)
            && (self.sunrise, self.sunset) == (other.sunrise, other.sunset)
            && self.nodes.iter().zip(&other.nodes).all(is_same)
            && self
                .links
                .iter()
                .zip(&other.links)
                .all(|(one, two)| (one.from, one.to, &one.does) == (two.from, two.to, &two.does))
    }

    /// Clock times first, by the time of day, with the sun at its time of today.
    /// Then values and events, then things, tasks and people.
    pub(super) fn compare(&self, one: u32, two: u32) -> Ordering {
        let (Some(first), Some(second)) = (self.node(one), self.node(two)) else {
            return one.cmp(&two);
        };
        let names = || in_order(&first.name, &second.name);
        let order = match (&first.what, &second.what) {
            (What::Start(first), What::Start(second)) => {
                let place = |start| self.place_of(start);
                place(first).cmp(&place(second)).then_with(names)
            }
            (first, second) => first.rank().cmp(&second.rank()).then_with(names),
        };
        order.then_with(|| first.what.cmp(&second.what))
    }

    /// Which part of the starts it belongs to, and where it is there.
    fn place_of(&self, start: &Start) -> (u8, u16, Reverse<Option<Days>>) {
        // Without the time, the sun has no place among the hours.
        let sun = |minute: Option<u16>| match minute {
            Some(minute) => (0, minute, Reverse(None)),
            None => (1, 0, Reverse(None)),
        };
        match start {
            // The most days first, and then the earliest one.
            Start::Clock { minute, days } => (0, *minute, Reverse(Some(*days))),
            Start::Sunrise => sun(self.sunrise),
            Start::Sunset => sun(self.sunset),
            Start::Value { .. } => (2, 0, Reverse(None)),
            Start::Event { .. } | Start::OfGroup { .. } => (3, 0, Reverse(None)),
        }
    }
}
