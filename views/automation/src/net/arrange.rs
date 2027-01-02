//! Says where everything in the net stands: three columns with what starts something, where
//! it is, and what happens then. What is too much for a column stands there as one with a
//! count.

use alloc::{collections::BTreeMap, vec::Vec};
use evolos_elements::{
    flow::Scroll,
    paint::Rect,
    style::{BUTTON, NEAR},
};
use evolos_setup::key_of;

use super::{
    kind::Kind,
    model::{End, Key, Model, Mood, Path, Source},
    state::{COLUMNS, NetView},
};

/// More than this in a column is too much to look at.
const MANY: usize = 12;
/// Between two names in a column: the most, from where there is room for a second line, and
/// the least before it scrolls.
const GAP: i32 = 64;
pub(super) const TWO_LINES: i32 = 42;
const LEAST: i32 = 22;
const TIGHT: i32 = 26;
/// Below a room is its name.
pub(super) const NAME: i32 = 24;
/// The sizes of a room, and that of many, which scroll.
const ROOMS: (i32, i32) = (14, 34);
const MANY_ROOMS: i32 = 24;
/// From one room to the next one, more than its radius, and the most.
const APART: i32 = 13;
const FAR_APART: i32 = 92;
/// The longest name of a room.
const LONG: i32 = 180;
/// For the button that shows more rooms.
const BELOW: i32 = BUTTON + 2 * NEAR;
const ONE_ROOM: i32 = 118;
/// The middle of each column, in thousandths of the width.
const MIDDLES: [i32; COLUMNS] = [235, 500, 765];

/// The numbers are places in the model.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum What {
    Start(usize),
    Effect(usize),
    Place(usize),
    Starts(Kind),
    Effects(Kind),
    /// What starts something in one room.
    StartRoom(usize),
    EffectRoom(usize),
    MoreRooms,
}

#[derive(Clone, Debug)]
pub(super) struct Spot {
    pub what: What,
    pub id: u64,
    pub at: (i32, i32),
    pub radius: i32,
    /// To the next one below it.
    pub gap: i32,
    /// The most room for the name of a room.
    pub name: i32,
    /// How many stand here as one.
    pub count: usize,
    pub is_red: bool,
}

/// A line between two spots, for all automations that go this way.
#[derive(Clone, Debug)]
pub(super) struct Wire {
    pub from: usize,
    pub to: usize,
    pub paths: Vec<usize>,
}

#[derive(Clone, Debug, Default)]
pub(super) struct Arranged {
    pub spots: Vec<Spot>,
    pub wires: Vec<Wire>,
    pub columns: [Rect; COLUMNS],
    pub heights: [i32; COLUMNS],
}

fn id_of(what: What, model: &Model) -> u64 {
    let place = |place: usize| model.places.get(place).map(|place| &place.key);
    match what {
        What::Start(end) => model.starts[end].id,
        What::Effect(end) => model.effects[end].id,
        What::Place(place) => model.places[place].id,
        What::Starts(kind) => key_of(&("starts", kind)),
        What::Effects(kind) => key_of(&("effects", kind)),
        What::StartRoom(room) => key_of(&("starts", place(room))),
        What::EffectRoom(room) => key_of(&("effects", place(room))),
        What::MoreRooms => key_of(&"more rooms"),
    }
}

impl NetView {
    fn chosen(&self) -> Option<usize> {
        self.model.place(self.place.as_ref()?)
    }

    /// Whether the filters let it through. What a person makes now always counts.
    pub(super) fn shows(&self, path: &Path) -> bool {
        let model = &self.model;
        let is_start = |kind| model.starts[path.start].kind == kind;
        let is_effect = |kind| model.effects[path.effect].kind == kind;
        path.source == Source::Draft
            || self.starts.is_none_or(is_start)
                && self.effects.is_none_or(is_effect)
                && self.chosen().is_none_or(|room| path.rooms.contains(&room))
    }

    /// The automations that a person means now, as places in the model.
    pub(super) fn meant(&self) -> Vec<usize> {
        let paths = &self.model.paths;
        let place = |source| paths.iter().position(|path| path.source == source);
        if let Some(draft) = self.draft.as_ref().and_then(|_| place(Source::Draft)) {
            return Vec::from([draft]);
        }
        if let Some(path) = self.source.and_then(place) {
            return Vec::from([path]);
        }
        let Some(id) = self.selected else {
            return Vec::new();
        };
        let all = paths.iter().enumerate();
        let all = all.filter(|(_, path)| self.model.is_on(path, id) && self.shows(path));
        all.map(|(place, _)| place).collect()
    }

    /// What stands for several, with this number.
    pub(super) fn bundle(&self, id: u64) -> Option<What> {
        const KINDS: [Kind; 9] = [
            Kind::Times,
            Kind::Contacts,
            Kind::Values,
            Kind::Light,
            Kind::Heat,
            Kind::Blinds,
            Kind::Water,
            Kind::Other,
            Kind::You,
        ];
        let kinds = KINDS.into_iter();
        let kinds = kinds.flat_map(|kind| [What::Starts(kind), What::Effects(kind)]);
        let rooms = 0..self.model.places.len();
        let rooms = rooms.flat_map(|room| [What::StartRoom(room), What::EffectRoom(room)]);
        kinds
            .chain(rooms)
            .find(|&what| id_of(what, &self.model) == id)
    }

