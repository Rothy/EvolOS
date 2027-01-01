//! Draws the sentence, the rooms and their things.

use alloc::{string::String, vec::Vec};
use core::mem::take;
use evolos_elements::{
    content::Tone,
    flow::At,
    font::Face,
    layout::Size,
    paint::{Rect, Shape},
    scene::{Button, Look},
    style::{
        AMBER, BESIDE, BODY, BUTTON, EDGE, GROUND, LINE, LIVING, MUTED, NEAR, RADIUS, RAISED,
        RAISED_MORE, RED, STROKE, TEXT, WARM, WARM_GROUND,
    },
};

use super::{
    Dot, Here, Light, Room,
    arrange::{Arranged, Placed, Scale, Spot, TO_NAME, Wanted, arrange},
    words,
};
use crate::{
    net::{
        state::Step,
        words::{THINGS, TO_NET},
    },
    state::{Action, Automation},
    view::{STRIP, Scene, is_seen},
    words::explain,
};

/// The sentence has to be read from afar, so it is as large as fits on two lines.
const SAID: [Size; 4] = [Size(42, 50), Size(34, 42), Size(27, 35), Size(21, 29)];
const LINES: usize = 2;
/// From the left edge to the sentence.
const LEFT: i32 = 36;
const SMALL_LEFT: i32 = 16;
/// Below this width, there is no room for a margin.
const NARROW: i32 = 760;
/// The least height of the rooms. In a lower window, they scroll.
const LEAST: i32 = 200;
/// How far the light of a room shines, for its radius, in tenths.
const SHINE: i32 = 11;
/// What the light leaves of the ground.
const SHINE_COLOR: u32 = 0xC0 << 24 | WARM;

fn circle(at: (i32, i32), radius: i32) -> Rect {
    Rect::new(at.0 - radius, at.1 - radius, 2 * radius, 2 * radius)
}

fn ways() -> [Button<'static, Action>; 2] {
    [(Step::ToNet, TO_NET), (Step::Things, THINGS)]
        .map(|(step, label)| Button::new(Some(Action::Net(step)), label, Look::Quiet))
}

impl Automation {
    pub(in crate::net) fn draw_now(&mut self, scene: &mut Scene, whole: Rect) {
        let all = self.all_here();
        let rooms = self.rooms_now(&all);
        let left = if whole.width < NARROW {
            SMALL_LEFT
        } else {
            LEFT
        };
        let has_values = rooms.iter().any(|room| !room.values.is_empty());
        let said = self.say_now(&all, has_values);
        let ways = ways();
        let own: i32 = ways.iter().map(|one| scene.width_of(one)).sum::<i32>() + BESIDE;
        let place = At::new(whole.width - STRIP - own, (STRIP - BUTTON) / 2, own);
        // Beside the buttons if it is short, and else below them.
        let mut y = place.y;
        let beside = place.x - left - 2 * BESIDE;
        let (size, lines) = match fitting(scene, &said, beside, 1) {
            Some(found) if found.0.0 >= SAID[1].0 => found,
            _ => {
                y += BUTTON + NEAR;
                let width = whole.width - 2 * left;
                fitting(scene, &said, width, LINES).unwrap_or_else(|| {
                    let size = SAID[SAID.len() - 1];
                    let style = size.style(Face::Bold);
                    (size, scene.fonts.lines(style, &said, width as f32, 6))
                })
            }
        };
        for line in lines {
            scene.text((left, y), size, Face::Bold, TEXT, &line);
            y += size.1;
        }
        let about = At::new(left, y + NEAR, whole.width - 2 * left);
        y += NEAR + self.draw_about(scene, about, rooms.len()) + BESIDE;
        let at = At::new(left, y, whole.width - 2 * left);
        y += match self.draw_notice(scene, at) {
            0 => 0,
            height => height + BESIDE,
        };
        y += match draw_problem(scene, At { y, ..at }, &all) {
            0 => 0,
            height => height + BESIDE,
        };
        drop(all);
        let area = Rect::new(0, y, whole.width, (whole.height - y).max(LEAST));
        let mut scroll = take(&mut self.net.now);
        let room = (area.width, area.height);
        let sizes = rooms.iter().map(|one| (one.dots.len(), one.values.len()));
        let sizes: Vec<(usize, usize)> = sizes.collect();
        let arranged = arrange(room, &sizes, |scale| wanted(scene, &rooms, scale));
        scroll.fit(arranged.height, area);
        let around = scene.clip;
        scene.clip = area.intersection(around);
        draw_rooms(scene, &rooms, &arranged, (area.x, area.y - scroll.top));
        scene.thumb(&scroll);
        scene.clip = around;
        self.net.now = scroll;
        // The keyboard comes to them after the things.
        scene.buttons(place, &ways);
    }

