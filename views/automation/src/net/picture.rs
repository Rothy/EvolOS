//! Draws the net: the lines, then what stands at their ends, then the words on the lines
//! that a person means now.

use alloc::{string::String, vec::Vec};
use evolos_elements::{
    font::Face,
    icon::Icon,
    layout::Size,
    paint::Rect,
    scene::{Button, Look},
    style::{
        BODY, BUTTON, DOT, EDGE, GROUND, HEADING, INSET, LIVING, MUTED, NEAR, PINK, RADIUS, RAISED,
        RAISED_MORE, RED, SMALL, STROKE, TEXT,
    },
};
use evolos_setup::{key_of, map::draw_line};

use super::{
    arrange::{Arranged, Spot, TWO_LINES, What, Wire},
    model::{End, Key, Mood, Place, Source},
    state::Step,
    words::{self, Clock},
};
use crate::{
    state::{Action, Automation},
    view::{Scene, is_seen},
};

/// What does not belong to what a person means steps back so far.
const ASIDE: f32 = 0.28;
/// A room without any automation, and an automation that a person has stopped.
const FAINT: f32 = 0.5;
const STOPPED: f32 = 0.6;
const LINES: f32 = 0.75;
/// Between a dot and its name.
const TO_NAME: i32 = 12;
/// A line costs as much time as the box around it is large, so it has small pieces.
const PIECE: i32 = 40;
const COUNT: Size = Size(15, 22);
const LONG_COUNT: Size = Size(12, 18);
/// From this radius on, a room says how it is.
const LARGE: i32 = 60;
/// Where the outputs of a room stand in it: a spiral, in hundredths of its radius.
const DOTS: [(i32, i32); 9] = [
    (16, 0),
    (-20, 18),
    (3, -35),
    (25, 33),
    (-46, -8),
    (43, -28),
    (-14, 54),
    (-26, -54),
    (60, 21),
];

/// Everything that this draws is weaker, but nothing behind it shines through.
fn weaker(scene: &mut Scene, opacity: f32, draw: impl FnOnce(&mut Scene)) {
    let start = scene.items.len();
    draw(scene);
    if opacity < 1.0 {
        for item in &mut scene.items[start..] {
            item.shape = item.shape.clone().faded(opacity);
        }
    }
}

fn column_of(what: What) -> usize {
    match what {
        What::Place(_) | What::MoreRooms => 1,
        What::Start(_) | What::Starts(_) | What::StartRoom(_) => 0,
        _ => 2,
    }
}

fn circle(at: (i32, i32), radius: i32) -> Rect {
    Rect::new(at.0 - radius, at.1 - radius, 2 * radius, 2 * radius)
}

fn draw_pieces(
    scene: &mut Scene,
    from: (i32, i32),
    to: (i32, i32),
    (width, color): (i32, u32),
    is_dashed: bool,
) {
    let across = (to.0 - from.0, to.1 - from.1);
    let parts = across.0.abs().min(across.1.abs()) / PIECE + 1;
    let at = |part: i32| {
        let along = |from: i32, across: i32| from + across * part / parts;
        (along(from.0, across.0), along(from.1, across.1))
    };
    for part in 0..parts {
        draw_line(scene, at(part), at(part + 1), (width, color), is_dashed);
    }
}

/// What a line or a spot has to do with what a person means.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Meant {
    /// Nothing is meant in particular.
    Nothing,
    Yes,
    No,
}

