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

/// Below the buttons at the top, so that all of them can still be used.
pub(super) fn draw_alert(scene: &mut Scene, whole: Rect, alert: &Alert) {
    let width = WIDTH.min(whole.width - 2 * MARGIN).max(1);
    let at = At::new((whole.width - width) / 2, HEADER + NEAR, width);
    let inner = At::new(at.x + PADDING, at.y + PADDING, width - 2 * PADDING);
    let buttons = [
        Button::new(Some(Action::ShowAlert), "Show", Look::Strong),
        Button::new(Some(Action::SeeAlert), "Got it", Look::Outlined),
    ];
    let draw = |scene: &mut Scene| {
        let mut flow = Flow::new(inner);
        flow.add(|at| scene.alert(at, Tone::Danger, &alert.title, &alert.text));
        flow.near(|at| scene.buttons(at, &buttons));
        flow.height()
    };
    let height = scene.measure(draw) + 2 * PADDING;
    let area = Rect::new(at.x, at.y, width, height);
    scene.fill(area, RADIUS, RAISED_MORE);
    scene.outline(area, RADIUS, EDGE, 1);
    scene.hit(area, Action::Nothing);
    draw(scene);
}
