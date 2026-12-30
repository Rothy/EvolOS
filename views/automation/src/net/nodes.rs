//! Draws a node and a connection. Dots and lines are those of the picture of the
//! cells. A state has a color, and always a sign and words too.

use alloc::{borrow::Cow, string::String};
use evolos_elements::{
    font::Face,
    icon::Icon,
    layout::Size,
    paint::Rect,
    style::{
        AMBER, BESIDE, BODY, CARD_RADIUS, DOT, EDGE, GROUND, HEADING, ICON, INSET, LINE, LIVING,
        MARGIN, MUTED, NEAR, PINK, RADIUS, RAISED, RAISED_MORE, RED, SMALL, STROKE, TEXT,
    },
};
use evolos_setup::map::{draw_dot, draw_line};

use super::{
    columns::Loop,
    model::{Link, Mood, Net, Node, Start, State, What},
    words::{self, Clock},
};
use crate::view::Scene;

/// What is paused or steps back is only as strong as this. It can still be read.
const PALE: f32 = 0.6;
const ASIDE: f32 = 0.4;
/// Half the size of the point of an arrow.
const POINT: i32 = 5;
const PIECE: i32 = 40;

pub(super) fn color(mood: Mood) -> u32 {
    match mood {
        Mood::Pale => MUTED,
        Mood::Well => TEXT,
        Mood::Amber => AMBER,
        Mood::Red => RED,
    }
}

/// `None` if words and a dot say enough.
fn sign(mood: Mood) -> Option<Icon> {
    match mood {
        Mood::Red => Some(Icon::Warning),
        Mood::Amber => Some(Icon::Info),
        Mood::Well | Mood::Pale => None,
    }
}

/// Everything that this draws is weaker, but nothing behind it shines through.
pub(super) fn weaker(scene: &mut Scene, opacity: f32, draw: impl FnOnce(&mut Scene)) {
    let start = scene.items.len();
    draw(scene);
    for item in &mut scene.items[start..] {
        item.shape = item.shape.clone().faded(opacity);
    }
}

/// How one node is drawn.
#[derive(Clone, Copy)]
pub(super) struct Card<'a> {
    pub net: &'a Net,
    pub number: u32,
    pub node: &'a Node,
    pub clock: &'a Clock,
}

#[derive(Clone, Copy)]
pub(super) struct Look {
    pub ground: u32,
    /// What is behind it.
    pub behind: u32,
    /// The pointer is on it.
    pub is_hovered: bool,
    /// Something else is meant now.
    pub is_aside: bool,
    pub size: Size,
    /// Of what is below the name or beside it.
    pub small: Size,
    /// There is room for a second line.
    pub has_details: bool,
}

impl Look {
    pub const USUAL: Look = Look {
        ground: RAISED,
        behind: GROUND,
        is_hovered: false,
        is_aside: false,
        size: BODY,
        small: SMALL,
        has_details: true,
    };
}

