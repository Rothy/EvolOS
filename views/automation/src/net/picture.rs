//! Draws the whole net. From far away there are rooms and the lines between them.
//! Close up they open, and words come as soon as they can be read.

use alloc::{format, string::String, vec::Vec};
use evolos_elements::{
    font::Face,
    icon::Icon,
    layout::Size,
    paint::{Rect, Shape},
    style::{
        BESIDE, BODY, CARD_RADIUS, EDGE, ICON, INSET, LINE, MUTED, NEAR, RADIUS, RAISED,
        RAISED_MORE, SMALL, STROKE, TEXT,
    },
};

use super::{
    model::Mood,
    nodes::{Card, Look, color, draw_pieces, draw_way, line_color, weaker},
    state::Step,
    view::is_below,
    whole::{GAP, Room, TITLE, Wire},
    words,
};
use crate::{
    state::{Action, Automation},
    view::Scene,
};

/// From here on, two lines fit into a node and a word into a gap.
const CLOSE: i32 = 850;
/// Smaller letters are no help to anybody.
const LEAST_TEXT: i32 = 12;
/// A narrower room only has its name, in small letters.
const LEAST_ROOM: i32 = 110;
/// A still narrower one has no words at all.
const LEAST_WORD: i32 = 50;
/// What does not belong to the node that is meant.
const FAINT: f32 = 0.3;
const TINY: Size = Size(12, 16);
const TINY_INSET: i32 = 5;

impl Automation {
    pub(super) fn draw_picture(&mut self, scene: &mut Scene) {
        let area = self.net.area;
        self.net.camera.settle(self.net.whole.size, area);
        let around = scene.clip;
        scene.clip = area.intersection(around);
        if self.is_open_at() {
            self.draw_open(scene);
        } else {
            self.draw_closed(scene);
        }
        scene.clip = around;
    }

    /// Only rooms. A line says that something in one leads to something in another.
    fn draw_closed(&self, scene: &mut Scene) {
        let whole = &self.net.whole;
        let mut pairs: Vec<(u32, u32)> = whole
            .wires
            .iter()
            .map(|wire| (whole.spots[wire.from].room, whole.spots[wire.to].room))
            .filter(|(from, to)| from != to)
            .map(|(from, to)| (from.min(to), from.max(to)))
            .collect();
        pairs.sort_unstable();
        pairs.dedup();
        let middle = |room: u32| {
            let area = whole.rooms[room as usize].area;
            let place = (area.x + area.width / 2, area.y + area.height / 2);
            self.net.camera.point(place)
        };
        for (from, to) in pairs {
            draw_pieces(scene, middle(from), middle(to), (STROKE, EDGE), false);
        }
        for (index, room) in whole.rooms.iter().enumerate() {
            self.draw_closed_room(scene, index as u32, room);
        }
    }

