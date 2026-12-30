//! Places the whole net: a box for each room, and in it the starts on the left, the
//! things in the middle and what follows on the right. It uses units of its own,
//! which are pixels only at the natural zoom.

use alloc::{collections::BTreeMap, vec::Vec};
use core::{cmp::Ordering, ops::Range};
use evolos_elements::{
    names::{in_order, same_letters},
    paint::Rect,
};

use super::model::{Net, Node, What};

pub(super) const SPOT: (i32, i32) = (280, 48);
/// Between two columns, with room for the word on a connection.
pub(super) const GAP: i32 = 140;
const BETWEEN: i32 = 14;
const PADDING: i32 = 20;
/// The name of the room above its things.
pub(super) const TITLE: i32 = 44;
/// So wide that a closed room has space for its name.
const LEAST: (i32, i32) = (320, 170);
const APART: i32 = 48;
/// A longer chain goes on in the last of these columns.
const MOST_STEPS: usize = 6;

/// A node at a place. A start or a person has one in each room that needs it, so
/// that a room can be read alone.
#[derive(Debug, PartialEq, Eq)]
pub(super) struct Spot {
    pub node: u32,
    pub room: u32,
    pub area: Rect,
}

#[derive(Debug, PartialEq, Eq)]
pub(super) struct Room {
    /// The thing that has the name of the room as it is written here.
    named_by: Option<u32>,
    pub area: Rect,
    pub spots: Range<usize>,
}

impl Room {
    /// `None` for what nobody gave a room.
    pub fn name<'a>(&self, net: &'a Net) -> Option<&'a str> {
        room_of(net.node(self.named_by?)?)
    }
}

/// A connection between two spots.
#[derive(Debug, PartialEq, Eq)]
pub(super) struct Wire {
    pub link: u32,
    pub from: usize,
    pub to: usize,
    /// All that lead to this spot do the same, so there is one word before it.
    pub has_word: bool,
    /// It is the one that says the word.
    pub says_it: bool,
}

#[derive(Debug, Default, PartialEq, Eq)]
pub(super) struct Whole {
    pub rooms: Vec<Room>,
    pub spots: Vec<Spot>,
    /// Those inside of rooms come first.
    pub wires: Vec<Wire>,
    pub size: (i32, i32),
}

fn room_of(node: &Node) -> Option<&str> {
    let room = node.room.as_deref();
    room.filter(|room| !room.trim().is_empty())
}

/// "Kitchen" and "kitchen" are the same. What has no room comes last.
fn compare_rooms(one: &Node, two: &Node) -> Ordering {
    match (room_of(one), room_of(two)) {
        (Some(one), Some(two)) => in_order(one, two).then_with(|| same_letters(one, two)),
        (one, two) => two.is_some().cmp(&one.is_some()),
    }
}

pub(super) fn arrange(net: &Net) -> Whole {
    let (named, room_of_thing) = rooms(net);
    let nodes = net.nodes();
    // What is in each room, and its connections.
    let mut inside: Vec<Vec<u32>> = named.iter().map(|_| Vec::new()).collect();
    let nowhere = named.len() - 1;
    let mut ends = Vec::new();
    for (node, room) in room_of_thing.iter().enumerate() {
        if let Some(room) = room {
            inside[*room].push(node as u32);
        }
    }
    for link in net.links() {
        let [from, to] = [link.from, link.to].map(|end| room_of_thing[end as usize]);
        let from_room = from.or(to).unwrap_or(nowhere);
        let to_room = to.or(from).unwrap_or(nowhere);
        inside[from_room].push(link.from);
        inside[to_room].push(link.to);
        ends.push((from_room, to_room));
    }
    for node in 0..nodes.len() as u32 {
        let is_alone = net.links_to(node).is_empty() && net.links_from(node).is_empty();
        if is_alone && !nodes[node as usize].what.is_thing() {
            inside[nowhere].push(node);
        }
    }
    let mut whole = Whole::default();
    let mut places = BTreeMap::new();
    for (room, mut members) in inside.into_iter().enumerate() {
        members.sort_unstable();
        members.dedup();
        if members.is_empty() {
            continue;
        }
        let start = whole.spots.len();
        let (areas, size) = arrange_room(net, &members);
        for (node, area) in areas {
            places.insert((room, node), whole.spots.len());
            whole.spots.push(Spot {
                node,
                room: whole.rooms.len() as u32,
                area,
            });
        }
        whole.rooms.push(Room {
            named_by: named[room],
            area: Rect::new(0, 0, size.0, size.1),
            spots: start..whole.spots.len(),
        });
    }
    shelve(&mut whole);
    let wires = net.links().iter().zip(ends).enumerate();
    whole.wires = wires
        .filter_map(|(number, (link, (from, to)))| {
            Some(Wire {
                link: number as u32,
                from: *places.get(&(from, link.from))?,
                to: *places.get(&(to, link.to))?,
                has_word: false,
                says_it: false,
            })
        })
        .collect();
    let is_between = |wire: &Wire| whole.spots[wire.from].room != whole.spots[wire.to].room;
    whole.wires.sort_by_key(is_between);
    give_words(net, &mut whole);
    whole
}

