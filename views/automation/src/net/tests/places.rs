//! Nothing overlaps, everything keeps its place, and it is fast enough.

use std::time::Instant;

use evolos_elements::paint::Rect;

use super::*;
use crate::net::{
    camera::{Camera, NATURAL},
    columns::{Columns, Frame, LEAST, arrange as beside},
    whole::{Whole, arrange},
};

const SIZES: [usize; 3] = [50, 300, 1000];

fn overlap(areas: &[Rect]) -> Option<(Rect, Rect)> {
    let mut sorted = areas.to_vec();
    sorted.sort_by_key(|area| area.y);
    for (index, one) in sorted.iter().enumerate() {
        for two in &sorted[index + 1..] {
            if two.y >= one.bottom() {
                break;
            }
            if !one.intersection(*two).is_empty() {
                return Some((*one, *two));
            }
        }
    }
    None
}

fn is_inside(outer: Rect, inner: Rect) -> bool {
    outer.intersection(inner) == inner
}

fn frame(width: i32) -> Frame {
    Frame {
        x: 20,
        y: 80,
        width,
        shown: Rect::new(0, 60, width + 40, 500),
    }
}

fn all_areas(columns: &Columns) -> Vec<Rect> {
    let sides = columns.left.iter().chain(&columns.right);
    let areas = sides.flat_map(|one| one.words.iter().chain([&one.area]));
    areas.copied().chain([columns.middle]).collect()
}

#[test]
fn nothing_overlaps_in_the_whole_net() {
    for count in SIZES {
        let net = example::many(count);
        let begin = Instant::now();
        let whole = arrange(&net);
        let took = begin.elapsed();
        println!("{count} things: {took:?} to place them");
        assert!(took.as_millis() < 500, "{count} things took {took:?}");
        let rooms: Vec<Rect> = whole.rooms.iter().map(|room| room.area).collect();
        assert_eq!(overlap(&rooms), None);
        let spots: Vec<Rect> = whole.spots.iter().map(|spot| spot.area).collect();
        assert_eq!(overlap(&spots), None);
        let (width, height) = whole.size;
        let all = Rect::new(0, 0, width, height);
        assert!(rooms.iter().all(|&room| is_inside(all, room)));
        for room in &whole.rooms {
            for spot in &whole.spots[room.spots.clone()] {
                assert!(is_inside(room.area, spot.area));
            }
        }
        let things = net.nodes().iter().filter(|node| node.what.is_thing());
        assert_eq!(things.count(), count);
        assert_eq!(whole.wires.len(), net.links().len());
        assert_eq!(whole.rooms.len(), count.div_ceil(8));
    }
}

#[test]
fn nothing_overlaps_beside_one_node() {
    for count in SIZES {
        let mut net = Net::default();
        let start = net.add(at(6, Days::ALL));
        let hub = net.add(Node::new(What::Thing(0), "Hub"));
        for number in 1..=count as u32 {
            let one = net.add(Node::new(What::Thing(number), "Lamp"));
            net.link(Link::new(start, Does::TurnsOn, one));
            net.link(Link::new(one, Does::Starts, hub));
            net.link(Link::new(hub, Does::TurnsOff, one));
            if number % 3 == 0 {
                net.link(Link::new(hub, Does::Tells, one));
                net.link(Link::new(hub, Does::Opens, one));
            }
        }
        for selected in [start, hub] {
            for width in [LEAST, 1326, 1880] {
                let begin = Instant::now();
                let columns = beside(&net, selected, frame(width));
                let took = begin.elapsed();
                assert!(took.as_millis() < 200, "{count} neighbors took {took:?}");
                let areas = all_areas(&columns);
                assert_eq!(overlap(&areas), None, "{count} at {width}");
                let bottom = 80 + columns.height;
                for area in areas {
                    assert!(area.x >= 20 && area.right() <= 20 + width);
                    assert!(area.y >= 80 && area.bottom() <= bottom);
                }
            }
        }
    }
}

#[test]
fn a_state_moves_nothing() {
    let calm = example::many(300);
    let mut net = Net::default();
    for node in calm.nodes() {
        net.add(Node {
            state: State::Gone,
            value: "On".into(),
            ..node.clone()
        });
    }
    calm.links().iter().cloned().for_each(|link| net.link(link));
    (net.sunrise, net.sunset) = (calm.sunrise, calm.sunset);
    assert_eq!(arrange(&net), arrange(&calm));
    assert!(net.is_built_like(&calm));
}