    pub(super) fn arrange(&self, area: Rect) -> Arranged {
        let mut all = Arranged::default();
        let shares = [(0, 380), (380, 620), (620, 1000)];
        for (column, (left, right)) in all.columns.iter_mut().zip(shares) {
            let (left, right) = (area.width * left / 1000, area.width * right / 1000);
            *column = Rect::new(area.x + left, area.y, right - left, area.height);
        }
        let shown: Vec<usize> = (0..self.model.paths.len())
            .filter(|&path| self.shows(&self.model.paths[path]))
            .collect();
        let starts = self.add_ends(&mut all, area, &shown, 0);
        let places = self.add_places(&mut all, area, &shown);
        let effects = self.add_ends(&mut all, area, &shown, 2);
        let mut wires: BTreeMap<(usize, usize), Vec<usize>> = BTreeMap::new();
        for &number in &shown {
            let path = &self.model.paths[number];
            let place = self.chosen().unwrap_or(path.place);
            let ends = (
                starts.get(&path.start),
                places.get(&place),
                effects.get(&path.effect),
            );
            let (Some(&start), Some(&place), Some(&effect)) = ends else {
                continue;
            };
            wires.entry((start, place)).or_default().push(number);
            wires.entry((place, effect)).or_default().push(number);
        }
        let wires = wires.into_iter();
        let wires = wires.map(|((from, to), paths)| Wire { from, to, paths });
        all.wires = wires.collect();
        all
    }

    /// One of the outer columns. Returns the spot for each start or effect.
    fn add_ends(
        &self,
        all: &mut Arranged,
        area: Rect,
        shown: &[usize],
        column: usize,
    ) -> BTreeMap<usize, usize> {
        let model = &self.model;
        let is_left = column == 0;
        let (ends, filter, other) = if is_left {
            (&model.starts, self.starts, self.effects)
        } else {
            (&model.effects, self.effects, self.starts)
        };
        let end_of = |path: &Path| if is_left { path.start } else { path.effect };
        let mut used: Vec<usize> = shown
            .iter()
            .map(|&path| end_of(&model.paths[path]))
            .collect();
        // What has no automation yet is there to begin with it.
        if other.is_none() && self.place.is_some() {
            let unused = ends.iter().enumerate().filter(|(_, end)| {
                end.paths == 0 && filter.is_none_or(|filter| end.kind == filter)
            });
            used.extend(unused.map(|(place, _)| place));
        }
        used.sort_unstable();
        used.dedup();
        used.sort_by(|&one, &two| {
            let (one, two) = (&ends[one], &ends[two]);
            let place = |end: &End| (end.kind, end.kind != Kind::Times, end.place);
            let is_time = one.kind == Kind::Times && two.kind == Kind::Times;
            let places = if is_time {
                core::cmp::Ordering::Equal
            } else {
                place(one).cmp(&place(two))
            };
            places.then_with(|| one.compare(two))
        });
        // What a person makes or has just saved stands on its own.
        let own: Vec<usize> = match (self.selected, &self.meant()[..]) {
            (None, &[path]) => Vec::from([end_of(&model.paths[path])]),
            _ if self.draft.is_some() => {
                let drafts = model
                    .paths
                    .iter()
                    .filter(|path| path.source == Source::Draft);
                drafts.map(end_of).collect()
            }
            _ => Vec::new(),
        };
        let count = |key: fn(&End) -> usize| {
            let mut keys: Vec<usize> = used.iter().map(|&end| key(&ends[end])).collect();
            keys.sort_unstable();
            keys.dedup();
            keys.len()
        };
        let is_many = used.len() > MANY;
        let by_kind = is_many && filter.is_none() && count(|end| end.kind as usize) > 1;
        let by_room = is_many && !by_kind && self.place.is_none() && count(|end| end.place) > 1;
        let what_of = |end: usize| {
            let one = &ends[end];
            match (by_kind, by_room, is_left) {
                _ if own.contains(&end) => {
                    if is_left {
                        What::Start(end)
                    } else {
                        What::Effect(end)
                    }
                }
                (true, _, true) => What::Starts(one.kind),
                (true, _, false) => What::Effects(one.kind),
                (_, true, true) => What::StartRoom(one.place),
                (_, true, false) => What::EffectRoom(one.place),
                (_, _, true) => What::Start(end),
                _ => What::Effect(end),
            }
        };
        let mut spots: Vec<Spot> = Vec::new();
        let mut places = BTreeMap::new();
        let first = all.spots.len();
        for &end in &used {
            let what = what_of(end);
            let known = spots.iter().rposition(|spot| spot.what == what);
            let place = known.unwrap_or_else(|| {
                spots.push(Spot {
                    what,
                    id: id_of(what, model),
                    at: (0, 0),
                    radius: 0,
                    gap: 0,
                    name: 0,
                    count: 0,
                    is_red: false,
                });
                spots.len() - 1
            });
            spots[place].count += 1;
            spots[place].is_red |= ends[end].state.mood() == Mood::Red;
            places.insert(end, first + place);
        }
        let gap = (area.height / (spots.len() as i32).max(1)).min(GAP);
        let gap = if gap < LEAST { TIGHT } else { gap };
        let height = gap * spots.len() as i32;
        let top = start_of(area, height, &self.columns[column]);
        let x = area.x + area.width * MIDDLES[column] / 1000;
        for (place, spot) in (0..).zip(&mut spots) {
            spot.at = (x, top + gap * place + gap / 2);
            spot.gap = gap;
            spot.radius = match spot.what {
                What::Start(_) | What::Effect(_) if gap < TWO_LINES => 6,
                What::Start(_) | What::Effect(_) => 9,
                _ => (gap / 2 - 2).clamp(9, 17),
            };
        }
        all.heights[column] = height;
        all.spots.extend(spots);
        places
    }

