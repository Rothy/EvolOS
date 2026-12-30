//! The net as a list in three parts, for a small window. From the top, it reads
//! like the picture from left to right.

use evolos_elements::{
    flow::{At, Flow},
    font::Face,
    paint::Rect,
    style::{BODY, CARD_RADIUS, INSET, MUTED, NEAR, RADIUS, ROW_WITH_DETAIL, SMALL, TEXT},
};

use super::{
    columns::{Neighbor, neighbors},
    model::Mood,
    nodes::{Card, Look, color},
    state::Step,
    view::is_below,
    words,
};
use crate::{
    state::{Action, Automation},
    view::Scene,
};

const WIDTH: i32 = 640;
const MIDDLE: i32 = 164;

impl Automation {
    pub(super) fn draw_as_list(&mut self, scene: &mut Scene) {
        let mut scroll = core::mem::take(&mut self.net.scroll);
        scene.scroll(self.net.area, WIDTH, &mut scroll, |scene, at| {
            match self.net.selected {
                Some(selected) => self.draw_parts(scene, at, selected),
                None => self.draw_rooms_as_list(scene, at),
            }
        });
        self.net.scroll = scroll;
    }

    fn draw_parts(&self, scene: &mut Scene, at: At, selected: u32) -> i32 {
        let net = &self.net.net;
        let clock = self.net.clock(self.now);
        let Some(card) = Card::new(net, selected, &clock) else {
            return 0;
        };
        let [left, right] = neighbors(net, selected);
        let mut flow = Flow::new(at);
        let what = &card.node.what;
        for (title, side, none) in [
            (words::before(what), left, words::NO_START),
            (words::after(what), right, words::NO_END),
        ] {
            let is_left = none == words::NO_START;
            if !is_left {
                flow.add(|at| {
                    let area = Rect::new(at.x, at.y, at.width, MIDDLE);
                    card.draw_selected(scene, area);
                    let action = Action::Net(Step::Select(selected));
                    scene.active(area, CARD_RADIUS, action);
                    MIDDLE
                });
                if self.net.explained.is_none() {
                    flow.near(|at| self.draw_sentence(scene, at, None));
                }
            }
            if title.is_empty() {
                continue;
            }
            flow.add(|at| scene.heading(at, 3, title));
            if side.is_empty() {
                flow.near(|at| scene.note(at, none));
            }
            for one in &side {
                flow.near(|at| self.draw_row(scene, at, one, is_left));
            }
        }
        flow.height()
    }

    /// A neighbor and the words of its connections, in the order of the sentence.
    fn draw_row(&self, scene: &mut Scene, at: At, one: &Neighbor, is_left: bool) -> i32 {
        let mut flow = Flow::new(at);
        if is_left {
            flow.near(|at| self.draw_entry(scene, at, one));
        }
        for &link in &one.links {
            flow.near(|at| self.draw_link_row(scene, at, link));
            if self.net.explained == Some(link) {
                flow.near(|at| {
                    let at = At::new(at.x + INSET, at.y, at.width - INSET);
                    self.draw_sentence(scene, at, Some(link))
                });
            }
        }
        if !is_left {
            flow.near(|at| self.draw_entry(scene, at, one));
        }
        flow.height()
    }

    fn draw_entry(&self, scene: &mut Scene, at: At, one: &Neighbor) -> i32 {
        let clock = self.net.clock(self.now);
        let Some(card) = Card::new(&self.net.net, one.node, &clock) else {
            return 0;
        };
        let area = Rect::new(at.x, at.y, at.width, ROW_WITH_DETAIL);
        let action = Action::Net(Step::Select(one.node));
        let is_itself = self.net.selected == Some(one.node);
        let look = Look {
            is_hovered: !is_itself && is_below(scene, action),
            ..Look::USUAL
        };
        card.draw(scene, area, look, one.leads_back, 0);
        if !is_itself {
            let is_thing = card.node.what.is_thing();
            let radius = if is_thing { RADIUS } else { area.height / 2 };
            scene.active(area, radius, action);
        }
        ROW_WITH_DETAIL
    }

    /// The action and its addition on one line.
    fn draw_link_row(&self, scene: &mut Scene, at: At, number: u32) -> i32 {
        let Some(link) = self.net.net.links().get(number as usize) else {
            return 0;
        };
        let clock = self.net.clock(self.now);
        let (x, y) = (at.x + INSET, at.y + (BODY.1 - SMALL.1) / 2);
        let does = words::does(&link.does);
        let width = scene.text((x, y), SMALL, Face::Bold, TEXT, &does);
        let below = words::below(link, &clock);
        let room = at.width - INSET - width - INSET;
        let below = scene.shortened(SMALL, Face::Regular, &below, room);
        let color = match link.state.mood() {
            Mood::Well => MUTED,
            mood => color(mood),
        };
        let place = (x + width + INSET, y);
        let below = scene.text(place, SMALL, Face::Regular, color, &below);
        let area = Rect::new(x - NEAR, at.y, width + INSET + below + 2 * NEAR, BODY.1);
        scene.active(area, NEAR, Action::Net(Step::Explain(number)));
        BODY.1
    }

    /// The whole net: the things of each room below each other.
    fn draw_rooms_as_list(&self, scene: &mut Scene, at: At) -> i32 {
        let net = &self.net.net;
        let clock = self.net.clock(self.now);
        let mut flow = Flow::new(at);
        for room in &self.net.whole.rooms {
            let spots = &self.net.whole.spots[room.spots.clone()];
            let mut things: alloc::vec::Vec<Card> = spots
                .iter()
                .filter_map(|spot| Card::new(net, spot.node, &clock))
                .filter(|card| card.node.what.is_thing())
                .collect();
            if things.is_empty() {
                continue;
            }
            things.sort_by(|one, two| net.compare(one.number, two.number));
            let name = room.name(net).unwrap_or(words::NO_ROOM);
            flow.add(|at| scene.heading(at, 3, name));
            for card in things {
                flow.near(|at| {
                    let area = Rect::new(at.x, at.y, at.width, ROW_WITH_DETAIL);
                    let action = Action::Net(Step::Select(card.number));
                    let look = Look {
                        is_hovered: is_below(scene, action),
                        ..Look::USUAL
                    };
                    card.draw(scene, area, look, None, 0);
                    scene.active(area, RADIUS, action);
                    ROW_WITH_DETAIL
                });
            }
        }
        flow.height()
    }
}
