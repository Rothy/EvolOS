//! Kiosk mode: one kept view and nothing else, for a screen that everybody passes. Nothing
//! here leads to another page, and only what a person called harmless can be switched.
//! See docs/adr/0058-views-on-devices.md

use alloc::vec::Vec;
use evolos_elements::{
    flow::At,
    font::{Face, Fonts},
    paint::{Item, Rect},
    style::{GROUND, TEXT},
};

use super::{
    draw::{LEFT, SAID},
    words,
};
use crate::{
    net::state::{Page, Step},
    state::{Action, Automation},
    view::Scene,
};

impl Automation {
    /// Shows only the kept view with this number from now on, or everything again.
    pub fn set_kiosk(&mut self, view: Option<u32>) {
        let was_kiosk = core::mem::replace(&mut self.net.own.is_kiosk, view.is_some());
        let Some(number) = view else {
            if was_kiosk {
                self.act(Action::Close);
            }
            return;
        };
        let is_open = self.net.page == Page::Now && self.net.sight.came == Some(number);
        if !is_open && self.nets.view(number).is_some() {
            self.leave_focus();
            self.open_room_view(number);
        }
    }

    /// Whether this can be done in kiosk mode: to switch something, and to look at one room.
    pub fn is_for_kiosk(&self, action: Action) -> bool {
        match action {
            Action::Switch(..) | Action::Net(Step::Node(_)) => true,
            Action::Net(Step::Back) => self.net.shows_place(),
            _ => false,
        }
    }

    /// Whether the person looks at one room, which the next one does not want to see.
    pub fn is_away_in_kiosk(&self) -> bool {
        self.net.shows_place() || self.focus.is_some()
    }

    /// Shows the whole view again, for whoever comes next.
    pub fn begin_kiosk_anew(&mut self) {
        self.leave_focus();
        let came = self.net.sight.came;
        if came.is_some() {
            self.act(Action::Net(Step::Show(came)));
        }
    }

    pub fn view_kiosk(&mut self, fonts: &mut Fonts, size: (i32, i32)) -> Vec<Item> {
        if self.net.page == Page::Now && self.net.sight.came.is_some() && !self.is_empty() {
            return self.view(fonts, size);
        }
        // After a start, the view and its things are not here yet.
        let whole = Rect::new(0, 0, size.0, size.1);
        let mut scene = Scene::new(fonts, whole);
        scene.fill(whole, 0, GROUND);
        let at = At::new(LEFT, LEFT, whole.width - 2 * LEFT);
        let text = words::WAITS;
        let size = SAID[1];
        scene.paragraph((at.x, at.y), size, Face::Bold, TEXT, text, at.width);
        let drawn = scene.finish();
        (self.hits, self.stops) = (drawn.hits, drawn.stops);
        drawn.items
    }
}