impl<'a> Card<'a> {
    pub fn new(net: &'a Net, number: u32, clock: &'a Clock) -> Option<Card<'a>> {
        Some(Card {
            net,
            number,
            node: net.node(number)?,
            clock,
        })
    }

    fn mood(&self) -> Mood {
        self.net.mood(self.node)
    }

    /// What is wrong with it. Below a system that is away, that is said once.
    fn state(&self) -> Option<String> {
        if self.net.is_away(self.node) {
            return None;
        }
        words::state(&self.node.state, self.clock)
    }

    /// The value, unless the state says it or nobody knows it now.
    fn value(&self) -> &'a str {
        let is_known = matches!(self.node.state, State::Works | State::Paused(_));
        if is_known && !self.net.is_away(self.node) {
            &self.node.value
        } else {
            ""
        }
    }

    pub fn draw(&self, scene: &mut Scene, area: Rect, look: Look, back: Option<Loop>, more: usize) {
        let mood = self.mood();
        let radius = if self.node.what.is_thing() {
            RADIUS
        } else {
            area.height / 2
        };
        let opacity = match (look.is_aside, mood) {
            (true, _) => ASIDE,
            (_, Mood::Pale) => PALE,
            _ => 1.0,
        };
        scene.fill(area, radius, look.behind);
        weaker(scene, opacity, |scene| {
            let ground = if look.is_hovered {
                RAISED_MORE
            } else {
                look.ground
            };
            scene.fill(area, radius, ground);
            match mood {
                Mood::Well => scene.outline(area, radius, EDGE, 1),
                Mood::Pale => scene.outline(area, radius, LINE, 1),
                mood => scene.outline(area, radius, color(mood), STROKE),
            }
            self.draw_words(scene, area, look, back, more);
        });
    }

    fn draw_words(
        &self,
        scene: &mut Scene,
        area: Rect,
        look: Look,
        back: Option<Loop>,
        more: usize,
    ) {
        let small = look.small;
        let mut is_named = true;
        let second: Option<(Cow<str>, u32)> = if !look.has_details {
            None
        } else if let Some(back) = back {
            let text = match back {
                Loop::Itself => words::ITSELF,
                Loop::Back => words::LEADS_BACK,
            };
            Some((text.into(), PINK))
        } else if let Some(state) = self.state() {
            is_named = false;
            Some((state.into(), color(self.mood())))
        } else if more > 0 {
            Some((words::more(more).into(), MUTED))
        } else {
            let about = self.about();
            (!about.is_empty() && !self.is_clock()).then_some((about, MUTED))
        };
        let lines = look.size.1 + second.as_ref().map_or(0, |_| small.1);
        let y = area.y + (area.height - lines) / 2;
        let inset = INSET.min(area.width / 12).max(NEAR);
        // The ends of the others are round.
        let is_round = !self.node.what.is_thing();
        let inset = inset + if is_round { area.height / 8 } else { 0 };
        let mut x = area.x + inset;
        let right = area.right() - inset;
        x += self.draw_sign(scene, (x, y + look.size.1 / 2), look);
        let room = (right - x).max(0);
        // Beside the name stand the days or the value. If the state takes the line of
        // the device, it is the device, because two freezers can have the same name.
        let beside = if self.is_clock() || !is_named {
            self.about()
        } else {
            self.value().into()
        };
        let name = words::name(self.net, self.node);
        let name_width = scene.fonts.width(look.size.style(Face::Bold), &name) as i32 + 1;
        let beside_width = scene.fonts.width(small.style(Face::Regular), &beside) as i32 + 1;
        let has_beside = !beside.is_empty()
            && look.has_details
            && (self.is_clock() || beside_width <= room / 2)
            && name_width.min(room / 2) + BESIDE + beside_width <= room;
        let name_room = if has_beside {
            room - BESIDE - beside_width
        } else {
            room
        };
        let name = scene.shortened(look.size, Face::Bold, &name, name_room);
        let width = scene.text((x, y), look.size, Face::Bold, TEXT, &name);
        if has_beside {
            let at = if self.is_clock() {
                x + width + BESIDE
            } else {
                right - beside_width
            };
            let y = y + (look.size.baseline() - small.baseline());
            scene.text((at, y), small, Face::Regular, MUTED, &beside);
        }
        if let Some((text, color)) = second {
            let text = scene.shortened(small, Face::Regular, &text, room);
            let y = y + look.size.1;
            scene.text((x, y), small, Face::Regular, color, &text);
        }
    }

    /// Returns the width that it needs.
    fn draw_sign(&self, scene: &mut Scene, (x, y): (i32, i32), look: Look) -> i32 {
        let mood = self.mood();
        if let Some(icon) = sign(mood) {
            scene.icon((x, y - ICON / 2), icon, color(mood));
            return ICON + NEAR;
        }
        if !self.node.what.is_thing() {
            return 0;
        }
        let ring = (mood == Mood::Pale).then_some(look.ground);
        let color = if ring.is_some() { MUTED } else { LIVING };
        draw_dot(scene, (x + DOT / 2, y), DOT / 2, color, ring);
        DOT + BESIDE
    }

    fn is_clock(&self) -> bool {
        matches!(self.node.what, What::Start(Start::Clock { .. }))
    }

    fn about(&self) -> Cow<'a, str> {
        words::about(self.node)
    }

    /// The one that a person has selected, with all that is known about it.
    pub fn draw_selected(&self, scene: &mut Scene, area: Rect) {
        scene.fill(area, CARD_RADIUS, RAISED_MORE);
        scene.outline(area, CARD_RADIUS, PINK, STROKE);
        let left = area.x + MARGIN;
        let width = area.width - 2 * MARGIN;
        let height = scene.measure(|scene| self.draw_facts(scene, (left, 0), width));
        let y = area.y + ((area.height - height) / 2).max(NEAR);
        self.draw_facts(scene, (left, y), width);
    }

    /// Returns the height.
    fn draw_facts(&self, scene: &mut Scene, (x, top): (i32, i32), width: i32) -> i32 {
        let mut y = top;
        let look = Look {
            ground: RAISED_MORE,
            ..Look::USUAL
        };
        let sign = self.draw_sign(scene, (x, y + HEADING.1 / 2), look);
        let name = words::name(self.net, self.node);
        let name = scene.shortened(HEADING, Face::Bold, &name, width - sign);
        scene.text((x + sign, y), HEADING, Face::Bold, TEXT, &name);
        y += HEADING.1;
        let about = scene.shortened(SMALL, Face::Regular, &self.about(), width);
        if !about.is_empty() {
            scene.text((x, y), SMALL, Face::Regular, MUTED, &about);
            y += SMALL.1;
        }
        let state = self.state();
        let value = self.value();
        if !value.is_empty() {
            y += NEAR;
            let value = scene.shortened(HEADING, Face::Regular, value, width);
            scene.text((x, y), HEADING, Face::Regular, TEXT, &value);
            y += HEADING.1;
        }
        if let Some(state) = &state {
            y += NEAR;
            let color = color(self.mood());
            y += scene.paragraph((x, y), SMALL, Face::Regular, color, state, width);
        }
        let is_old = value.is_empty()
            && !matches!(self.node.state, State::Differs { .. } | State::Wrong { .. });
        if is_old && !self.node.value.is_empty() {
            let text = words::last_value(&self.node.value);
            let text = scene.shortened(SMALL, Face::Regular, &text, width);
            scene.text((x, y), SMALL, Face::Regular, MUTED, &text);
            y += SMALL.1;
        }
        y - top
    }
}

/// The color of the line below the words of a connection.
pub(super) fn line_color(net: &Net, link: &Link) -> u32 {
    let ends = [link.from, link.to].map(|end| net.node(end).map(|node| net.mood(node)));
    let has_stopped = |mood| matches!(mood, Some(Mood::Red | Mood::Pale));
    match link.state.mood() {
        Mood::Well if ends.into_iter().any(has_stopped) => LINE,
        Mood::Well => EDGE,
        Mood::Pale => LINE,
        mood => color(mood),
    }
}

/// Several lines after each other, with a point at the end.
pub(super) fn draw_way(
    scene: &mut Scene,
    way: &[(i32, i32)],
    (width, color): (i32, u32),
    is_dashed: bool,
) {
    for (&from, &to) in way.iter().zip(way.iter().skip(1)) {
        draw_pieces(scene, from, to, (width, color), is_dashed);
    }
    if let Some(&(x, y)) = way.last() {
        for side in [-POINT, POINT] {
            scene.line((x - POINT, y + side), (x, y), width, color);
        }
    }
}

/// A line costs as much time as the box around it is large. Those of its pieces are
/// small.
pub(super) fn draw_pieces(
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
