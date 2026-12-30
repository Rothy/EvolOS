//! Arranges the net on the screen: the buttons, what is away, and the selected node
//! between its neighbors.

use alloc::vec::Vec;
use evolos_elements::{
    content::Tone,
    flow::{At, Flow},
    font::Face,
    icon::Icon,
    paint::Rect,
    scene::{Button, Look as ButtonLook},
    style::{
        APART, BESIDE, BODY, BUTTON, CARD_RADIUS, HEADING, MARGIN, MUTED, NEAR, PINK, RADIUS,
        SMALL, STROKE, TEXT,
    },
};

use super::{
    columns::{Columns, Frame, LEAST, Placed, arrange},
    model::{Does, What},
    nodes::{Card, Look, color, draw_way, line_color, weaker},
    state::{Form, OPEN, Step},
    words,
};
use crate::{
    state::{Action, Automation},
    view::Scene,
};

/// The upper edge of the buttons, as of the one that closes the view.
const TOP: i32 = 12;
/// Room for a sentence of two lines and a note, so that nothing moves when they
/// come and go.
const FOOT: i32 = 2 * BODY.1 + 2 * SMALL.1 + NEAR + 2 * TOP;
/// A lower window has no room for a picture.
const LOWEST: i32 = 440;
/// The title of a column with the gap below it.
const TITLE: i32 = SMALL.1 + BESIDE;
/// The lines go straight for a moment where they meet.
const STUB: i32 = 16;

impl Automation {
    pub(crate) fn draw_net(&mut self, scene: &mut Scene, whole: Rect) {
        self.refresh_net();
        // The old numbers would be wrong.
        (scene.focus, scene.hover, scene.pressed) = (self.focus, self.hover, self.pressed);
        let is_small = whole.width < LEAST + 2 * MARGIN || whole.height < LOWEST;
        self.net.form = match self.net.selected {
            _ if is_small => Form::List,
            Some(_) => Form::Columns,
            None => Form::Picture,
        };
        if self.net.net.nodes().is_empty() {
            let width = 480.min(whole.width - 2 * MARGIN).max(1);
            let at = At::new((whole.width - width) / 2, whole.height * 3 / 10, width);
            let back = to_list(ButtonLook::Outlined);
            let (title, text) = words::NOTHING;
            scene.empty(at, title, text, &[back]);
            return;
        }
        let top = self.draw_head(scene, whole);
        let foot = if is_small { 0 } else { FOOT };
        let height = (whole.height - top - foot).max(BUTTON);
        self.net.area = Rect::new(0, top, whole.width, height);
        match (self.net.form, self.net.selected) {
            (Form::Columns, Some(selected)) => self.draw_columns(scene, selected),
            (Form::Columns | Form::Picture, _) => self.draw_picture(scene),
            (Form::List, _) => self.draw_as_list(scene),
        }
        if !is_small {
            let y = self.net.area.bottom();
            self.draw_foot(scene, Rect::new(MARGIN, y, whole.width - 2 * MARGIN, FOOT));
        }
    }

    /// Returns where the net begins.
    fn draw_head(&self, scene: &mut Scene, whole: Rect) -> i32 {
        let is_picture = self.net.form == Form::Picture;
        let mut buttons = Vec::from([to_list(ButtonLook::Outlined)]);
        let outlined = |step, label| {
            let action = Some(Action::Net(step));
            Button::new(action, label, ButtonLook::Outlined)
        };
        if self.net.selected.is_some() && self.net.has_several() {
            buttons.push(outlined(Step::ToWhole, words::TO_WHOLE));
        }
        if is_picture {
            let (camera, area) = (&self.net.camera, self.net.area);
            // Before the first picture, all is shown.
            let is_new = area.is_empty();
            let only_if = |can: bool, step| can.then_some(Action::Net(step));
            let closer = only_if(is_new || camera.can_come_closer(), Step::Closer);
            let farther = only_if(!is_new && camera.can_go_farther(), Step::Farther);
            let look = ButtonLook::Outlined;
            buttons.push(Button::new(closer, words::CLOSER, look).icon(Icon::Plus));
            buttons.push(Button::new(farther, words::FARTHER, look).icon(Icon::Minus));
            buttons.push(Button::new(
                only_if(!is_new && camera.can_go_farther(), Step::ShowAll),
                words::SHOW_ALL,
                look,
            ));
        }
        let title = scene.fonts.width(HEADING.style(Face::Bold), words::TITLE) as i32 + 1;
        let place = (MARGIN, TOP + (BUTTON - HEADING.1) / 2);
        scene.text(place, HEADING, Face::Bold, TEXT, words::TITLE);
        // Beside the title, but not below the button that closes the view.
        let widths = buttons.iter().map(|one| scene.width_of(one) + BESIDE);
        let all: i32 = widths.sum();
        let beside = MARGIN + title + APART;
        let close = whole.width - TOP - BUTTON - BESIDE;
        let mut flow = Flow::new(At::new(MARGIN, TOP, whole.width - 2 * MARGIN));
        if beside + all <= close {
            scene.buttons(At::new(beside, TOP, close - beside), &buttons);
            flow.add(|_| BUTTON);
        } else {
            flow.add(|_| BUTTON);
            flow.near(|at| scene.buttons(at, &buttons));
        }
        let clock = self.net.clock(self.now);
        for away in &self.net.net.away {
            let text = words::away(away, &clock);
            flow.near(|at| scene.alert(at, Tone::Danger, "", &text));
        }
        TOP + flow.height() + NEAR
    }

