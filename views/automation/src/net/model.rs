//! What a net is: what starts something, where, and what happens then. Each automation is
//! one path through these three columns. It does not know where they come from.

use alloc::{collections::BTreeMap, string::String, vec::Vec};
use core::{cmp::Ordering, time::Duration};

use evolos_elements::names::{in_order, small};
use evolos_protocol::{ControlProblem, PlanState, Side, ThingId};
use evolos_setup::key_of;

use super::{kind::Kind, now::Fixed, sentence::Said};

/// What stands in a column. It means the same after every change of the net.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub(crate) enum Key {
    /// In minutes since midnight, and the days as in [`evolos_protocol::PlanStart::At`].
    Time(u16, u8),
    /// A single time: the day and the minute, as in [`evolos_protocol::PlanStart::Once`].
    Once(u32, u16),
    /// Whether the sun sets, the minutes after that, and the days, as in
    /// [`evolos_protocol::PlanStart::Sun`].
    Sun(bool, i16, u8),
    Contact(ThingId),
    Value(ThingId, Side, i32),
    /// The same without any limit.
    Measured(ThingId),
    /// The contacts of a group that EvolOS watches.
    Watch(u32),
    /// A draft has no start or no effect yet.
    NoStart,
    NoEffect,
    /// In small letters.
    Room(String),
    /// It happens in more than one room.
    Several,
    NoRoom,
    /// Nobody has chosen yet where it happens.
    Open,
    Output(ThingId),
    Group(u32),
    You,
}

impl Key {
    /// A number for an action.
    pub fn id(&self) -> u64 {
        key_of(self)
    }
}

/// How it goes. All times are on the steady clock of all cells.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(crate) enum State {
    #[default]
    Works,
    Plan(PlanState),
    /// It started, but this came in between.
    Failed(ControlProblem),
    NotReached {
        since: Duration,
    },
    /// Its device was removed, but something still needs it.
    Gone,
    /// The same is true for something in this group.
    Incomplete,
    /// A person has to do something about it.
    Wrong {
        should: String,
        is: String,
    },
    /// There is a value, but nobody knows how old it is.
    Unsure,
    /// A person wants to hear nothing about it.
    Quiet,
    /// It waits for its first good value.
    NotBegun,
}

/// How strongly something calls for a person.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord)]
pub(crate) enum Mood {
    Pale,
    #[default]
    Well,
    Red,
}

impl State {
    pub fn mood(&self) -> Mood {
        match self {
            State::Works
            | State::Plan(PlanState::Ready | PlanState::Running | PlanState::OnDevice) => {
                Mood::Well
            }
            State::Quiet
            | State::NotBegun
            | State::Plan(PlanState::Stopped | PlanState::NotTaken) => Mood::Pale,
            _ => Mood::Red,
        }
    }
}

/// Something in the left or the right column.
#[derive(Clone, Debug)]
pub(crate) struct End {
    pub key: Key,
    /// That of the key.
    pub id: u64,
    pub kind: Kind,
    pub name: String,
    /// Below the name, such as the days of a time.
    pub about: String,
    /// What the paths say about it, each once.
    pub words: Vec<String>,
    /// Its room, or that of its first path.
    pub place: usize,
    /// The worst one of its paths.
    pub state: State,
    pub paths: usize,
    /// When the sun does it today, in minutes since midnight.
    pub by_sun: Option<u16>,
}

#[derive(Clone, Debug)]
pub(crate) struct Place {
    pub key: Key,
    pub id: u64,
    pub name: String,
    pub is_red: bool,
    pub paths: usize,
    /// Whether each of its outputs is on, for the first ones.
    pub outputs: Vec<bool>,
    /// Something in the open net is here.
    pub has_things: bool,
}

/// The whole automation in words.
#[derive(Clone, Debug)]
pub(crate) enum Text {
    Plan(Said),
    Whole(String),
}

/// Where a path comes from. A plan and a group have their own numbers, and a sensor that of
/// this view.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Source {
    Plan(u32),
    Sensor(u32),
    Group(u32),
    /// What a person has not saved yet.
    Draft,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum At {
    Start,
    Effect,
}