/// Which node names each room, and the room of each thing. The last room is for
/// what has none.
fn rooms(net: &Net) -> (Vec<Option<u32>>, Vec<Option<usize>>) {
    let nodes = net.nodes();
    let mut things: Vec<u32> = (0..nodes.len() as u32)
        .filter(|&node| nodes[node as usize].what.is_thing())
        .collect();
    let node = |number: u32| &nodes[number as usize];
    things.sort_by(|&one, &two| {
        let order = compare_rooms(node(one), node(two));
        // Whichever arrived first, a room has one name.
        order.then_with(|| node(one).room.cmp(&node(two).room))
    });
    let mut named: Vec<Option<u32>> = Vec::new();
    let mut of = alloc::vec![None; nodes.len()];
    for thing in things {
        if room_of(node(thing)).is_none() {
            break;
        }
        let last = named.last().copied().flatten();
        if last.is_none_or(|last| compare_rooms(node(last), node(thing)).is_ne()) {
            named.push(Some(thing));
        }
        of[thing as usize] = Some(named.len() - 1);
    }
    named.push(None);
    for (place, node) in nodes.iter().enumerate() {
        if node.what.is_thing() && of[place].is_none() {
            of[place] = Some(named.len() - 1);
        }
    }
    (named, of)
}

/// The areas inside a room, and its size.
fn arrange_room(net: &Net, members: &[u32]) -> (Vec<(u32, Rect)>, (i32, i32)) {
    let nodes = net.nodes();
    let what = |node: u32| &nodes[node as usize].what;
    let mut steps = steps(net, members);
    // A task or a person stands right behind the last thing that leads there, so that
    // no line passes below another thing.
    for &node in members {
        if let What::Task(_) | What::Person(_) = what(node) {
            let links = net.links_to(node).iter();
            let from = links.map(|&link| net.links()[link as usize].from);
            let last = from.filter_map(|from| steps.get(&from)).max();
            let step = last.map_or(0, |last| last + 1);
            steps.insert(node, step);
        }
    }
    let has_starts = members.iter().any(|&node| what(node).is_start());
    let most = steps.values().max().map_or(0, |step| step + 1);
    let mut columns: Vec<Vec<u32>> = alloc::vec![Vec::new(); most + 1];
    for &node in members {
        let step = steps.get(&node);
        let column = step.map_or(0, |step| step + usize::from(has_starts));
        columns[column].push(node);
    }
    columns.retain(|column| !column.is_empty());
    let most = columns.iter().map(Vec::len).max().unwrap_or(0) as i32;
    let rows = most * (SPOT.1 + BETWEEN) - BETWEEN;
    let wide = columns.len() as i32 * (SPOT.0 + GAP) - GAP;
    let size = (
        (wide + 2 * PADDING).max(LEAST.0),
        (rows + TITLE + PADDING).max(LEAST.1),
    );
    let left = (size.0 - wide) / 2;
    let mut areas = Vec::new();
    // The middle of what is placed already.
    let mut heights: BTreeMap<u32, i32> = BTreeMap::new();
    for (index, column) in columns.iter_mut().enumerate() {
        // Whatever is close to what leads to it, so the lines rarely cross.
        let mut order: Vec<(i32, u32)> = column
            .iter()
            .map(|&node| {
                let links = net.links_to(node).iter();
                let from = links.map(|&link| net.links()[link as usize].from);
                let (sum, count) = from
                    .filter_map(|from| heights.get(&from))
                    .fold((0, 0), |(sum, count), height| (sum + height, count + 1));
                (if count == 0 { i32::MAX } else { sum / count }, node)
            })
            .collect();
        order.sort_by(|one, two| one.0.cmp(&two.0).then_with(|| net.compare(one.1, two.1)));
        let own = order.len() as i32 * (SPOT.1 + BETWEEN) - BETWEEN;
        let mut y = TITLE + (size.1 - TITLE - PADDING - own) / 2;
        let x = left + index as i32 * (SPOT.0 + GAP);
        for (_, node) in order {
            areas.push((node, Rect::new(x, y, SPOT.0, SPOT.1)));
            heights.insert(node, y);
            y += SPOT.1 + BETWEEN;
        }
    }
    (areas, size)
}