    fn draw_closed_room(&self, scene: &mut Scene, index: u32, room: &Room) {
        let net = &self.net.net;
        let area = self.net.camera.place(room.area);
        let action = Action::Net(Step::Room(index));
        let name = room.name(net).unwrap_or(words::NO_ROOM);
        let mut things = 0;
        let (mut red, mut amber) = (0, 0);
        for spot in &self.net.whole.spots[room.spots.clone()] {
            let Some(node) = net.node(spot.node).filter(|node| node.what.is_thing()) else {
                continue;
            };
            things += 1;
            red += usize::from(net.mood(node) == Mood::Red);
            amber += usize::from(net.mood(node) == Mood::Amber);
        }
        let mood = match (red, amber) {
            (0, 0) => Mood::Well,
            (0, _) => Mood::Amber,
            _ => Mood::Red,
        };
        let radius = RADIUS.min(area.height / 4);
        let is_hovered = is_below(scene, action);
        let ground = if is_hovered { RAISED_MORE } else { RAISED };
        scene.fill(area, radius, ground);
        match mood {
            Mood::Red | Mood::Amber => scene.outline(area, radius, color(mood), STROKE),
            _ => scene.outline(area, radius, EDGE, 1),
        }
        let trouble = match mood {
            Mood::Red => Some((Icon::Warning, red, words::not_reached(red))),
            Mood::Amber => Some((Icon::Info, amber, words::to_check(amber))),
            _ => None,
        };
        let width = area.width - 2 * INSET.min(area.width / 10);
        let x = area.x + (area.width - width) / 2;
        let lines = BODY.1 + SMALL.1;
        if area.width < LEAST_ROOM || area.height < lines + NEAR {
            if area.width >= LEAST_WORD {
                let sign = if trouble.is_some() { ICON } else { 0 };
                self.draw_tiny_room(scene, area, name, sign);
            }
            if let Some((icon, ..)) = trouble {
                // Never the color alone.
                let size = ICON.min(area.height / 2);
                let (x, y) = (area.right() - size - 2, area.bottom() - size - 2);
                scene.draw(Shape::Icon {
                    icon,
                    rect: Rect::new(x, y, size, size),
                    color: color(mood),
                });
            }
            scene.active(area, radius, action);
            return;
        }
        // What is wrong matters more than how many things there are.
        let is_tall = area.height >= lines + SMALL.1 + NEAR;
        let has_all = is_tall && trouble.is_some();
        let height = lines + if has_all { SMALL.1 } else { 0 };
        // Where the name also is when the room opens.
        let mut y = area.y + ((area.height - height) / 2).min(BESIDE);
        let name = scene.shortened(BODY, Face::Bold, name, width);
        scene.text((x, y), BODY, Face::Bold, TEXT, &name);
        y += BODY.1;
        if is_tall || trouble.is_none() {
            let text = scene.shortened(SMALL, Face::Regular, &words::things(things), width);
            scene.text((x, y), SMALL, Face::Regular, MUTED, &text);
            y += SMALL.1;
        }
        if let Some((icon, count, text)) = trouble {
            scene.icon((x, y), icon, color(mood));
            let own = scene.fonts.width(SMALL.style(Face::Regular), &text) as i32 + 1;
            let fits = own <= width - ICON - NEAR;
            let text = if fits { text } else { format!("{count}") };
            let place = (x + ICON + NEAR, y);
            scene.text(place, SMALL, Face::Regular, color(mood), &text);
        }
        scene.active(area, radius, action);
    }

    /// Only the name, on as many lines as there is room for.
    fn draw_tiny_room(&self, scene: &mut Scene, area: Rect, name: &str, sign: i32) {
        let width = area.width - 2 * TINY_INSET - sign;
        let most = (area.height - 4) / TINY.1;
        let style = TINY.style(Face::Bold);
        let lines = scene
            .fonts
            .lines(style, name, width as f32, most.max(0) as usize);
        let mut y = area.y + (area.height - lines.len() as i32 * TINY.1) / 2;
        for line in lines {
            let line = scene.shortened(TINY, Face::Bold, &line, width);
            let place = (area.x + TINY_INSET, y);
            scene.text(place, TINY, Face::Bold, TEXT, &line);
            y += TINY.1;
        }
    }

    fn draw_open(&self, scene: &mut Scene) {
        let (net, whole) = (&self.net.net, &self.net.whole);
        let camera = &self.net.camera;
        let text = (SMALL.0 as i32 * camera.zoom / 1000).max(LEAST_TEXT);
        let size = Size(text as u16, text * 3 / 2);
        for room in &whole.rooms {
            let area = camera.place(room.area);
            if area.intersection(scene.clip).is_empty() {
                continue;
            }
            scene.fill(area, CARD_RADIUS, RAISED);
            scene.outline(area, CARD_RADIUS, LINE, 1);
            let name = room.name(net).unwrap_or(words::NO_ROOM);
            let title = camera.scaled(TITLE);
            let size = Size(size.0 + 3, size.1 + 4);
            let name = scene.shortened(size, Face::Bold, name, area.width - 2 * INSET);
            let place = (area.x + INSET, area.y + (title - size.1) / 2);
            scene.text(place, size, Face::Bold, TEXT, &name);
        }
        let bright = self.meant();
        let is_bright = |node: u32| {
            let leads = |links: &[u32], meant: u32| {
                let mut links = links.iter().map(|&link| &net.links()[link as usize]);
                links.any(|link| link.from == meant || link.to == meant)
            };
            bright.is_none_or(|meant| {
                let links = [net.links_to(node), net.links_from(node)];
                meant == node || links.into_iter().any(|links| leads(links, meant))
            })
        };
        for wire in &whole.wires {
            let link = &net.links()[wire.link as usize];
            let is_meant = bright.is_none_or(|meant| link.from == meant || link.to == meant);
            self.draw_wire(scene, wire, is_meant, size);
        }
        // The words lie above all lines.
        for wire in whole.wires.iter().filter(|wire| wire.says_it) {
            let link = &net.links()[wire.link as usize];
            let is_meant = bright.is_none_or(|meant| link.from == meant || link.to == meant);
            self.draw_word(scene, wire, is_meant, size);
        }
        let clock = self.net.clock(self.now);
        for (index, spot) in whole.spots.iter().enumerate() {
            let area = camera.place(spot.area);
            let action = Action::Net(Step::Spot(index as u32));
            let Some(card) = Card::new(net, spot.node, &clock) else {
                continue;
            };
            if !area.intersection(scene.clip).is_empty() {
                let look = Look {
                    ground: RAISED_MORE,
                    behind: RAISED,
                    is_hovered: false,
                    is_aside: !is_bright(spot.node),
                    size,
                    small: size,
                    has_details: camera.zoom >= CLOSE,
                };
                card.draw(scene, area, look, None, 0);
                if is_below(scene, action) {
                    let radius = radius(card, area);
                    scene.outline(area, radius, TEXT, 1);
                }
            }
            // The keyboard also reaches what is not on the screen.
            scene.active(area, radius(card, area), action);
        }
    }