    fn add_places(
        &self,
        all: &mut Arranged,
        area: Rect,
        shown: &[usize],
    ) -> BTreeMap<usize, usize> {
        let model = &self.model;
        let middle = area.x + area.width * MIDDLES[1] / 1000;
        let mut spots = Vec::new();
        let mut add = |place: usize, at, radius, name| {
            spots.push(Spot {
                what: What::Place(place),
                id: model.places[place].id,
                at,
                radius,
                gap: 0,
                name,
                count: 1,
                is_red: model.places[place].is_red,
            });
        };
        if let Some(place) = self.chosen() {
            let radius = ONE_ROOM.min(area.height * 27 / 100).max(ROOMS.0);
            add(place, (middle, area.y + area.height / 2), radius, LONG);
            all.heights[1] = area.height;
        } else {
            let mut used: Vec<usize> = shown.iter().map(|&path| model.paths[path].place).collect();
            used.sort_unstable();
            used.dedup();
            let is_there = |place: &usize| {
                let one = &model.places[*place];
                let is_room = matches!(one.key, Key::Room(_));
                used.binary_search(place).is_ok() || is_room || one.has_things
            };
            let mut places: Vec<usize> = (0..model.places.len()).filter(is_there).collect();
            let mut more = 0;
            if places.len() > MANY && !self.all_rooms && !used.is_empty() {
                more = places.len() - used.len();
                places = used;
            }
            let below = if more > 0 { BELOW } else { 0 };
            let (radius, step) = sizes(area.height - below, places.len() as i32);
            let height = height_of(radius, step, places.len() as i32) + below;
            let top = start_of(area, height, &self.columns[1]);
            all.heights[1] = height;
            // They stand to the left and to the right in turn, so that lines and names have
            // more room.
            let aside = if places.len() > 1 {
                (area.width * 68 / 1000).min(96)
            } else {
                0
            };
            let name = LONG.min(2 * (2 * aside - radius) - NEAR).max(4 * radius);
            for (place, &room) in (0..).zip(&places) {
                let x = middle + if place % 2 == 0 { -aside } else { aside };
                add(
                    room,
                    (x, top + NEAR / 2 + radius + step * place),
                    radius,
                    name,
                );
            }
            if more > 0 {
                spots.push(Spot {
                    what: What::MoreRooms,
                    id: id_of(What::MoreRooms, model),
                    at: (middle, top + height - BELOW / 2),
                    radius: 0,
                    gap: BELOW,
                    name: 0,
                    count: more,
                    is_red: false,
                });
            }
        }
        let first = all.spots.len();
        let places = (0..).zip(&spots).filter_map(|(spot, one)| match one.what {
            What::Place(place) => Some((place, first + spot)),
            _ => None,
        });
        let places = places.collect();
        all.spots.extend(spots);
        places
    }
}

/// The radius of so many rooms, and how far it is from one to the next.
fn sizes(height: i32, count: i32) -> (i32, i32) {
    let between = (count - 1).max(1);
    let step = |radius: i32| (height - height_of(radius, 0, count)) / between;
    let mut fitting = (ROOMS.0..=ROOMS.1).rev();
    match fitting.find(|&radius| step(radius) >= radius + APART) {
        Some(radius) => (radius, step(radius).min(FAR_APART)),
        None => (MANY_ROOMS, MANY_ROOMS + APART),
    }
}

/// With a little room above the first one and below the last name.
fn height_of(radius: i32, step: i32, count: i32) -> i32 {
    2 * radius + NAME + NEAR + step * (count - 1).max(0)
}

/// In the middle if it fits, and otherwise as far down as it is scrolled.
fn start_of(area: Rect, height: i32, scroll: &Scroll) -> i32 {
    let more = height - area.height;
    if more > 0 {
        area.y - scroll.top.min(more)
    } else {
        area.y - more / 2
    }
}