/// How many steps each thing of a room is away from the first one that leads to it.
fn steps(net: &Net, members: &[u32]) -> BTreeMap<u32, usize> {
    let is_thing = |node: u32| net.nodes()[node as usize].what.is_thing();
    let is_inside = |node: u32| is_thing(node) && members.binary_search(&node).is_ok();
    let links = net.links();
    let mut things: Vec<u32> = members
        .iter()
        .copied()
        .filter(|&one| is_thing(one))
        .collect();
    things.sort_by(|&one, &two| net.compare(one, two));
    let is_first = |thing: u32| {
        let mut from = net
            .links_to(thing)
            .iter()
            .map(|&link| links[link as usize].from);
        !from.any(|from| from != thing && is_inside(from))
    };
    let mut steps = BTreeMap::new();
    let mut found: Vec<u32> = things
        .iter()
        .copied()
        .filter(|&one| is_first(one))
        .collect();
    steps.extend(found.iter().map(|&one| (one, 0)));
    let mut done = 0;
    // Things that only lead to each other have no first one.
    let mut rest = things.into_iter();
    loop {
        while let Some(&thing) = found.get(done) {
            done += 1;
            let next = (steps[&thing] + 1).min(MOST_STEPS - 1);
            for &link in net.links_from(thing) {
                let to = links[link as usize].to;
                if is_inside(to) && !steps.contains_key(&to) {
                    steps.insert(to, next);
                    found.push(to);
                }
            }
        }
        let Some(thing) = rest.find(|thing| !steps.contains_key(thing)) else {
            return steps;
        };
        steps.insert(thing, 0);
        found.push(thing);
    }
}

/// Puts the rooms next to each other in their order, about as wide as the part of a
/// screen that shows them.
fn shelve(whole: &mut Whole) {
    let wide = |room: &Room| i64::from(room.area.width + APART);
    let all: i64 = whole
        .rooms
        .iter()
        .map(|room| wide(room) * i64::from(room.area.height + APART))
        .sum();
    let widest = whole.rooms.iter().map(wide).max().unwrap_or(0);
    let limit = widest.max((all * 9 / 4).isqrt()) as i32;
    let (mut x, mut y, mut high) = (0, 0, 0);
    for room in &mut whole.rooms {
        if x > 0 && x + room.area.width > limit {
            (x, y, high) = (0, y + high + APART, 0);
        }
        (room.area.x, room.area.y) = (x, y);
        for spot in &mut whole.spots[room.spots.clone()] {
            spot.area.x += x;
            spot.area.y += y;
        }
        x += room.area.width + APART;
        high = high.max(room.area.height);
        whole.size.0 = whole.size.0.max(x - APART);
        whole.size.1 = y + high;
    }
}

/// A word has room only directly before the spot that a connection leads to. If
/// several with other words lead there, none has.
fn give_words(net: &Net, whole: &mut Whole) {
    let mut wires: BTreeMap<usize, Vec<usize>> = BTreeMap::new();
    for (index, wire) in whole.wires.iter().enumerate() {
        wires.entry(wire.to).or_default().push(index);
    }
    let does = |wire: usize| &net.links()[whole.wires[wire].link as usize].does;
    let is_right_of = |wire: usize| {
        let Wire { from, to, .. } = whole.wires[wire];
        let [from, to] = [from, to].map(|end| &whole.spots[end]);
        from.room == to.room && from.area.right() < to.area.x
    };
    let chosen: Vec<Vec<usize>> = wires
        .values()
        .filter(|all| {
            let is_alike = |&wire: &usize| does(wire) == does(all[0]) && is_right_of(wire);
            all.iter().all(is_alike)
        })
        .cloned()
        .collect();
    for all in chosen {
        whole.wires[all[0]].says_it = true;
        for wire in all {
            whole.wires[wire].has_word = true;
        }
    }
}