    fn draw_columns(&mut self, scene: &mut Scene, selected: u32) {
        let area = self.net.area;
        let mut scroll = core::mem::take(&mut self.net.scroll);
        let shown = Rect::new(area.x, area.y + TITLE, area.width, area.height - TITLE);
        let mut places = None;
        scene.scroll(shown, area.width, &mut scroll, |scene, at| {
            let frame = Frame {
                x: at.x,
                y: at.y,
                width: at.width,
                shown,
            };
            let columns = arrange(&self.net.net, selected, frame);
            // The titles stand right above the columns, and stay when these scroll.
            let above = |side: &[Placed]| {
                let first = side.first().map_or(columns.middle.y, |one| one.area.y);
                (first - TITLE).max(area.y)
            };
            let (left, right) = columns.edges;
            places = Some([(left, above(&columns.left)), (right, above(&columns.right))]);
            self.draw_lines(scene, &columns);
            for (side, is_left) in [(&columns.left, true), (&columns.right, false)] {
                for one in side {
                    self.draw_neighbor(scene, one, is_left);
                }
            }
            self.draw_middle(scene, selected, columns.middle);
            columns.height
        });
        self.net.scroll = scroll;
        let Some(([left, right], node)) = places.zip(self.net.net.node(selected)) else {
            return;
        };
        let (left_title, right_title) = (words::before(&node.what), words::after(&node.what));
        let net = &self.net.net;
        let is_first = net.links_to(selected).is_empty();
        let is_last = net.links_from(selected).is_empty();
        for (place, title, none) in [
            (left, left_title, is_first.then_some(words::NO_START)),
            (right, right_title, is_last.then_some(words::NO_END)),
        ] {
            if !title.is_empty() {
                let text = none.unwrap_or(title);
                scene.text(place, SMALL, Face::Regular, MUTED, text);
            }
        }
    }

    fn draw_middle(&self, scene: &mut Scene, selected: u32, area: Rect) {
        let clock = self.net.clock(self.now);
        let Some(card) = Card::new(&self.net.net, selected, &clock) else {
            return;
        };
        card.draw_selected(scene, area);
        // The keyboard starts from here to both sides.
        scene.active(area, CARD_RADIUS, Action::Net(Step::Select(selected)));
    }

    fn is_aside(&self, links: &[u32]) -> bool {
        let explained = self.net.explained;
        explained.is_some_and(|link| !links.contains(&link))
    }

    fn draw_neighbor(&self, scene: &mut Scene, one: &Placed, is_left: bool) {
        let clock = self.net.clock(self.now);
        let neighbor = &one.neighbor;
        let Some(card) = Card::new(&self.net.net, neighbor.node, &clock) else {
            return;
        };
        let action = Action::Net(Step::Select(neighbor.node));
        let mut look = Look {
            is_aside: self.is_aside(&neighbor.links),
            ..Look::USUAL
        };
        // The same action is in the middle already.
        let is_itself = Some(neighbor.node) == self.net.selected;
        if !is_itself {
            look.is_hovered = is_below(scene, action);
        }
        let is_start = matches!(card.node.what, What::Start(_));
        let others = self.net.net.links_from(neighbor.node).len();
        let more = if is_start && is_left {
            others.saturating_sub(neighbor.links.len())
        } else {
            0
        };
        card.draw(scene, one.area, look, neighbor.leads_back, more);
        let draw_words = |scene: &mut Scene| {
            for (&link, words) in neighbor.links.iter().zip(&one.words) {
                self.draw_link_words(scene, link, *words);
            }
        };
        // The keyboard goes from left to right, like the sentence.
        if !is_left {
            draw_words(scene);
        }
        if !is_itself {
            let radius = if card.node.what.is_thing() {
                RADIUS
            } else {
                one.area.height / 2
            };
            scene.active(one.area, radius, action);
        }
        if is_left {
            draw_words(scene);
        }
    }

