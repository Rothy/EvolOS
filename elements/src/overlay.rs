//! Elements that lie on top of others.

use crate::{
    content::Tone,
    flow::{At, Flow, Scroll},
    font::{Face, is_visible},
    icon::Icon,
    layout::plain,
    paint::{Item, Rect, Shape},
    scene::{Button, Look, Scene},
    style::{
        BESIDE, BODY, BUTTON, CARD_RADIUS, DIALOG, EDGE, ICON, INSET, LINE, MARGIN, RADIUS, RAISED,
        RAISED_MORE, TEXT, TOAST, VEIL,
    },
};

impl<A: Copy + PartialEq> Scene<'_, A> {
    /// Holds together what belongs together. Never put one into another.
    pub fn card(&mut self, at: At, title: &str, draw: impl FnOnce(&mut Self, At) -> i32) -> i32 {
        let below = self.items.len();
        let padding = MARGIN.min(at.width / 8);
        let inner = At::new(at.x + padding, at.y + padding, at.width - 2 * padding);
        let height = self.titled(inner, title, draw) + 2 * padding;
        let rect = Rect::new(at.x, at.y, at.width, height);
        let visible = rect.intersection(self.clip);
        if !visible.is_empty() {
            let shape = Shape::Box {
                rect,
                radius: CARD_RADIUS,
                color: RAISED,
                border: None,
            };
            self.items.insert(below, Item { shape, visible });
        }
        height
    }

    fn titled(&mut self, at: At, title: &str, draw: impl FnOnce(&mut Self, At) -> i32) -> i32 {
        let mut flow = Flow::new(at);
        flow.add(|at| self.heading(at, 2, title));
        flow.near(|at| draw(self, at));
        flow.height()
    }

    /// Asks something before the view goes on. Call it last: nothing that was
    /// drawn before can be used.
    pub fn dialog(
        &mut self,
        title: &str,
        scroll: &mut Scroll,
        draw: impl FnMut(&mut Self, At) -> i32,
    ) {
        self.dialog_with_foot(DIALOG, title, scroll, draw, |_, _| 0);
    }

    /// The foot stays in its place while the rest scrolls, if there is room.
    pub fn dialog_with_foot(
        &mut self,
        most_width: i32,
        title: &str,
        scroll: &mut Scroll,
        mut draw: impl FnMut(&mut Self, At) -> i32,
        mut foot: impl FnMut(&mut Self, At) -> i32,
    ) {
        let bounds = self.bounds;
        self.cover();
        let clip = core::mem::replace(&mut self.clip, bounds);
        self.fill(bounds, 0, VEIL);
        let width = most_width.min(bounds.width - 2 * MARGIN).max(0);
        let at = At::new(0, 0, width - 2 * MARGIN);
        let most_height = (bounds.height - 2 * MARGIN).max(0);
        let below = match self.measure(|scene| foot(scene, at)) {
            0 => 0,
            height => height + MARGIN + INSET,
        };
        let is_fixed = below > 0 && below * 2 <= most_height;
        let below = if is_fixed { below } else { 0 };
        let mut content = |scene: &mut Self, at| {
            let mut flow = Flow::new(at);
            flow.add(|at| scene.titled(at, title, &mut draw));
            if !is_fixed {
                flow.add(|at| foot(scene, at));
            }
            flow.height()
        };
        let height = self.measure(|scene| content(scene, at)) + 2 * MARGIN + below;
        let height = height.min(most_height);
        let card = Rect::new(
            bounds.x + (bounds.width - width) / 2,
            bounds.y + (bounds.height - height) / 2,
            width,
            height,
        );
        self.fill(card, CARD_RADIUS, RAISED);
        self.outline(card, CARD_RADIUS, LINE, 1);
        let area = Rect::new(card.x, card.y, card.width, card.height - below);
        self.scroll(area, at.width, scroll, content);
        if is_fixed {
            if scroll.limit > 0 {
                self.fill(Rect::new(card.x, area.bottom(), card.width, 1), 0, LINE);
            }
            let at = At::new(card.x + MARGIN, area.bottom() + INSET, at.width);
            foot(self, at);
        }
        self.clip = clip;
    }

    /// A short message at the lower edge, above everything else.
    pub fn toast(&mut self, tone: Tone, text: &str, close: Option<A>) {
        if !is_visible(text) {
            return;
        }
        self.above(|scene| {
            const PADDING: i32 = 11;
            let bounds = scene.bounds;
            let most = TOAST.min(bounds.width - 2 * MARGIN).max(0);
            let left = INSET + ICON + BESIDE;
            let right = if close.is_some() {
                BUTTON + BESIDE
            } else {
                INSET
            };
            let room = (most - left - right).max(1);
            let text = scene.shortened(BODY, Face::Regular, text, room.saturating_mul(3));
            let page = plain(scene.fonts, &text, BODY, Face::Regular, room);
            let (width, height) = (left + page.width + right, page.height + 2 * PADDING);
            let rect = Rect::new(
                bounds.x + (bounds.width - width) / 2,
                bounds.bottom() - MARGIN - height,
                width,
                height,
            );
            scene.fill(rect, RADIUS, RAISED_MORE);
            scene.outline(rect, RADIUS, EDGE, 1);
            let icon = (rect.x + INSET, rect.y + PADDING + (BODY.1 - ICON) / 2);
            scene.icon(icon, tone.icon(), tone.color());
            scene.page(&page, (rect.x + left, rect.y + PADDING), TEXT);
            if close.is_some() {
                let place = Rect::new(
                    rect.right() - BUTTON - (BESIDE / 2),
                    rect.y + PADDING + (BODY.1 - BUTTON) / 2,
                    BUTTON,
                    BUTTON,
                );
                let button = Button::new(close, "", Look::Quiet).icon(Icon::Close);
                scene.shortened_button(place, &button);
            }
        });
    }
}