impl Automation {
    pub(super) fn draw_picture(&mut self, scene: &mut Scene, area: Rect) {
        let mut arranged = self.net.arrange(area);
        let mut is_scrolled = false;
        for (index, scroll) in self.net.columns.iter_mut().enumerate() {
            let top = scroll.top;
            scroll.fit(arranged.heights[index], arranged.columns[index]);
            is_scrolled |= scroll.top != top;
        }
        let meant = self.net.meant();
        if self.bring_into_sight(&arranged, &meant, area) || is_scrolled {
            arranged = self.net.arrange(area);
        }
        let is_any = !meant.is_empty() || self.net.selected.is_some();
        let has = |paths: &[usize]| match (is_any, paths.iter().any(|path| meant.contains(path))) {
            (false, _) => Meant::Nothing,
            (_, true) => Meant::Yes,
            (_, false) => Meant::No,
        };
        let around = scene.clip;
        scene.clip = area.intersection(around);
        // What is meant lies above everything else.
        for is_above in [false, true] {
            for wire in &arranged.wires {
                let of = has(&wire.paths);
                if (of == Meant::Yes) == is_above {
                    self.draw_wire(scene, &arranged, wire, of, &meant);
                }
            }
        }
        let mut on: Vec<Meant> = arranged.spots.iter().map(|_| has(&[])).collect();
        for wire in &arranged.wires {
            if has(&wire.paths) == Meant::Yes {
                (on[wire.from], on[wire.to]) = (Meant::Yes, Meant::Yes);
            }
        }
        let clock = self.net.clock(self.now);
        for (spot, of) in arranged.spots.iter().zip(on) {
            scene.clip = arranged.columns[column_of(spot.what)].intersection(around);
            self.draw_spot(scene, spot, of, &clock);
        }
        scene.clip = area.intersection(around);
        self.draw_words(scene, &arranged, &meant);
        scene.clip = around;
        for (scroll, column) in self.net.columns.iter().zip(arranged.columns) {
            draw_more(scene, scroll.top, scroll.limit, column);
        }
    }

    /// Scrolls to an automation that a person means since now. After that, they scroll
    /// where they want. Returns whether something has moved.
    fn bring_into_sight(&mut self, all: &Arranged, meant: &[usize], area: Rect) -> bool {
        let &[path] = meant else {
            self.net.in_sight = None;
            return false;
        };
        let source = self.net.model.paths[path].source;
        let mut spots = Vec::new();
        for wire in all.wires.iter().filter(|wire| wire.paths.contains(&path)) {
            spots.extend([wire.from, wire.to]);
        }
        let ids: Vec<u64> = spots.iter().map(|&spot| all.spots[spot].id).collect();
        let now = Some((key_of(&(source, ids)), area.height));
        if self.net.in_sight == now {
            return false;
        }
        self.net.in_sight = now;
        let mut has_moved = false;
        for spot in spots {
            let spot = &all.spots[spot];
            let place = circle(spot.at, spot.radius + NEAR);
            let scroll = &mut self.net.columns[column_of(spot.what)];
            if place.y < area.y || place.bottom() + BODY.1 > area.bottom() {
                let top = scroll.top;
                // The middle has two lines, and so this is there twice.
                scroll.top = (top + spot.at.1 - area.y - area.height / 2).clamp(0, scroll.limit);
                has_moved |= scroll.top != top;
            }
        }
        has_moved
    }

    fn draw_wire(
        &self,
        scene: &mut Scene,
        all: &Arranged,
        wire: &Wire,
        of: Meant,
        meant: &[usize],
    ) {
        let (from, to) = ends(all, wire);
        let paths = wire.paths.iter().map(|&path| &self.net.model.paths[path]);
        let is_draft = of == Meant::Yes
            && meant
                .first()
                .is_some_and(|&path| self.net.model.paths[path].source == Source::Draft);
        let mood = paths
            .map(|path| path.state.mood())
            .max()
            .unwrap_or_default();
        let (width, color, opacity) = match (of, mood) {
            (Meant::Yes, _) => (3, PINK, 1.0),
            (Meant::No, _) => (1, EDGE, ASIDE),
            (_, Mood::Red) => (STROKE, RED, LINES),
            (_, Mood::Well) => (1, EDGE, LINES),
            (_, Mood::Pale) => (1, EDGE, STOPPED / 2.0),
        };
        weaker(scene, opacity, |scene| {
            draw_pieces(scene, from, to, (width, color), is_draft);
        });
    }