    /// The action stands above the line and the addition below it.
    fn draw_link_words(&self, scene: &mut Scene, number: u32, area: Rect) {
        let Some(link) = self.net.net.links().get(number as usize) else {
            return;
        };
        let action = Action::Net(Step::Explain(number));
        let is_bright = is_below(scene, action) || self.net.explained == Some(number);
        let middle = area.y + area.height / 2;
        let clock = self.net.clock(self.now);
        let below = words::below(link, &clock);
        let opacity = if self.is_aside(&[number]) { 0.4 } else { 1.0 };
        weaker(scene, opacity, |scene| {
            let does = words::does(&link.does);
            let does = scene.shortened(SMALL, Face::Bold, &does, area.width);
            let face = if is_bright { Face::Bold } else { Face::Regular };
            let place = (area.x, middle - SMALL.1 - 1);
            scene.text(place, SMALL, face, TEXT, &does);
            let below = scene.shortened(SMALL, Face::Regular, &below, area.width);
            let color = match link.state.mood() {
                super::Mood::Well => MUTED,
                mood => color(mood),
            };
            scene.text((area.x, middle + 2), SMALL, Face::Regular, color, &below);
        });
        let around = Rect::new(area.x - 4, area.y, area.width + 4, area.height);
        scene.active(around, NEAR, action);
    }

    fn draw_lines(&self, scene: &mut Scene, columns: &Columns) {
        let middle = columns.middle;
        for (side, is_left) in [(&columns.left, true), (&columns.right, false)] {
            let count: usize = side.iter().map(|one| one.words.len()).sum();
            let all = side.iter().flat_map(|one| {
                let links = one.neighbor.links.iter().zip(&one.words);
                links.map(move |(link, words)| (one, *link, *words))
            });
            // The one that is meant lies above the others.
            for wants_explained in [false, true] {
                for (index, (one, number, words)) in all.clone().enumerate() {
                    let is_explained = self.net.explained == Some(number);
                    if is_explained != wants_explained {
                        continue;
                    }
                    let y = words.y + words.height / 2;
                    let port = (index as i32 * 2 + 1) * middle.height / (2 * count as i32);
                    let port = middle.y + port;
                    let way = if is_left {
                        [
                            (one.area.right(), y),
                            (words.right(), y),
                            (middle.x - STUB, port),
                            (middle.x - 1, port),
                        ]
                    } else {
                        [
                            (middle.right(), port),
                            (words.x - BESIDE, y),
                            (one.area.x - STUB, y),
                            (one.area.x - 1, y),
                        ]
                    };
                    self.draw_link(scene, number, &way);
                }
            }
        }
    }

    fn draw_link(&self, scene: &mut Scene, number: u32, way: &[(i32, i32)]) {
        let net = &self.net.net;
        let Some(link) = net.links().get(number as usize) else {
            return;
        };
        let is_explained = self.net.explained == Some(number);
        let color = if is_explained {
            PINK
        } else {
            line_color(net, link)
        };
        let opacity = if self.is_aside(&[number]) { 0.5 } else { 1.0 };
        weaker(scene, opacity, |scene| {
            draw_way(scene, way, (STROKE, color), link.system.is_some());
        });
    }

    /// What the selected connection means, or what a person can do here.
    fn draw_foot(&self, scene: &mut Scene, area: Rect) {
        let at = At::new(area.x, area.y + TOP, area.width.min(900));
        let mut flow = Flow::new(at);
        let hint = match self.net.form {
            Form::Picture => words::HOW_TO_MOVE,
            Form::Columns | Form::List => words::HOW_TO_WALK,
        };
        if self.net.form == Form::Columns {
            flow.add(|at| self.draw_sentence(scene, at, self.net.explained));
        }
        flow.near(|at| scene.note(at, hint));
    }

    /// The whole automation of a connection. Without one, the sentence that holds for
    /// all connections of the selected node. Returns the height.
    pub(super) fn draw_sentence(&self, scene: &mut Scene, at: At, link: Option<u32>) -> i32 {
        let net = &self.net.net;
        let link = link.or_else(|| {
            let selected = self.net.selected?;
            let to = net.links_to(selected).iter();
            let all = to.chain(net.links_from(selected)).copied();
            // What belongs to a group is no automation.
            let is_automation = |link: &u32| net.links()[*link as usize].does != Does::BelongsTo;
            let any = all.clone().next();
            let mut all = all.filter(is_automation);
            let first = all.next().or(any)?;
            let sentence = |link: u32| &net.links()[link as usize].sentence;
            all.all(|link| sentence(link) == sentence(first))
                .then_some(first)
        });
        let Some(link) = link.and_then(|link| net.links().get(link as usize)) else {
            return 0;
        };
        let mut flow = Flow::new(at);
        flow.add(|at| scene.body(at, &link.sentence));
        if let Some(system) = &link.system {
            flow.near(|at| scene.note(at, &words::of_system(system)));
        }
        flow.height()
    }

    /// Whether a room of the whole net is open.
    pub(super) fn is_open_at(&self) -> bool {
        self.net.camera.zoom >= OPEN
    }
}

pub(super) fn to_list<'a>(look: ButtonLook) -> Button<'a, Action> {
    let action = Some(Action::Net(Step::ToList));
    Button::new(action, words::TO_LIST, look).icon(Icon::Left)
}

/// Whether the pointer is on something that is drawn later.
pub(super) fn is_below(scene: &Scene, action: Action) -> bool {
    scene.hover == Some(action) && scene.pressed.is_none_or(|pressed| pressed == action)
}