    /// Which net it is, and what a person can do here.
    fn draw_about(&self, scene: &mut Scene, at: At, rooms: usize) -> i32 {
        if self.nets.len() > 1 {
            return self.draw_nets(scene, at);
        }
        let hint = match (self.room_in_sight(), rooms) {
            (Some(_), _) => words::HINT_IN_ROOM,
            (_, 0) => return 0,
            (_, 1) => words::HINT_ALONE,
            _ => words::HINT,
        };
        scene.paragraph((at.x, at.y), BODY, Face::Regular, MUTED, hint, at.width)
    }
}

/// The largest size in which a sentence needs at most so many lines.
fn fitting(scene: &mut Scene, text: &str, width: i32, most: usize) -> Option<(Size, Vec<String>)> {
    SAID.into_iter().find_map(|size| {
        let style = size.style(Face::Bold);
        let lines = scene
            .fonts
            .lines(style, text, width.max(1) as f32, most + 1);
        (lines.len() <= most).then_some((size, lines))
    })
}

/// Why the last click did nothing.
fn draw_problem(scene: &mut Scene, at: At, all: &[Here]) -> i32 {
    let mut problems = all
        .iter()
        .filter_map(|one| Some((one.one, one.one.problem?)));
    match problems.next() {
        Some((one, problem)) => scene.alert(at, Tone::Warning, one.name(), explain(problem)),
        None => 0,
    }
}

fn width_of(scene: &mut Scene, size: Size, face: Face, text: &str) -> i32 {
    scene.fonts.width(size.style(face), text) as i32 + 1
}

/// How wide all names are at this scale.
fn wanted(scene: &mut Scene, rooms: &[Room], scale: &Scale) -> Vec<Wanted> {
    // The longest state, so that nothing moves when it changes.
    let state = width_of(scene, scale.state, Face::Regular, words::LONGEST);
    let mut all = Vec::with_capacity(rooms.len());
    for room in rooms {
        let names = room.dots.iter();
        let names = names.map(|dot| width_of(scene, scale.thing, Face::Bold, &dot.name).max(state));
        all.push(Wanted {
            names: names.collect(),
            title: width_of(scene, scale.room, Face::Bold, &room.name),
            ..Wanted::default()
        });
    }
    all
}

fn draw_rooms(scene: &mut Scene, rooms: &[Room], arranged: &Arranged, (x, y): (i32, i32)) {
    let moved = |at: (i32, i32)| (x + at.0, y + at.1);
    // The light lies below everything, also below the names of another room.
    for (room, placed) in rooms.iter().zip(&arranged.rooms) {
        if room.is_lit {
            let radius = placed.radius;
            scene.draw(Shape::Shadow {
                rect: circle(moved(placed.at), radius),
                radius,
                blur: radius * SHINE / 10,
                color: SHINE_COLOR,
            });
        }
    }
    for (room, placed) in rooms.iter().zip(&arranged.rooms) {
        draw_room(scene, room, placed, arranged.scale, moved(placed.at));
        for (dot, spot) in room.dots.iter().zip(&placed.spots) {
            let spot = Spot {
                at: moved(spot.at),
                ..*spot
            };
            draw_dot(
                scene,
                dot,
                &spot,
                (moved(placed.at), placed.radius),
                arranged.scale,
            );
        }
    }
}

