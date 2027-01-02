//! Arranges the page of the net: the nets and the ways to the other pages, what a person
//! wants to see of it, the net itself, and the sentence below it.

use alloc::{string::String, vec::Vec};
use evolos_elements::{
    flow::At,
    font::Face,
    icon::Icon,
    paint::Rect,
    scene::{Button, Look},
    select::Choice,
    style::{BESIDE, BODY, BUTTON, EDGE, INSET, MUTED, NEAR, ON_PINK, RAISED_MORE, STROKE, TEXT},
};
use evolos_protocol::MAX_NETS;

use super::{
    kind::Kind,
    model::{End, Path},
    now::NOW,
    state::{Page, Step},
    words,
};
use crate::{
    state::{Action, Automation},
    view::{STRIP, Scene},
};

/// In a smaller window, the net is a list.
const LEAST: (i32, i32) = (760, 620);
/// The least room between the filters and the sentence.
const LEAST_NET: i32 = 110;
const PILL: i32 = 32;
pub(super) const EDGES: i32 = 12;
/// A longer name of a net is cut.
const TAB: i32 = 200;

impl Automation {
    pub(crate) fn draw_net(&mut self, scene: &mut Scene, whole: Rect) {
        self.refresh_net();
        if self.net.page == Page::Devices {
            self.net.foot_height = 0;
            return self.draw_devices(scene, whole);
        }
        if self.net.page == Page::Now {
            self.net.foot_height = 0;
            return self.draw_now(scene, whole);
        }
        if self.net.page == Page::Screens {
            self.net.foot_height = 0;
            return self.draw_screens(scene, whole);
        }
        self.net.is_small = whole.width < LEAST.0 || whole.height < LEAST.1;
        if self.net.is_small {
            self.net.foot_height = 0;
            return self.draw_net_list(scene, whole);
        }
        let mut y = EDGES;
        y += self.draw_head(scene, At::new(EDGES, y, whole.width - 2 * EDGES)) + NEAR;
        let at = At::new(EDGES, y, whole.width - 2 * EDGES);
        let notice = self.draw_notice(scene, at);
        y += if notice > 0 { notice + BESIDE } else { NEAR };
        // The choices of a draft need the room, and it is shown whatever the filters say.
        if self.draft().is_none_or(|draft| draft.open.is_none()) {
            y += self.draw_filters(scene, At::new(0, y, whole.width)) + NEAR;
        }
        let foot = self.foot_of(scene, whole);
        let foot = foot.min(whole.height - y - LEAST_NET);
        self.net.foot_height = foot;
        let area = Rect::new(0, y, whole.width, whole.height - y - foot);
        self.draw_picture(scene, area);
        self.draw_foot(scene, Rect::new(0, area.bottom(), whole.width, foot));
        self.draw_ways(scene, whole);
    }

    /// The buttons to the other pages. The keyboard comes to them after the net, like to
    /// the button that closes.
    fn ways() -> [Button<'static, Action>; 3] {
        [
            (Step::Now, NOW),
            (Step::Things, words::THINGS),
            (Step::Devices, words::DEVICES),
        ]
        .map(|(step, label)| Button::new(Some(Action::Net(step)), label, Look::Quiet))
    }

    pub(super) fn draw_ways(&self, scene: &mut Scene, whole: Rect) {
        let own = Self::width_of_ways(scene);
        let x = whole.width - STRIP - own;
        scene.buttons(At::new(x, EDGES, own), &Self::ways());
    }

    /// In one line.
    fn width_of_ways(scene: &mut Scene) -> i32 {
        let ways = Self::ways();
        let widths = ways.iter().map(|one| scene.width_of(one) + BESIDE);
        widths.sum::<i32>() - BESIDE
    }

    /// The nets, and the way to a new one.
    fn draw_head(&self, scene: &mut Scene, at: At) -> i32 {
        let room = at.width - Self::width_of_ways(scene) - STRIP - BESIDE;
        self.draw_nets(scene, At::new(at.x, at.y, room))
    }

    pub(super) fn draw_nets(&self, scene: &mut Scene, at: At) -> i32 {
        let may = self.may_change_groups() && self.nets.len() < MAX_NETS;
        let new = may.then_some(Action::Net(Step::NewNet));
        let new = Button::new(new, "", Look::Quiet).icon(Icon::Plus);
        let open = self.nets.open().map(|(number, _)| number);
        if self.nets.len() < 2 {
            // Whoever has only one does not need to think about it.
            let name = scene.shortened(BODY, Face::Bold, self.nets.name(), TAB);
            let place = (at.x + BESIDE, at.y + (BUTTON - BODY.1) / 2);
            let width = scene.text(place, BODY, Face::Bold, MUTED, &name);
            if self.nets.len() > 0 {
                let at = At::new(place.0 + width + NEAR, at.y, BUTTON);
                scene.buttons(at, &[new]);
            }
            return BUTTON + NEAR;
        }
        let names: Vec<(u32, String)> = self
            .nets
            .all()
            .map(|(number, net)| {
                let name = scene.shortened(BODY, Face::Bold, &net.name, TAB);
                (number, name)
            })
            .collect();
        let choices: Vec<Choice<Action>> = names
            .iter()
            .map(|(number, name)| Choice::new(name, Some(Action::Net(Step::Net(*number)))))
            .collect();
        let selected = names.iter().position(|(number, _)| Some(*number) == open);
        let mut own = 0;
        for (_, name) in &names {
            let width = scene.fonts.width(BODY.style(Face::Bold), name) as i32;
            own += width + 1 + 2 * INSET;
        }
        let own = own.min(at.width - BUTTON - NEAR);
        let height = scene.tabs(At::new(at.x, at.y, own), &choices, selected.unwrap_or(0));
        scene.buttons(At::new(at.x + own + NEAR, at.y, BUTTON), &[new]);
        height
    }