    fn draw_spot(&self, scene: &mut Scene, spot: &Spot, of: Meant, clock: &Clock) {
        let model = &self.net.model;
        let is_left = matches!(
            spot.what,
            What::Start(_) | What::Starts(_) | What::StartRoom(_)
        );
        let half = spot.gap / 2;
        let row = Rect::new(spot.at.0 - half, spot.at.1 - half, spot.gap, spot.gap);
        if matches!(spot.what, What::Start(_) | What::Effect(_)) && !is_seen(scene, row) {
            // The keyboard also reaches what is scrolled away.
            scene.active(row, RADIUS, Action::Net(Step::Node(spot.id)));
            return;
        }
        match spot.what {
            What::Place(place) => self.draw_place(scene, spot, &model.places[place], of),
            What::Start(end) => self.draw_end(scene, spot, &model.starts[end], is_left, of, clock),
            What::Effect(end) => {
                self.draw_end(scene, spot, &model.effects[end], is_left, of, clock);
            }
            What::Starts(kind) | What::Effects(kind) => {
                draw_bundle(scene, spot, words::kind(kind), is_left, of);
            }
            What::StartRoom(place) | What::EffectRoom(place) => {
                draw_bundle(scene, spot, &model.places[place].name, is_left, of);
            }
            What::MoreRooms => {
                let label = words::more_rooms(spot.count);
                let button =
                    Button::new(Some(Action::Net(Step::MoreRooms)), &label, Look::Outlined);
                let width = scene.width_of(&button);
                let y = spot.at.1 - BUTTON / 2;
                let rect = Rect::new(spot.at.0 - width / 2, y, width, BUTTON);
                scene.shortened_button(rect, &button);
            }
        }
    }

    fn draw_end(
        &self,
        scene: &mut Scene,
        spot: &Spot,
        end: &End,
        is_left: bool,
        of: Meant,
        clock: &Clock,
    ) {
        let has_line = spot.gap >= TWO_LINES;
        let mood = end.state.mood();
        let is_chosen = self.net.selected == Some(end.id);
        let is_missing = matches!(end.key, Key::NoStart | Key::NoEffect);
        let state = words::state(&end.state, clock);
        let about = match state {
            Some(state) => state,
            None => self.about_end(end, is_left),
        };
        let runs = self.is_any_running(end, is_left);
        let color = match mood {
            Mood::Red => RED,
            _ => LIVING,
        };
        // A thing without any automation has only a ring.
        let is_ring = end.paths == 0 || is_missing || !runs;
        let opacity = match of {
            Meant::No if !is_chosen => ASIDE,
            _ if !runs => STOPPED,
            _ => 1.0,
        };
        let size = match (has_line, is_chosen) {
            (true, _) => BODY,
            (_, true) => BODY,
            _ => SMALL,
        };
        let face = if (has_line || is_chosen) && end.paths > 0 {
            Face::Bold
        } else {
            Face::Regular
        };
        let name = words::capital(&end.name);
        let label = Label {
            name: &name,
            about: if has_line { &about } else { "" },
            size,
            face,
            color: if mood == Mood::Red { RED } else { TEXT },
            about_color: if mood == Mood::Red { RED } else { MUTED },
        };
        let action = (!is_missing).then_some(Action::Net(Step::Node(end.id)));
        let dot = circle(spot.at, spot.radius);
        weaker(scene, opacity, |scene| {
            draw_label(scene, spot, &label, is_left, action);
            if is_ring {
                scene.fill(dot, spot.radius, GROUND);
                scene.outline(dot, spot.radius, EDGE, STROKE);
            } else {
                scene.fill(dot, spot.radius, color);
            }
        });
        if of == Meant::Yes || is_chosen {
            let radius = spot.radius + if is_chosen { 5 } else { 0 };
            scene.outline(circle(spot.at, radius), radius, PINK, STROKE);
        }
    }

    /// What the line below a name says if all is well.
    fn about_end(&self, end: &End, is_left: bool) -> String {
        if !end.about.is_empty() {
            return end.about.clone();
        }
        let room = self.net.model.places.get(end.place);
        // A person is in no room for long.
        let has_room = |room: &&Place| matches!(room.key, Key::Room(_) | Key::Several);
        let room = room.filter(has_room).filter(|_| end.key != Key::You);
        match room {
            // In a room, everybody knows where it is.
            Some(room) if !is_left && self.net.place.is_none() => room.name.clone(),
            _ => end.words.join(", "),
        }
    }

