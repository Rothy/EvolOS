//! What a person has to hear of by itself, above every view, until they have seen
//! it or its reason is gone.

use evolos_automation_view::Alert;
use evolos_elements::{
    content::Tone,
    flow::{At, Flow},
    paint::Rect,
    scene::{Button, Look},
    style::{EDGE, MARGIN, NEAR, RADIUS, RAISED_MORE},
};

use super::{HEADER, Scene};
use crate::app::{Action, App};

const WIDTH: i32 = 560;
const PADDING: i32 = 2 * NEAR;

impl App {
    /// Also above the cards, because a search or a long list can hide the one that
    /// says it. A question has to be answered first.
    pub(crate) fn alert_to_show(&self) -> Option<Alert> {
        let alert = self.automation.alert();
        alert.filter(|_| self.question.is_none())
    }
}

pub(super) fn draw_alert(scene: &mut Scene, whole: Rect, view: Option<Rect>, alert: &Alert) {
    let texts = (alert.tone, &alert.title[..], &alert.text[..]);
    let show = Button::new(Some(Action::ShowAlert), "Show", Look::Strong);
    let seen = Button::new(Some(Action::SeeAlert), "Got it", Look::Outlined);
    if alert.can_show {
        draw_above(scene, whole, view, texts, &[show, seen]);
    } else {
        draw_above(scene, whole, view, texts, &[seen]);
    }
}

/// At the lower edge of a view, or else below the buttons at the top, so that all of
/// them can still be used.
pub(crate) fn draw_above(
    scene: &mut Scene,
    whole: Rect,
    view: Option<Rect>,
    (tone, title, text): (Tone, &str, &str),
    buttons: &[Button<Action>],
) {
    let whole = view.unwrap_or(whole);
    let width = WIDTH.min(whole.width - 2 * MARGIN).max(1);
    let x = whole.x + (whole.width - width) / 2;
    let inner = |y| At::new(x + PADDING, y + PADDING, width - 2 * PADDING);
    let draw = |scene: &mut Scene, y| {
        let mut flow = Flow::new(inner(y));
        flow.add(|at| scene.alert(at, tone, title, text));
        flow.near(|at| scene.buttons(at, buttons));
        flow.height()
    };
    let height = scene.measure(|scene| draw(scene, 0)) + 2 * PADDING;
    let top = HEADER + NEAR;
    let y = view.map_or(top, |view| (view.bottom() - NEAR - height).max(top));
    let area = Rect::new(x, y, width, height);
    scene.fill(area, RADIUS, RAISED_MORE);
    scene.outline(area, RADIUS, EDGE, 1);
    scene.hit(area, Action::Nothing);
    draw(scene, y);
}