#[derive(Clone, Debug)]
pub(crate) struct Path {
    pub source: Source,
    /// Places in the columns.
    pub start: usize,
    pub effect: usize,
    pub place: usize,
    /// All rooms that have something to do with it.
    pub rooms: Vec<usize>,
    pub state: State,
    /// On the lines to the place and away from it.
    pub words: [String; 2],
    pub text: Text,
}

impl Path {
    pub fn sentence(&self) -> String {
        match &self.text {
            Text::Plan(said) => said.text(),
            Text::Whole(text) => text.clone(),
        }
    }
}

/// A path before its ends have their places.
pub(super) struct NewPath {
    pub source: Source,
    pub start: End,
    pub effect: End,
    pub state: State,
    pub at: At,
    pub words: [String; 2],
    pub text: Text,
    /// The rooms of what starts it and of what happens.
    pub from: Vec<Option<String>>,
    pub to: Vec<Option<String>>,
}

#[derive(Clone, Debug, Default)]
pub(crate) struct Model {
    pub starts: Vec<End>,
    pub effects: Vec<End>,
    pub places: Vec<Place>,
    pub paths: Vec<Path>,
    /// Since when no device is reached. That is one cause, so the net says it once.
    pub away: Option<Duration>,
    /// How it is in the room that a person has chosen, and whether that is all well.
    pub room: Vec<(String, bool)>,
    /// The things of the open net, for the page that says how it is now.
    pub now: Vec<Fixed>,
    /// What is measured in each room, and whether that is well, for the same page.
    pub values: BTreeMap<usize, Vec<(String, bool)>>,
    known: [BTreeMap<Key, usize>; 2],
    rooms: BTreeMap<Key, usize>,
}

impl End {
    pub fn new(key: Key, kind: Kind, name: String) -> End {
        End {
            id: key.id(),
            key,
            kind,
            name,
            about: String::new(),
            words: Vec::new(),
            place: 0,
            state: State::Works,
            paths: 0,
            by_sun: None,
        }
    }

    /// The minute of the day and the days, if it comes again and again.
    fn time(&self) -> Option<(u16, u8)> {
        match self.key {
            Key::Time(minute, days) => Some((minute, days)),
            Key::Sun(_, _, days) => Some((self.by_sun.unwrap_or(u16::MAX), days)),
            _ => None,
        }
    }

    /// Clock times first. What comes only once stands above the others, which follow by the
    /// time of day. The most days come first.
    pub fn compare(&self, other: &End) -> Ordering {
        let kinds = self.kind.cmp(&other.kind);
        let is_once = |end: &End| matches!(end.key, Key::Once(..));
        let times = match (self.time(), other.time()) {
            (Some((one, days)), Some((two, others))) => {
                one.cmp(&two).then_with(|| others.cmp(&days))
            }
            (None, Some(_)) if is_once(self) => Ordering::Less,
            (Some(_), None) if is_once(other) => Ordering::Greater,
            _ if is_once(self) && is_once(other) => self.key.cmp(&other.key),
            _ => Ordering::Equal,
        };
        let names = || in_order(&self.name, &other.name);
        kinds
            .then(times)
            .then_with(names)
            .then_with(|| self.key.cmp(&other.key))
    }
}

fn room_key(room: Option<&str>) -> Key {
    match room {
        Some(room) => Key::Room(small(room).collect()),
        None => Key::NoRoom,
    }
}