    fn is_any_running(&self, end: &End, is_left: bool) -> bool {
        let model = &self.net.model;
        let mut own = model.paths.iter().filter(|path| {
            let place = if is_left {
                &model.starts[path.start]
            } else {
                &model.effects[path.effect]
            };
            place.id == end.id
        });
        end.paths == 0 || own.any(|path| path.state.mood() != Mood::Pale)
    }

    fn draw_place(&self, scene: &mut Scene, spot: &Spot, place: &Place, of: Meant) {
        let is_large = spot.radius >= LARGE;
        let is_empty = place.paths == 0 && !self.net.model.paths.is_empty() && !is_large;
        let opacity = match of {
            Meant::No => ASIDE,
            _ if is_empty => FAINT,
            _ => 1.0,
        };
        let action = Action::Net(Step::Node(place.id));
        let area = circle(spot.at, spot.radius);
        let name = scene.shortened(BODY, Face::Bold, &words::capital(&place.name), spot.name);
        let name_width = scene.fonts.width(BODY.style(Face::Bold), &name) as i32 + 1;
        let mut whole = area;
        if !is_large {
            let below = Rect::new(spot.at.0 - name_width / 2, area.bottom(), name_width, 24);
            whole = area.union(below);
        }
        let is_open = place.key == Key::Open;
        let is_hovered = !is_open && scene.active(whole, RADIUS, action);
        let (edge, width) = match (of, place.is_red) {
            (Meant::Yes, _) => (PINK, 3),
            (_, true) => (RED, STROKE),
            _ => (EDGE, STROKE),
        };
        let ground = if is_hovered { RAISED_MORE } else { RAISED };
        // No line shines through.
        scene.fill(area, spot.radius, GROUND);
        weaker(scene, opacity, |scene| {
            scene.fill(area, spot.radius, ground);
            scene.outline(area, spot.radius, edge, width);
            if is_large {
                return self.draw_room(scene, spot, place);
            }
            for (&(right, down), is_on) in DOTS.iter().zip(&place.outputs) {
                let at = (
                    spot.at.0 + right * spot.radius / 100,
                    spot.at.1 + down * spot.radius / 100,
                );
                let radius = (spot.radius / 8).clamp(2, DOT / 2);
                scene.fill(
                    circle(at, radius),
                    radius,
                    if *is_on { LIVING } else { EDGE },
                );
            }
            let color = if place.is_red { RED } else { TEXT };
            let at = (spot.at.0 - name_width / 2, area.bottom() - 1);
            ground_of(scene, at, name_width, BODY);
            scene.text(at, BODY, Face::Bold, color, &name);
        });
    }

    /// The chosen room says how it is.
    fn draw_room(&self, scene: &mut Scene, spot: &Spot, place: &Place) {
        const LINE: Size = Size(16, 23);
        // The circle is narrower at its upper and lower end.
        let width = spot.radius * 16 / 10;
        let most = ((spot.radius * 12 / 10 - HEADING.1) / LINE.1).max(0) as usize;
        let lines = &self.net.model.room[..self.net.model.room.len().min(most)];
        let height = HEADING.1 + lines.len() as i32 * LINE.1;
        let mut y = spot.at.1 - height / 2;
        let mut draw = |size: Size, face, color, text: &str| {
            let text = scene.shortened(size, face, text, width);
            let own = scene.fonts.width(size.style(face), &text) as i32;
            scene.text((spot.at.0 - own / 2, y), size, face, color, &text);
            y += size.1;
        };
        let color = if place.is_red { RED } else { TEXT };
        draw(HEADING, Face::Bold, color, &words::capital(&place.name));
        for (text, is_well) in lines {
            draw(
                LINE,
                Face::Regular,
                if *is_well { MUTED } else { RED },
                text,
            );
        }
    }

