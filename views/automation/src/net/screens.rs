//! Where a kept view of the rooms is shown: each EvolOS is a small screen, and a click says
//! what happens there. So far, there is only this one.
//! See docs/adr/0058-views-on-devices.md

use alloc::{format, string::String, vec::Vec};
use evolos_elements::{
    flow::{At, Flow},
    font::Face,
    layout::Size,
    paint::Rect,
    scene::{Button, Look},
    style::{
        BESIDE, BODY, BUTTON, CARD_RADIUS, EDGE, GAP, GROUND, HEADING, INSET, LINE, LIVING, MUTED,
        NEAR, RADIUS, RAISED, SMALL, STROKE, TEXT, WARM, WARM_GROUND,
    },
};
use evolos_protocol::Shown;

use super::{
    state::Step,
    view::{Pill, draw_pills},
};
use crate::{
    nets::About,
    state::{Action, Automation},
    view::{STRIP, Scene},
};

const TITLE: Size = Size(34, 42);
const LEFT: i32 = 36;
const SMALL_LEFT: i32 = 16;
const NARROW: i32 = 760;
const SCREEN: (i32, i32) = (214, 128);

const WHERE: &str = "Where should this view be shown?";
const THIS_ONE: &str = "This EvolOS";
const BACK: &str = "Back to the view";
const WHAT: &str = "What should happen on this EvolOS?";
const START: &str = "Start kiosk mode";
const SAVING: &str = "Saving the view...";
const NOT_SAVED: &str = "The view was not saved. Go back and try it again.";
const IN_MENU: &str = "It is in the menu, and its name opens it.";
const NOT_THERE: &str = "It is not in the menu here. You still find it in Automation under Now.";
const KIOSK: &str = "EvolOS starts into this view and shows nothing else: no chat and no menu. Only \
                     what you called harmless can be switched.";
const WAY_OUT: &str = "To end it, hold the screen for three seconds or press Escape three times.";
const WITH_PASSPHRASE: &str = "To end it, hold the screen for three seconds or press Escape three \
                               times. Then EvolOS asks for the passphrase of your keys.";

/// The choices, with what the small screen says about each one.
const CHOICES: [(Shown, &str, &str); 3] = [
    (Shown::Never, "Not in the menu", "Not in the menu"),
    (Shown::Automatic, "In the menu", "In the menu"),
    (Shown::Forced, "Kiosk mode", "Shows only this"),
];

/// What the program around the view knows about this EvolOS.
#[derive(Default)]
pub(crate) struct Own {
    /// What it does with the open view.
    shown: Shown,
    has_passphrase: bool,
    /// The person reads what kiosk mode means.
    pub is_asked: bool,
    /// Nothing but the open view is shown.
    pub is_kiosk: bool,
}

/// The button that takes the place of this one.
pub(super) fn step_of(shown: Shown) -> Step {
    match shown {
        Shown::Forced => Step::AskForKiosk,
        _ => Step::Assign(shown),
    }
}

impl Automation {
    /// The kept view that the page is about.
    pub fn view_on_screens(&self) -> Option<u32> {
        self.net.sight.of
    }

    pub fn set_own_screen(&mut self, shown: Shown, has_passphrase: bool) {
        (self.net.own.shown, self.net.own.has_passphrase) = (shown, has_passphrase);
    }

    pub(super) fn draw_screens(&mut self, scene: &mut Scene, whole: Rect) {
        let left = if whole.width < NARROW {
            SMALL_LEFT
        } else {
            LEFT
        };
        let width = whole.width - 2 * left;
        let mut scroll = core::mem::take(&mut self.net.list);
        scene.scroll(whole, width, &mut scroll, |scene, at| {
            let mut flow = Flow::new(At {
                y: at.y + STRIP,
                ..at
            });
            flow.add(|at| scene.paragraph((at.x, at.y), TITLE, Face::Bold, TEXT, WHERE, at.width));
            flow.near(|at| {
                let name = self.name_of_open_view();
                let name = scene.shortened(BODY, Face::Regular, &name, at.width);
                scene.text((at.x, at.y), BODY, Face::Regular, MUTED, &name);
                BODY.1
            });
            if self.view_on_screens().is_none() {
                let is_saving = self.nets.is_saving(About::View);
                let text = if is_saving { SAVING } else { NOT_SAVED };
                flow.add(|at| {
                    scene.paragraph((at.x, at.y), BODY, Face::Regular, TEXT, text, at.width)
                });
                return STRIP + flow.height();
            }
            flow.add(|at| self.draw_screen(scene, at));
            flow.add(|at| self.draw_choices(scene, at));
            STRIP + flow.height()
        });
        self.net.list = scroll;
        let back = Button::new(Some(Action::Net(Step::Back)), BACK, Look::Quiet);
        let own = scene.width_of(&back);
        let place = (STRIP - BUTTON) / 2;
        scene.buttons(At::new(whole.width - STRIP - own, place, own), &[back]);
    }

