//! Shows the net in a small window: a sentence for each automation, below its room.

use core::{cell::Cell, mem::take};
use evolos_elements::{
    flow::{At, Flow},
    font::Face,
    paint::Rect,
    scene::{Button, Look},
    style::{BESIDE, BODY, CARD_RADIUS, GAP, HEADING, LINE, MARGIN, NEAR, PINK, STROKE},
};

use evolos_setup::key_of;

use super::{
    editor::{centered_buttons, color_of},
    now::NOW,
    state::Step,
    view::{EDGES, draw_pills},
    words,
};
use crate::{
    state::{Action, Automation},
    view::{STRIP, Scene, is_seen},
};

const ROW: i32 = 40;

impl Automation {
    pub(super) fn draw_net_list(&mut self, scene: &mut Scene, whole: Rect) {
        let mut scroll = take(&mut self.net.list);
        // The nets stay, beside the button that closes.
        let room = (whole.width - STRIP - MARGIN).max(1);
        let head = self.draw_nets(scene, At::new(MARGIN, EDGES, room)) + EDGES;
        let whole = Rect::new(whole.x, head, whole.width, (whole.height - head).max(0));
        let mut draft = self.draft_taken();
        let width = whole.width - 2 * MARGIN;
        let meant = self.net.meant();
        let source = match meant[..] {
            [path] if draft.is_none() => Some(self.net.model.paths[path].source),
            _ => None,
        };
        let now = source.map(|source| (key_of(&source), whole.height));
        // A model or somebody else can have selected what is far below.
        let is_new = now.is_some() && self.net.in_sight != now;
        self.net.in_sight = now;
        let card = Cell::new(None);
        let mut draw = |scene: &mut Scene, at: At| {
            let mut flow = Flow::new(at);
            flow.add(|at| {
                let ways = [
                    (Step::Now, NOW),
                    (Step::Things, words::THINGS),
                    (Step::Devices, words::DEVICES),
                ];
                let ways = ways.map(|(step, label)| {
                    Button::new(Some(Action::Net(step)), label, Look::Outlined)
                });
                scene.buttons(at, &ways)
            });
            flow.add(|at| self.draw_notice(scene, at));
            if let Some(draft) = &mut draft {
                flow.add(|at| self.draw_small_draft(scene, at, draft));
                return flow.height();
            }
            // What is selected stands below with its room.
            if meant.is_empty() {
                flow.add(|at| self.draw_meant(scene, at));
            } else {
                flow.add(|at| centered_buttons(scene, at, &[self.new_button()]));
            }
            flow.add(|at| {
                let mut flow = Flow::new(at);
                // The name of the net stands above, and alone it is no choice.
                for pills in self.filters().into_iter().filter(|pills| pills.len() > 1) {
                    flow.near(|at| draw_pills(scene, at, &pills, false));
                }
                flow.height()
            });
            flow.add(|at| self.draw_sentences(scene, at, &card));
            flow.height()
        };
        if is_new {
            let height = scene.measure(|scene| draw(scene, At::new(MARGIN, 0, width)));
            scroll.fit(height + 2 * MARGIN, whole);
            let (top, bottom) = card.get().unwrap_or_default();
            if top < scroll.top || bottom > scroll.top + whole.height - 2 * MARGIN {
                scroll.top = (top - BESIDE).clamp(0, scroll.limit);
            }
        }
        scene.scroll(whole, width, &mut scroll, draw);
        if draft.is_some() {
            self.net.draft = draft;
        }
        self.net.list = scroll;
    }

    /// Room by room. The one that a person has picked says more.
    fn draw_sentences(&self, scene: &mut Scene, at: At, card: &Cell<Option<(i32, i32)>>) -> i32 {
        let model = &self.net.model;
        let meant = self.net.meant();
        let mut y = at.y;
        for (number, place) in model.places.iter().enumerate() {
            let paths = model.paths.iter().enumerate();
            let mut paths = paths
                .filter(|(_, path)| path.place == number && self.net.shows(path))
                .peekable();
            if paths.peek().is_none() {
                continue;
            }
            y += if y > at.y { GAP } else { 0 };
            if is_seen(scene, Rect::new(at.x, y, at.width, HEADING.1)) {
                let name = words::capital(&place.name);
                let name = scene.shortened(BODY, Face::Bold, &name, at.width);
                let color = color_of(place.is_red);
                scene.text((at.x, y), BODY, Face::Bold, color, &name);
            }
            y += BODY.1 + NEAR;
            for (index, path) in paths {
                if meant[..] != [index] {
                    self.draw_row(scene, Rect::new(at.x, y, at.width, ROW), path);
                    y += ROW;
                    continue;
                }
                let inner = At::new(at.x + BESIDE, y + BESIDE, at.width - 2 * BESIDE);
                let height = self.draw_path(scene, inner, path, false) + 2 * BESIDE;
                let area = Rect::new(at.x, y, at.width, height);
                scene.outline(area, CARD_RADIUS, PINK, STROKE);
                card.set(Some((y, y + height)));
                y += height;
            }
            scene.fill(Rect::new(at.x, y, at.width, 1), 0, LINE);
        }
        y - at.y
    }
}