#[test]
fn rooms_with_the_same_name_are_one() {
    let mut net = Net::default();
    for (number, room) in [(1, "kitchen"), (2, "Kitchen"), (3, " "), (4, "Attic")] {
        let node = Node::new(What::Thing(number), "Lamp");
        let room = Some(room.to_string());
        net.add(Node { room, ..node });
    }
    let whole = arrange(&net);
    let names: Vec<_> = whole.rooms.iter().map(|room| room.name(&net)).collect();
    assert_eq!(names, [Some("Attic"), Some("Kitchen"), None]);
    assert_eq!(arrange(&Net::default()), Whole::default());
}

#[test]
fn a_ring_of_things_has_an_end() {
    let mut net = Net::default();
    let ring: Vec<u32> = (0..40)
        .map(|number| net.add(Node::new(What::Thing(number), "Lamp")))
        .collect();
    for (index, &one) in ring.iter().enumerate() {
        let next = ring[(index + 1) % ring.len()];
        net.link(Link::new(one, Does::TurnsOn, next));
    }
    let whole = arrange(&net);
    let spots: Vec<Rect> = whole.spots.iter().map(|spot| spot.area).collect();
    assert_eq!((spots.len(), overlap(&spots)), (40, None));
}

#[test]
fn nobody_can_lose_the_picture() {
    let area = Rect::new(0, 100, 1000, 500);
    let world = (4000, 3000);
    let mut camera = Camera::default();
    camera.settle(world, area);
    let all = |camera: &Camera| camera.place(Rect::new(0, 0, 4000, 3000));
    assert!(is_inside(area, all(&camera)) && !camera.can_go_farther());
    // What is below the pointer stays there.
    let place = (400, 300);
    let below = |camera: &Camera| {
        let (x, y) = camera.point((0, 0));
        (
            (400 - x) * NATURAL / camera.zoom,
            (300 - y) * NATURAL / camera.zoom,
        )
    };
    camera.closer(4, place);
    let before = below(&camera);
    camera.closer(3, place);
    let after = below(&camera);
    assert!((before.0 - after.0).abs() < 12 && (before.1 - after.1).abs() < 12);
    for (right, down) in [(90_000, 0), (-90_000, 0), (0, 90_000), (0, -90_000)] {
        camera.drag(right, down);
        let visible = all(&camera).intersection(area);
        assert!(visible.width > 900 && visible.height > 400, "{visible:?}");
    }
    camera.closer(1000, place);
    assert!(!camera.can_come_closer());
    camera.closer(i32::MIN, place);
    camera.closer(-20, place);
    assert!(!camera.can_go_farther() && !camera.is_moved());
    // A small net is not blown up, and stays in the middle.
    camera.settle((200, 100), area);
    assert_eq!(camera.zoom, NATURAL);
    assert_eq!(camera.point((100, 50)), (500, 350));
    let far = Rect::new(150, 50, 40, 40);
    camera.settle(world, area);
    camera.go_to(far, 550);
    assert!(is_inside(area, camera.place(far)));
}

#[test]
fn every_size_of_the_window_works() {
    let (net, pump) = example::garden();
    for selected in [None, Some(pump)] {
        let mut view = showing(net.clone());
        if let Some(selected) = selected {
            view.act(Action::Net(Step::Select(selected)));
        }
        for size in [
            (1, 1),
            (120, 90),
            (320, 200),
            (400, 700),
            (979, 500),
            (980, 439),
        ] {
            texts(&mut view, size);
        }
        for size in [(980, 440), (1366, 768), (3840, 2160)] {
            texts(&mut view, size);
        }
        // The list has everything that the picture has.
        for text in ["Pump", "Garden"] {
            let narrow = texts(&mut view, (400, 3000)).join(" ");
            assert!(selected.is_some() || narrow.contains(text), "{narrow}");
        }
    }
    let mut view = showing(net);
    view.act(Action::Net(Step::Select(pump)));
    let narrow = texts(&mut view, (400, 3000)).join(" ");
    let words = [
        "What starts it",
        "06:30",
        "Mon to Fri",
        "turns on",
        "for 10 min",
        "Pump",
        "What follows",
        "opens",
        "Valve",
        "Not reached since 14:05",
    ];
    let mut rest = narrow.as_str();
    for word in words {
        let place = rest
            .find(word)
            .unwrap_or_else(|| panic!("{word}: {narrow}"));
        rest = &rest[place..];
    }
}