    fn chosen(&self) -> Shown {
        match (self.net.own.is_asked, self.net.own.shown) {
            (true, _) => Shown::Forced,
            // Here, the person who would put it into the menu is the one who decides.
            (_, Shown::Manual) => Shown::Never,
            (_, shown) => shown,
        }
    }

    fn draw_screen(&self, scene: &mut Scene, at: At) -> i32 {
        let chosen = self.chosen();
        let area = Rect::new(at.x, at.y, SCREEN.0, SCREEN.1);
        scene.fill(area, CARD_RADIUS, GROUND);
        scene.outline(area, CARD_RADIUS, LIVING, 2 * STROKE);
        draw_small(scene, area.grown(-NEAR), chosen);
        let state = CHOICES.iter().find(|one| one.0 == chosen);
        let state = state.map_or("", |one| one.2);
        let color = if chosen == Shown::Forced { WARM } else { MUTED };
        let mut y = area.bottom() + NEAR;
        for (size, face, color, text) in [
            (BODY, Face::Bold, TEXT, THIS_ONE),
            (SMALL, Face::Regular, color, state),
        ] {
            let own = scene.fonts.width(size.style(face), text) as i32;
            let x = at.x + (SCREEN.0 - own) / 2;
            scene.text((x, y), size, face, color, text);
            y += size.1;
        }
        y - at.y
    }

    fn draw_choices(&self, scene: &mut Scene, at: At) -> i32 {
        let inner = At::new(at.x + INSET, at.y + GAP, at.width - 2 * INSET);
        let height = scene.measure(|scene| self.write_choices(scene, inner)) + 2 * GAP;
        scene.fill(Rect::new(at.x, at.y, at.width, height), CARD_RADIUS, RAISED);
        self.write_choices(scene, inner);
        height
    }

    fn write_choices(&self, scene: &mut Scene, at: At) -> i32 {
        let chosen = self.chosen();
        let mut flow = Flow::new(at);
        let text = |scene: &mut Scene, at: At, color, text| {
            scene.paragraph((at.x, at.y), BODY, Face::Regular, color, text, at.width)
        };
        flow.add(|at| scene.paragraph((at.x, at.y), HEADING, Face::Bold, TEXT, WHAT, at.width));
        let pills = CHOICES.map(|(shown, label, _)| Pill {
            label: label.into(),
            action: Some(Action::Net(step_of(shown))),
            is_chosen: shown == chosen,
        });
        flow.add(|at| draw_pills(scene, at, &pills, false));
        flow.add(|at| {
            let about = match chosen {
                Shown::Never | Shown::Manual => NOT_THERE,
                Shown::Automatic => IN_MENU,
                Shown::Forced => KIOSK,
            };
            text(scene, at, TEXT, about)
        });
        if chosen == Shown::Forced {
            let out = match self.net.own.has_passphrase {
                true => WITH_PASSPHRASE,
                false => WAY_OUT,
            };
            flow.near(|at| text(scene, at, MUTED, out));
            let start = Some(Action::Net(Step::Assign(Shown::Forced)));
            let start = Button::new(start, START, Look::Strong);
            flow.add(|at| scene.buttons(at, &[start]));
        }
        flow.height()
    }

    fn name_of_open_view(&self) -> String {
        let name = self.name_of_sight();
        format!("\u{201c}{name}\u{201d}")
    }
}

/// What can be seen on that screen, without a word.
fn draw_small(scene: &mut Scene, area: Rect, shown: Shown) {
    let circle = |x: i32, y: i32, radius: i32| {
        Rect::new(
            area.x + x - radius,
            area.y + y - radius,
            2 * radius,
            2 * radius,
        )
    };
    if shown == Shown::Forced {
        scene.fill(Rect::new(area.x + NEAR, area.y + NEAR, 78, 7), 3, TEXT);
        let (left, right) = (area.width * 3 / 10, area.width * 2 / 3);
        let y = area.height * 3 / 5;
        for (x, radius, ground, edge) in [(left, 19, RAISED, EDGE), (right, 24, WARM_GROUND, WARM)]
        {
            scene.fill(circle(x, y, radius), radius, ground);
            scene.outline(circle(x, y, radius), radius, edge, STROKE);
        }
        return;
    }
    let menu = Rect::new(area.x, area.y, 64, area.height);
    scene.fill(menu, RADIUS, RAISED);
    let places: Vec<(i32, i32)> = (0..6)
        .map(|index| (19 + index % 2 * 26, 22 + index / 2 * 30))
        .collect();
    for (index, (x, y)) in places.into_iter().enumerate() {
        let place = circle(x, y, 9);
        if index == 3 && shown == Shown::Automatic {
            scene.fill(place, 9, WARM);
        } else {
            scene.outline(place, 9, LINE, STROKE);
        }
    }
    let line = Rect::new(
        menu.right() + 2 * BESIDE,
        area.bottom() - 2 * NEAR,
        area.width - menu.width - 3 * BESIDE,
        NEAR,
    );
    scene.outline(line, NEAR / 2, LINE, STROKE);
}
