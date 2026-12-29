//! A thing with a few words and what a person can do with it.

use crate::{
    flow::{At, Flow},
    font::Face,
    paint::Rect,
    scene::{Button, Scene},
    style::{BESIDE, BODY, BUTTON, CARD_RADIUS, INSET, NEAR, TEXT},
};

impl<A: Copy + PartialEq> Scene<'_, A> {
    /// The color has to stand out from what is behind it.
    pub fn tile(
        &mut self,
        at: At,
        color: u32,
        title: &str,
        text: &str,
        buttons: &[Button<A>],
    ) -> i32 {
        const PADDING: i32 = 12;
        let inner = At::new(at.x + INSET, at.y + PADDING, at.width - 2 * INSET);
        let widths = buttons.iter().map(|button| self.width_of(button) + BESIDE);
        let width = widths.sum::<i32>() - BESIDE;
        // Many buttons would leave no room for the words.
        let are_below = buttons.len() > 1 && 2 * width > inner.width;
        let beside = if are_below { 0 } else { width + BESIDE };
        let words = At::new(inner.x, inner.y, inner.width - beside);
        // The height is known only after the text, and the tile is below it.
        let draw = |scene: &mut Self| {
            let title = scene.shortened(BODY, Face::Bold, title, words.width);
            scene.text((words.x, words.y), BODY, Face::Bold, TEXT, &title);
            let mut flow = Flow::new(At {
                y: words.y + BODY.1 + NEAR / 2,
                ..words
            });
            flow.add(|at| scene.note(at, text));
            if are_below {
                flow.near(|at| scene.buttons(at, buttons));
            }
            BODY.1 + NEAR / 2 + flow.height()
        };
        let height = self.measure(draw).max(BUTTON) + 2 * PADDING;
        let rect = Rect::new(at.x, at.y, at.width, height);
        self.fill(rect, CARD_RADIUS, color);
        draw(self);
        if !are_below {
            let y = at.y + (height - BUTTON) / 2;
            let place = At::new(inner.x + inner.width - width, y, width);
            self.buttons(place, buttons);
        }
        height
    }
}