    /// Above each column, what it can show. Returns the height.
    fn draw_filters(&self, scene: &mut Scene, at: At) -> i32 {
        let columns = [(170, 320), (500, 320), (830, 320)];
        let mut height = PILL;
        for (pills, (middle, width)) in self.filters().into_iter().zip(columns) {
            let width = at.width * width / 1000;
            let x = at.x + at.width * middle / 1000 - width / 2;
            height = draw_pills(scene, At::new(x, at.y, width), &pills, true).max(height);
        }
        height
    }

    /// Only what has something behind it.
    pub(super) fn filters(&self) -> [Vec<Pill>; 3] {
        let (net, model) = (&self.net, &self.net.model);
        let kinds = |ends: &[End], of: fn(&Path) -> usize, chosen: Option<Kind>| {
            let mut kinds: Vec<Kind> = model.paths.iter().map(|path| ends[of(path)].kind).collect();
            if net.place.is_some() {
                kinds.extend(ends.iter().map(|end| end.kind));
            }
            kinds.extend(chosen);
            kinds.sort_unstable();
            kinds.dedup();
            kinds
        };
        let pills = |kinds: Vec<Kind>, chosen: Option<Kind>, step: fn(Option<Kind>) -> Step| {
            if kinds.len() < 2 && chosen.is_none() {
                return Vec::new();
            }
            let all = kinds.into_iter().map(Some);
            let all = [None].into_iter().chain(all);
            let all = all.map(|kind| Pill {
                label: kind.map_or(words::EVERYTHING, words::kind).into(),
                action: Some(Action::Net(step(kind))),
                is_chosen: kind == chosen,
            });
            all.collect()
        };
        let place = net.place.as_ref().and_then(|key| model.place(key));
        // Whoever looks at the whole net reads its name here.
        let mut places = Vec::from([Pill {
            label: self.nets.name().into(),
            action: Some(Action::Net(Step::Everywhere)),
            is_chosen: place.is_none(),
        }]);
        if let Some(place) = place {
            let place = &model.places[place];
            places.push(Pill {
                label: words::capital(&place.name),
                // The room itself takes it back.
                action: None,
                is_chosen: true,
            });
        }
        [
            pills(
                kinds(&model.starts, |path| path.start, net.starts),
                net.starts,
                Step::Starts,
            ),
            places,
            pills(
                kinds(&model.effects, |path| path.effect, net.effects),
                net.effects,
                Step::Effects,
            ),
        ]
    }
}

/// One choice of a filter.
pub(super) struct Pill {
    pub label: String,
    pub action: Option<Action>,
    pub is_chosen: bool,
}

/// In the middle or from the left. Returns the height.
pub(super) fn draw_pills(scene: &mut Scene, at: At, pills: &[Pill], is_centered: bool) -> i32 {
    let mut lines: Vec<(i32, Vec<(i32, &Pill)>)> = Vec::new();
    for pill in pills {
        let own = scene.fonts.width(BODY.style(Face::Bold), &pill.label) as i32;
        let own = (own + 1 + 2 * INSET).min(at.width);
        match lines.last_mut() {
            Some((width, line)) if *width + NEAR + own <= at.width => {
                *width += NEAR + own;
                line.push((own, pill));
            }
            _ => lines.push((own, Vec::from([(own, pill)]))),
        }
    }
    let mut y = at.y;
    for (width, line) in &lines {
        let mut x = at.x
            + if is_centered {
                (at.width - width) / 2
            } else {
                0
            };
        for (own, pill) in line {
            draw_pill(scene, Rect::new(x, y, *own, PILL), pill);
            x += own + NEAR;
        }
        y += PILL + NEAR;
    }
    (y - at.y - NEAR).max(0)
}

fn draw_pill(scene: &mut Scene, area: Rect, pill: &Pill) {
    let radius = PILL / 2;
    let is_hovered = pill
        .action
        .is_some_and(|action| scene.active(area, radius, action));
    let (color, face) = if pill.is_chosen {
        scene.fill(area, radius, TEXT);
        (ON_PINK, Face::Bold)
    } else {
        if is_hovered {
            scene.fill(area, radius, RAISED_MORE);
        }
        scene.outline(area, radius, EDGE, STROKE / 2);
        (TEXT, Face::Regular)
    };
    let label = scene.shortened(BODY, face, &pill.label, area.width - 2 * INSET + 2);
    let own = scene.fonts.width(BODY.style(face), &label) as i32;
    let place = (
        area.x + (area.width - own) / 2,
        area.y + (PILL - BODY.1) / 2,
    );
    scene.text(place, BODY, face, color, &label);
}