    /// The node whose connections stay bright.
    fn meant(&self) -> Option<u32> {
        match self.focus {
            Some(Action::Net(Step::Spot(spot))) => {
                Some(self.net.whole.spots.get(spot as usize)?.node)
            }
            _ => self.net.marked,
        }
    }

    fn draw_wire(&self, scene: &mut Scene, wire: &Wire, is_meant: bool, size: Size) {
        let (net, whole) = (&self.net.net, &self.net.whole);
        let camera = &self.net.camera;
        let link = &net.links()[wire.link as usize];
        let [from, to] = [wire.from, wire.to].map(|end| camera.place(whole.spots[end].area));
        let from = (from.right(), from.y + from.height / 2);
        let end = (to.x - 1, to.y + to.height / 2);
        let color = match line_color(net, link) {
            // The ground of a room is as bright as a line that does nothing.
            LINE => MUTED & 0xFF_FFFF | 0x90_00_00_00,
            color => color,
        };
        let opacity = if is_meant { 1.0 } else { FAINT };
        // The last part is straight, and the word stands above it.
        let word = self.word_before(scene, wire, size);
        let bend = word.map(|(_, area)| (area.x - BESIDE, end.1));
        let way: Vec<(i32, i32)> = [Some(from), bend, Some(end)]
            .into_iter()
            .flatten()
            .collect();
        weaker(scene, opacity, |scene| {
            draw_way(scene, &way, (STROKE, color), link.system.is_some());
        });
    }

    /// The word before the end of a connection, and where it is.
    fn word_before(&self, scene: &mut Scene, wire: &Wire, size: Size) -> Option<(String, Rect)> {
        let camera = &self.net.camera;
        if !wire.has_word || camera.zoom < CLOSE {
            return None;
        }
        let link = self.net.net.links().get(wire.link as usize)?;
        let end = camera.place(self.net.whole.spots[wire.to].area);
        let room = camera.scaled(GAP) * 4 / 5;
        let word = scene.shortened(size, Face::Regular, &words::does(&link.does), room);
        let width = scene.fonts.width(size.style(Face::Regular), &word) as i32 + 1;
        let y = end.y + end.height / 2 - size.1;
        let area = Rect::new(end.x - width - BESIDE, y, width, size.1);
        Some((word, area))
    }

    fn draw_word(&self, scene: &mut Scene, wire: &Wire, is_meant: bool, size: Size) {
        let Some((word, area)) = self.word_before(scene, wire, size) else {
            return;
        };
        // Only as high as the letters, so that it hides little of other lines.
        let ground = Rect::new(area.x - 2, area.y + size.1 / 4, area.width + 4, size.1 / 2);
        scene.fill(ground, 0, RAISED);
        let opacity = if is_meant { 1.0 } else { FAINT };
        weaker(scene, opacity, |scene| {
            scene.text((area.x, area.y), size, Face::Regular, TEXT, &word);
        });
    }
}

fn radius(card: Card, area: Rect) -> i32 {
    if card.node.what.is_thing() {
        RADIUS
    } else {
        area.height / 2
    }
}
