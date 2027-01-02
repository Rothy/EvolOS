//! Below the sentence: which net and which view it is, what is left out, and how to keep
//! that. Whoever never asked for another view sees only what a click does.

use alloc::{string::String, vec::Vec};
use evolos_elements::{
    content::Tone,
    flow::At,
    font::Face,
    scene::{Button, Look},
    style::{BESIDE, BODY, BUTTON, MUTED, NEAR},
};

use super::{sight::is_everything, words};
use crate::{
    net::{
        state::Step,
        view::{Pill, draw_pills},
    },
    nets::About,
    state::{Action, Automation},
    view::Scene,
};

/// A longer name of a view is cut.
const NAME: i32 = 260;

impl Automation {
    /// Returns the height.
    pub(super) fn draw_about(&self, scene: &mut Scene, at: At, rooms: usize) -> i32 {
        if self.net.own.is_kiosk {
            let is_in_room = self.room_in_sight().is_some();
            let hint = is_in_room.then_some(words::HINT_IN_ROOM);
            return hint.map_or(0, |hint| {
                scene.paragraph((at.x, at.y), BODY, Face::Regular, MUTED, hint, at.width)
            });
        }
        let mut y = 0;
        if self.nets.len() > 1 {
            y += self.draw_nets(scene, at) + NEAR;
        }
        let pills = self.pills_of_views(scene);
        if !pills.is_empty() {
            let at = At { y: at.y + y, ..at };
            y += draw_pills(scene, at, &pills, false) + NEAR;
        }
        let at = At { y: at.y + y, ..at };
        y += match self.draw_sight(scene, at, pills.is_empty()) {
            0 => 0,
            height => height + NEAR,
        };
        if y > 0 {
            return y - NEAR;
        }
        let hint = match (self.room_in_sight(), rooms) {
            (Some(_), _) => words::HINT_IN_ROOM,
            (_, 0) => return 0,
            (_, 1) => words::HINT_ALONE,
            _ => words::HINT,
        };
        scene.paragraph((at.x, at.y), BODY, Face::Regular, MUTED, hint, at.width)
    }

    /// The kept views of this net, and the way back to everything.
    fn pills_of_views(&self, scene: &mut Scene) -> Vec<Pill> {
        let sight = &self.net.sight;
        let own = self.nets.views();
        let own: Vec<_> = own.filter(|(_, view)| view.net == sight.view.net).collect();
        if own.is_empty() {
            return Vec::new();
        }
        let mut pills = Vec::from([Pill {
            label: words::EVERYTHING.into(),
            action: Some(Action::Net(Step::Show(None))),
            is_chosen: sight.of.is_none() && is_everything(&sight.view),
        }]);
        pills.extend(own.into_iter().map(|(number, view)| Pill {
            label: scene.shortened(BODY, Face::Bold, &self.name_of_view(view), NAME),
            action: Some(Action::Net(Step::Show(Some(number)))),
            is_chosen: sight.of == Some(number),
        }));
        pills
    }

    /// What is shown if that is not everything, and the buttons to keep it.
    fn draw_sight(&self, scene: &mut Scene, at: At, is_alone: bool) -> i32 {
        let sight = &self.net.sight;
        let is_kept = self.kept_view() == Some(&sight.view);
        if is_everything(&sight.view) && sight.of.is_none() {
            return 0;
        }
        let may = self.may_keep_view();
        let button = |step, label, look| Button::new(Some(Action::Net(step)), label, look);
        let mut buttons: Vec<Button<Action>> = Vec::new();
        if may && is_kept {
            buttons.push(button(Step::Screens, words::WHERE, Look::Outlined));
            buttons.push(button(Step::Drop, words::DROP, Look::Quiet));
        } else if may {
            buttons.push(button(Step::Keep, words::KEEP, Look::Outlined));
        }
        // The first one of the kept views does the same.
        if is_alone {
            buttons.push(button(
                Step::Show(None),
                words::SHOW_EVERYTHING,
                Look::Quiet,
            ));
        }
        let text = if self.nets.is_saving(About::View) {
            String::from(words::KEEPING)
        } else {
            self.about_sight()
        };
        let own: i32 = buttons.iter().map(|one| scene.width_of(one) + BESIDE).sum();
        let style = BODY.style(Face::Regular);
        let long = scene.fonts.width(style, &text) as i32 + 1;
        let mut y = 0;
        if text.is_empty() {
            y += scene.buttons(at, &buttons);
        } else if long + BESIDE + own <= at.width {
            let line = at.y + (BUTTON - BODY.1) / 2;
            scene.text((at.x, line), BODY, Face::Regular, MUTED, &text);
            let place = At::new(at.x + long + BESIDE, at.y, own);
            scene.buttons(place, &buttons);
            y += BUTTON;
        } else {
            let place = (at.x, at.y);
            y += scene.paragraph(place, BODY, Face::Regular, MUTED, &text, at.width);
            if !buttons.is_empty() {
                let at = At {
                    y: at.y + y + NEAR,
                    ..at
                };
                y += NEAR + scene.buttons(at, &buttons);
            }
        }
        if self.nets.is_not_saved(About::View) {
            let at = At {
                y: at.y + y + NEAR,
                ..at
            };
            y += NEAR + scene.alert(at, Tone::Warning, words::NOT_KEPT, words::TRY_AGAIN);
        }
        y
    }
}