fn draw_room(scene: &mut Scene, room: &Room, placed: &Placed, scale: &Scale, at: (i32, i32)) {
    let radius = placed.radius;
    let area = circle(at, radius);
    let is_hovered = scene.active(area, radius, Action::Net(Step::Node(room.id)));
    let edge = match (room.is_red, room.is_lit, is_hovered) {
        (true, ..) => RED,
        (_, true, _) => WARM,
        (_, _, true) => EDGE,
        _ => LINE,
    };
    let ground = match (room.is_lit, is_hovered) {
        (true, _) => WARM_GROUND,
        (_, true) => RAISED_MORE,
        _ => RAISED,
    };
    scene.fill(area, radius, ground);
    let width = if is_hovered { STROKE + 1 } else { STROKE };
    scene.outline(area, radius, edge, width);
    let mut y = at.1 - (scale.room.1 + room.values.len() as i32 * scale.value.1) / 2;
    let most = 2 * radius - 2 * NEAR;
    let mut write = |size: Size, face, color, text: &str| {
        let text = scene.shortened(size, face, text, most);
        let own = width_of(scene, size, face, &text);
        scene.text((at.0 - own / 2, y), size, face, color, &text);
        y += size.1;
    };
    write(scale.room, Face::Bold, TEXT, &room.name);
    for (value, is_well) in &room.values {
        let color = if *is_well { MUTED } else { RED };
        write(scale.value, Face::Regular, color, value);
    }
}

fn draw_dot(
    scene: &mut Scene,
    dot: &Dot,
    spot: &Spot,
    (middle, radius): ((i32, i32), i32),
    scale: &Scale,
) {
    let (x, y) = spot.at;
    let most = spot.width.max(1);
    let height = scale.thing.1 + scale.state.1;
    let own = circle(spot.at, scale.dot);
    let row = own.union(Rect::new(x, y - height / 2, 1, height));
    if !is_seen(scene, row) {
        // The keyboard also reaches what is scrolled away.
        if let Some(action) = dot.action.filter(|_| !dot.is_more) {
            scene.active(row, RADIUS, action);
        }
        return;
    }
    let name = scene.shortened(scale.thing, Face::Bold, &dot.name, most);
    let state = scene.shortened(scale.state, Face::Regular, dot.state, most);
    let name_width = width_of(scene, scale.thing, Face::Bold, &name);
    let state_width = width_of(scene, scale.state, Face::Regular, &state);
    let wide = name_width.max(state_width);
    let to_name = scale.dot + TO_NAME;
    let left = if spot.is_left {
        x - to_name - wide
    } else {
        x + to_name
    };
    let label = Rect::new(left, y - height / 2, wide, height);
    let whole = own.union(label).grown(3);
    let color = match dot.light {
        Light::Off => EDGE,
        Light::Lamp => WARM,
        Light::On => LIVING,
        Light::Red => RED,
    };
    draw_way(
        scene,
        middle,
        spot.at,
        (radius, scale.dot),
        match dot.light {
            Light::Off => LINE,
            _ => color,
        },
    );
    let is_hovered = match dot.action {
        Some(action) if dot.is_more => {
            scene.hit(whole, action);
            scene.hover == Some(action)
        }
        Some(action) => scene.active(whole, RADIUS, action),
        None => false,
    };
    if is_hovered {
        scene.fill(whole, RADIUS, RAISED_MORE);
    }
    if dot.light == Light::Off {
        scene.fill(own, scale.dot, GROUND);
        // What cannot be switched looks quieter.
        let edge = if dot.action.is_some() { EDGE } else { LINE };
        scene.outline(own, scale.dot, edge, STROKE);
    } else {
        scene.fill(own, scale.dot, color);
    }
    let start = |width: i32| {
        if spot.is_left {
            left + wide - width
        } else {
            left
        }
    };
    scene.text(
        (start(name_width), label.y),
        scale.thing,
        Face::Bold,
        TEXT,
        &name,
    );
    let color = match (dot.light, dot.is_wrong) {
        (Light::Red, _) => RED,
        (_, true) => AMBER,
        _ => MUTED,
    };
    scene.text(
        (start(state_width), label.y + scale.thing.1),
        scale.state,
        Face::Regular,
        color,
        &state,
    );
}

/// A line from the edge of a room to the edge of a thing.
fn draw_way(
    scene: &mut Scene,
    from: (i32, i32),
    to: (i32, i32),
    (near, far): (i32, i32),
    color: u32,
) {
    let (across, down) = (to.0 - from.0, to.1 - from.1);
    let long = (across * across + down * down).isqrt().max(1);
    let at = |way: i32| (from.0 + across * way / long, from.1 + down * way / long);
    if long > near + far {
        scene.line(at(near), at(long - far), STROKE, color);
    }
}