impl Model {
    /// The rooms have to be there before the paths.
    pub fn with_rooms<'a>(rooms: impl IntoIterator<Item = &'a str>, others: [&str; 3]) -> Model {
        // Whichever is written first, it has one name.
        let mut names: BTreeMap<Key, &str> = BTreeMap::new();
        for room in rooms {
            let name = names.entry(room_key(Some(room))).or_insert(room);
            *name = room.min(name);
        }
        let mut names: Vec<(Key, &str)> = names.into_iter().collect();
        names.sort_by(|(_, one), (_, two)| in_order(one, two));
        names.extend(
            [Key::Several, Key::NoRoom, Key::Open]
                .into_iter()
                .zip(others),
        );
        let mut model = Model::default();
        for (key, name) in names {
            model.rooms.insert(key.clone(), model.places.len());
            model.places.push(Place {
                id: key.id(),
                key,
                name: name.into(),
                is_red: false,
                paths: 0,
                outputs: Vec::new(),
                has_things: false,
            });
        }
        model
    }

    pub fn place_of(&self, room: Option<&str>) -> usize {
        let place = self.rooms.get(&room_key(room));
        let place = place.or_else(|| self.rooms.get(&Key::NoRoom));
        place.copied().unwrap_or_default()
    }

    pub fn place(&self, key: &Key) -> Option<usize> {
        self.rooms.get(key).copied()
    }

    /// The same start is there once, however many paths begin there.
    fn end(&mut self, side: usize, end: End) -> usize {
        let column = if side == 0 {
            &mut self.starts
        } else {
            &mut self.effects
        };
        *self.known[side].entry(end.key.clone()).or_insert_with(|| {
            column.push(end);
            column.len() - 1
        })
    }

    /// Something that has no path yet, so that a person can begin with it.
    pub fn add_unused(&mut self, end: End) {
        self.end(usize::from(end.kind > Kind::Values), end);
    }

    pub fn add(&mut self, new: NewPath) {
        let places = |model: &Model, rooms: &[Option<String>]| {
            let rooms = rooms.iter().map(|room| model.place_of(room.as_deref()));
            let mut rooms: Vec<usize> = rooms.collect();
            rooms.sort_unstable();
            rooms.dedup();
            rooms
        };
        let no_room = self.place_of(None);
        let has_room = |rooms: &Vec<usize>| rooms.iter().any(|room| *room != no_room);
        let (from, to) = (places(self, &new.from), places(self, &new.to));
        // It happens where something changes. If nobody said where that is, the start tells.
        let first = if has_room(&to) { &to } else { &from };
        let place = match first[..] {
            // As long as nobody chose what it does, it has no place yet.
            [] if new.effect.key == Key::NoEffect => self.place(&Key::Open).unwrap_or(no_room),
            [] => no_room,
            [one] => one,
            _ => self.place(&Key::Several).unwrap_or(no_room),
        };
        let mut rooms: Vec<usize> = from.iter().chain(&to).copied().chain([place]).collect();
        rooms.sort_unstable();
        rooms.dedup();
        let (start, effect) = (self.end(0, new.start), self.end(1, new.effect));
        let is_red = new.state.mood() == Mood::Red;
        for (at, end, own, words) in [
            (At::Start, &mut self.starts[start], &from, &new.words[0]),
            (At::Effect, &mut self.effects[effect], &to, &new.words[1]),
        ] {
            if end.paths == 0 {
                end.place = own.first().copied().unwrap_or(place);
                end.state = State::Works;
            }
            end.paths += 1;
            if !words.is_empty() && !end.words.contains(words) {
                end.words.push(words.clone());
            }
            if is_red && at == new.at && end.state.mood() != Mood::Red {
                end.state = new.state.clone();
            }
        }
        self.places[place].paths += 1;
        self.places[place].is_red |= is_red;
        self.paths.push(Path {
            source: new.source,
            start,
            effect,
            place,
            rooms,
            state: new.state,
            words: new.words,
            text: new.text,
        });
    }

    /// No device is reached. The first time counts.
    pub fn add_away(&mut self, since: Duration) {
        self.away = Some(self.away.map_or(since, |first| first.min(since)));
    }

    pub fn path(&self, source: Source) -> Option<&Path> {
        self.paths.iter().find(|path| path.source == source)
    }

    /// The start or the effect with this number.
    pub fn find(&self, id: u64) -> Option<&End> {
        let mut all = self.starts.iter().chain(&self.effects);
        all.find(|end| end.id == id)
    }

    pub fn is_start(&self, id: u64) -> bool {
        self.starts.iter().any(|end| end.id == id)
    }

    pub fn is_on(&self, path: &Path, id: u64) -> bool {
        self.starts[path.start].id == id || self.effects[path.effect].id == id
    }
}