    /// The words of what a person means, on its lines.
    fn draw_words(&self, scene: &mut Scene, all: &Arranged, meant: &[usize]) {
        let model = &self.net.model;
        let spots = all.spots.iter();
        let mut taken: Vec<Rect> = Vec::new();
        for spot in spots {
            let What::Place(place) = spot.what else {
                continue;
            };
            let area = circle(spot.at, spot.radius);
            let name = &model.places[place].name;
            let width = scene.fonts.width(BODY.style(Face::Bold), name) as i32;
            let width = width.min(spot.name);
            let below = Rect::new(spot.at.0 - width / 2, area.bottom(), width, BODY.1);
            taken.extend([area, below]);
        }
        for wire in &all.wires {
            let paths: Vec<usize> = wire.paths.to_vec();
            let paths = paths.into_iter().filter(|path| meant.contains(path));
            let is_first = matches!(all.spots[wire.to].what, What::Place(_));
            let bundle = all.spots[if is_first { wire.from } else { wire.to }].what;
            let mut texts: Vec<String> = Vec::new();
            for path in paths {
                let path = &model.paths[path];
                let word = &path.words[usize::from(!is_first)];
                // Nobody sees which one of them it is.
                let name = match bundle {
                    What::Starts(_) | What::StartRoom(_) => Some(&model.starts[path.start].name),
                    What::Effects(_) | What::EffectRoom(_) => {
                        Some(&model.effects[path.effect].name)
                    }
                    _ => None,
                };
                let text = match name {
                    Some(name) if word.is_empty() => words::capital(name),
                    Some(name) => words::does_there(name, word),
                    None => word.clone(),
                };
                if !text.is_empty() && !texts.contains(&text) {
                    texts.push(text);
                }
            }
            let more = texts.len().saturating_sub(2);
            texts.truncate(2);
            let mut text = texts.join(", ");
            if more > 0 {
                text += ", ...";
            }
            if text.is_empty() {
                continue;
            }
            let (from, to) = ends(all, wire);
            let room = (to.0 - from.0).abs() * 4 / 5;
            let text = scene.shortened(BODY, Face::Regular, &text, room);
            let width = scene.fonts.width(BODY.style(Face::Regular), &text) as i32 + 1;
            let area = |part: i32| {
                let x = from.0 + (to.0 - from.0) * part / 100;
                let y = from.1 + (to.1 - from.1) * part / 100;
                Rect::new(
                    x - width / 2 - NEAR,
                    y - BODY.1 / 2,
                    width + 2 * NEAR,
                    BODY.1,
                )
            };
            let is_free = |area: &Rect| {
                let hits = |other: &Rect| !other.intersection(*area).is_empty();
                !taken.iter().any(hits)
            };
            // Without room, the sentence below says it.
            let places = [50, 40, 60, 30, 70].map(area);
            let Some(area) = places.into_iter().find(is_free) else {
                continue;
            };
            let ground = Rect::new(area.x, area.y + 3, area.width, area.height - 6);
            scene.fill(ground, NEAR, GROUND);
            scene.text((area.x + NEAR, area.y), BODY, Face::Regular, PINK, &text);
            taken.push(area);
        }
    }
}

/// From the edge of one circle to that of the other.
fn ends(all: &Arranged, wire: &Wire) -> ((i32, i32), (i32, i32)) {
    let (from, to) = (&all.spots[wire.from], &all.spots[wire.to]);
    let across = (to.at.0 - from.at.0, to.at.1 - from.at.1);
    let length = (across.0 * across.0 + across.1 * across.1)
        .unsigned_abs()
        .isqrt();
    let length = (length as i32).max(1);
    let at = |spot: &Spot, side: i32| {
        let radius = spot.radius + if spot.radius < LARGE { 2 } else { 0 };
        (
            spot.at.0 + side * across.0 * radius / length,
            spot.at.1 + side * across.1 * radius / length,
        )
    };
    (at(from, 1), at(to, -1))
}

struct Label<'a> {
    name: &'a str,
    about: &'a str,
    size: Size,
    face: Face,
    color: u32,
    about_color: u32,
}

