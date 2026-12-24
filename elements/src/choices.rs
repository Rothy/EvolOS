//! Elements that turn something on, choose, or open.

use crate::{
    flow::{At, Flow},
    font::Face,
    icon::Icon,
    paint::Rect,
    scene::Scene,
    select::Choice,
    style::{
        BESIDE, BODY, BUTTON, DOT, EDGE, GROUND, ICON, INSET, LINE, MARK, MUTED, NEAR, ON_PINK,
        PINK, RADIUS, RAISED_MORE, STROKE, SWITCH, TEXT,
    },
};

impl<A: Copy + PartialEq> Scene<'_, A> {
    /// Takes effect with a button that follows.
    pub fn checkbox(&mut self, at: At, label: &str, on: bool, action: Option<A>) -> i32 {
        self.marked(at, label, (MARK, MARK), action, |scene, rect, hover| {
            const CORNER: i32 = 6;
            if on {
                let (color, on_color) = filled(action);
                scene.fill(rect, CORNER, color);
                scene.icon((rect.x, rect.y), Icon::Check, on_color);
            } else {
                scene.outline(rect, CORNER, edge(action, hover), STROKE);
            }
        })
    }

    /// Takes effect at once.
    pub fn switch(&mut self, at: At, label: &str, on: bool, action: Option<A>) -> i32 {
        self.marked(at, label, SWITCH, action, |scene, rect, hover| {
            const EMPTY: i32 = 4;
            let size = rect.height - 2 * EMPTY;
            let mut knob = Rect::new(rect.x + EMPTY, rect.y + EMPTY, size, size);
            if on {
                knob.x = rect.right() - EMPTY - size;
                let (color, on_color) = filled(action);
                scene.fill(rect, rect.height / 2, color);
                scene.fill(knob, size / 2, on_color);
            } else {
                let color = edge(action, hover);
                scene.outline(rect, rect.height / 2, color, STROKE);
                scene.fill(knob, size / 2, color);
            }
        })
    }

    /// One of a few, below each other.
    pub fn radio(
        &mut self,
        at: At,
        label: &str,
        choices: &[Choice<A>],
        selected: Option<usize>,
    ) -> i32 {
        let mut height = self.label(at, label);
        for (index, choice) in choices.iter().enumerate() {
            let at = at.down(height);
            let size = (MARK, MARK);
            let action = choice.action;
            height += self.marked(at, choice.label, size, action, |scene, rect, hover| {
                let is_selected = selected == Some(index);
                let color = match (is_selected, action) {
                    (true, Some(_)) => PINK,
                    _ => edge(action, hover),
                };
                scene.outline(rect, MARK / 2, color, STROKE);
                if is_selected {
                    scene.fill(rect.grown(-5), MARK / 2 - 5, color);
                }
            });
        }
        if choices.is_empty() { 0 } else { height }
    }

    /// One of very few with short names, next to each other. Without enough
    /// width, it becomes a radio choice.
    pub fn segments(
        &mut self,
        at: At,
        label: &str,
        choices: &[Choice<A>],
        selected: Option<usize>,
    ) -> i32 {
        let mut width = 0;
        for choice in choices {
            width = self.button_width(choice.label).max(width);
            if width.saturating_mul(choices.len() as i32) > at.width {
                return self.radio(at, label, choices, selected);
            }
        }
        if choices.is_empty() {
            return 0;
        }
        let top = self.label(at, label);
        let whole = Rect::new(at.x, at.y + top, width * choices.len() as i32, BUTTON);
        self.outline(whole, RADIUS, LINE, 1);
        for (index, choice) in choices.iter().enumerate() {
            let rect = Rect::new(at.x + index as i32 * width, whole.y, width, BUTTON);
            let hover = choice
                .action
                .is_some_and(|action| self.active(rect, RADIUS, action));
            let is_selected = selected == Some(index);
            let color = match (is_selected, choice.action) {
                (true, Some(_)) => ON_PINK,
                (_, None) => MUTED,
                _ => TEXT,
            };
            if is_selected {
                let ground = if choice.action.is_some() { PINK } else { LINE };
                self.fill(rect, RADIUS, ground);
            } else if hover {
                self.fill(rect, RADIUS, RAISED_MORE);
            }
            let text = self.fonts.width(BODY.style(Face::Regular), choice.label);
            let x = rect.x + (width - libm::roundf(text) as i32) / 2;
            let place = (x, rect.y + (BUTTON - BODY.1) / 2);
            self.text(place, BODY, Face::Regular, color, choice.label);
        }
        top + BUTTON
    }

    /// Switches between parts of a page.
    pub fn tabs(&mut self, at: At, choices: &[Choice<A>], selected: usize) -> i32 {
        const HEIGHT: i32 = BUTTON + NEAR;
        const MARK: i32 = 3;
        if choices.is_empty() {
            return 0;
        }
        let (mut x, mut y) = (0, 0);
        for (index, choice) in choices.iter().enumerate() {
            let face = if index == selected {
                Face::Bold
            } else {
                Face::Regular
            };
            let bold = self.fonts.width(BODY.style(Face::Bold), choice.label);
            let width = (libm::ceilf(bold) as i32 + 2 * INSET).min(at.width);
            if x > 0 && x + width > at.width {
                self.fill(Rect::new(at.x, at.y + y + HEIGHT - 1, at.width, 1), 0, LINE);
                (x, y) = (0, y + HEIGHT + NEAR);
            }
            let rect = Rect::new(at.x + x, at.y + y, width, BUTTON);
            let hover = choice
                .action
                .is_some_and(|action| self.active(rect, RADIUS, action));
            if hover {
                self.fill(rect, RADIUS, RAISED_MORE);
            }
            let color = if index == selected || hover {
                TEXT
            } else {
                MUTED
            };
            let label = self.shortened(BODY, face, choice.label, width - 2 * INSET);
            let text = self.fonts.width(BODY.style(face), &label);
            let place = (
                rect.x + (width - libm::roundf(text) as i32) / 2,
                rect.y + (BUTTON - BODY.1) / 2,
            );
            self.text(place, BODY, face, color, &label);
            if index == selected {
                let line = Rect::new(rect.x, at.y + y + HEIGHT - MARK, width, MARK);
                self.fill(line, 0, PINK);
            }
            x += width;
        }
        self.fill(Rect::new(at.x, at.y + y + HEIGHT - 1, at.width, 1), 0, LINE);
        y + HEIGHT
    }

    /// A title that shows and hides what belongs to it.
    pub fn section(
        &mut self,
        at: At,
        title: &str,
        is_open: bool,
        action: Option<A>,
        draw: impl FnOnce(&mut Self, At) -> i32,
    ) -> i32 {
        let left = ICON + NEAR;
        let rect = Rect::new(at.x, at.y, at.width, BUTTON);
        let hover = action.is_some_and(|action| self.active(rect, RADIUS, action));
        if hover {
            self.fill(rect, RADIUS, RAISED_MORE);
        }
        let icon = if is_open { Icon::Down } else { Icon::Right };
        self.icon((at.x, at.y + (BUTTON - ICON) / 2), icon, MUTED);
        let title = self.shortened(BODY, Face::Bold, title, at.width - left);
        let place = (at.x + left, at.y + (BUTTON - BODY.1) / 2);
        self.text(place, BODY, Face::Bold, TEXT, &title);
        let mut flow = Flow::new(at);
        flow.add(|_| BUTTON);
        if is_open {
            flow.near(|at| draw(self, at));
        }
        flow.height()
    }

    /// A mark with its label at the right, which can be used too.
    fn marked(
        &mut self,
        at: At,
        label: &str,
        (width, height): (i32, i32),
        action: Option<A>,
        draw: impl FnOnce(&mut Self, Rect, bool),
    ) -> i32 {
        let left = width + BESIDE;
        let page = crate::layout::plain(
            self.fonts,
            label,
            BODY,
            Face::Regular,
            (at.width - left).max(1),
        );
        let whole = page.height + BUTTON - BODY.1;
        let used = (left + page.width + DOT).min(at.width).max(width);
        let rect = Rect::new(at.x, at.y, used, whole);
        let hover = action.is_some_and(|action| self.active(rect, RADIUS, action));
        let mark = Rect::new(at.x, at.y + (BUTTON - height) / 2, width, height);
        draw(self, mark, hover);
        let color = if action.is_some() { TEXT } else { MUTED };
        self.page(&page, (at.x + left, at.y + (BUTTON - BODY.1) / 2), color);
        whole
    }
}

/// The color of something that is on, and of what lies on it.
fn filled<A>(action: Option<A>) -> (u32, u32) {
    match action {
        Some(_) => (PINK, ON_PINK),
        None => (EDGE, GROUND),
    }
}

fn edge<A>(action: Option<A>, hover: bool) -> u32 {
    match (action, hover) {
        (None, _) => LINE,
        (_, true) => TEXT,
        (_, false) => EDGE,
    }
}