/// So that no line goes through the letters.
fn ground_of(scene: &mut Scene, (x, y): (i32, i32), width: i32, size: Size) {
    let area = Rect::new(x - 2, y + size.1 / 5, width + 4, size.1 * 3 / 5);
    scene.fill(area, 0, GROUND);
}

/// The name beside a dot. All of it can be used, and a little around it.
fn draw_label(
    scene: &mut Scene,
    spot: &Spot,
    label: &Label,
    is_left: bool,
    action: Option<Action>,
) {
    let away = spot.radius + TO_NAME;
    let room = if is_left {
        spot.at.0 - away - scene.clip.x - INSET
    } else {
        scene.clip.right() - spot.at.0 - away - INSET
    }
    .max(0);
    let name = scene.shortened(label.size, label.face, label.name, room);
    let about = scene.shortened(SMALL, Face::Regular, label.about, room);
    let widths = [
        scene.fonts.width(label.size.style(label.face), &name) as i32 + 1,
        scene.fonts.width(SMALL.style(Face::Regular), &about) as i32 + 1,
    ];
    let width = widths[0].max(widths[1]);
    let height = label.size.1 + if about.is_empty() { 0 } else { SMALL.1 - 4 };
    let x = |width: i32| {
        if is_left {
            spot.at.0 - away - width
        } else {
            spot.at.0 + away
        }
    };
    if let Some(action) = action {
        let tall = spot.gap.min(height + 4);
        let left = if is_left {
            x(width) - NEAR
        } else {
            spot.at.0 - spot.radius - NEAR
        };
        let whole = away + width + spot.radius + 2 * NEAR;
        let area = Rect::new(left, spot.at.1 - tall / 2, whole, tall);
        if scene.active(area, RADIUS, action) {
            scene.fill(area, RADIUS, RAISED);
        }
    }
    let y = spot.at.1 - height / 2;
    scene.text(
        (x(widths[0]), y),
        label.size,
        label.face,
        label.color,
        &name,
    );
    if !about.is_empty() {
        let y = y + label.size.1 - 4;
        let at = (x(widths[1]), y);
        scene.text(at, SMALL, Face::Regular, label.about_color, &about);
    }
}

/// Several that stand there as one, with their number.
fn draw_bundle(scene: &mut Scene, spot: &Spot, name: &str, is_left: bool, of: Meant) {
    let opacity = if of == Meant::No { ASIDE } else { 1.0 };
    let color = if spot.is_red { RED } else { TEXT };
    let name = words::capital(name);
    let label = Label {
        name: &name,
        about: "",
        size: BODY,
        face: Face::Bold,
        color,
        about_color: MUTED,
    };
    let area = circle(spot.at, spot.radius);
    weaker(scene, opacity, |scene| {
        draw_label(
            scene,
            spot,
            &label,
            is_left,
            Some(Action::Net(Step::Node(spot.id))),
        );
        scene.fill(area, spot.radius, RAISED);
        let edge = match (of, spot.is_red) {
            (Meant::Yes, _) => PINK,
            (_, true) => RED,
            _ => LIVING,
        };
        scene.outline(area, spot.radius, edge, STROKE);
        let count = alloc::format!("{}", spot.count);
        let size = if spot.count > 99 { LONG_COUNT } else { COUNT };
        let width = scene.fonts.width(size.style(Face::Bold), &count) as i32;
        let at = (spot.at.0 - width / 2, spot.at.1 - size.1 / 2);
        scene.text(at, size, Face::Bold, TEXT, &count);
    });
}

/// Says that a column goes on above or below.
fn draw_more(scene: &mut Scene, top: i32, limit: i32, column: Rect) {
    let x = column.x + (column.width - 20) / 2;
    for (is_more, y, icon) in [
        (top > 0, column.y, Icon::Up),
        (top < limit, column.bottom() - 20, Icon::Down),
    ] {
        if is_more {
            scene.fill(Rect::new(x - 4, y - 2, 28, 24), 12, RAISED_MORE);
            scene.icon((x, y), icon, TEXT);
        }
    }
}
