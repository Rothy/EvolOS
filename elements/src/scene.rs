//! What a view draws on, and the buttons.

use alloc::{
    string::{String, ToString},
    vec::Vec,
};
use core::mem::{replace, take};

use crate::{
    flow::{At, Stop},
    font::{Face, Fonts},
    icon::Icon,
    layout::{Page, Size, plain},
    paint::{Item, Rect, Shape, line_area, text_area},
    style::{
        BESIDE, BODY, BUTTON, EDGE, ICON, INSET, LINE, MUTED, NEAR, ON_PINK, PINK, RADIUS, RAISED,
        RAISED_MORE, RED, TEXT,
    },
};

#[derive(Clone, Copy, PartialEq)]
pub enum Look {
    /// Only text until the pointer is above it.
    Quiet,
    Outlined,
    Filled,
    Strong,
    /// For what cannot be undone.
    Danger,
}

/// Without an action, it is shown but cannot be used.
#[derive(Clone, Copy)]
pub struct Button<'a, A> {
    pub action: Option<A>,
    pub label: &'a str,
    pub look: Look,
    pub icon: Option<Icon>,
}

impl<'a, A> Button<'a, A> {
    pub fn new(action: Option<A>, label: &'a str, look: Look) -> Self {
        Button {
            action,
            label,
            look,
            icon: None,
        }
    }

    pub fn icon(self, icon: Icon) -> Self {
        Button {
            icon: Some(icon),
            ..self
        }
    }
}

/// Collects what a view shows. `A` names what the user can do in it.
pub struct Scene<'a, A> {
    pub fonts: &'a mut Fonts,
    pub items: Vec<Item>,
    /// Where the pointer finds something. Later ones are above.
    pub hits: Vec<(Rect, A)>,
    /// What the keyboard reaches, also where a page is scrolled away.
    pub stops: Vec<Stop<A>>,
    pub clip: Rect,
    pub focus: Option<A>,
    pub hover: Option<A>,
    pub pressed: Option<A>,
    pub(crate) bounds: Rect,
    above: (Vec<Item>, Vec<(Rect, A)>),
}

/// What the pointer finds at a place: whatever was added last.
pub fn hit_at<A: Copy>(hits: &[(Rect, A)], place: (i32, i32)) -> Option<A> {
    let mut found = hits.iter().rev().filter(|(area, _)| area.contains(place));
    found.next().map(|(_, action)| *action)
}

/// What a view has drawn.
pub struct Drawn<A> {
    pub items: Vec<Item>,
    pub hits: Vec<(Rect, A)>,
    pub stops: Vec<Stop<A>>,
}

/// How much was drawn at some point.
pub(crate) struct Mark([usize; 5]);

impl<'a, A: Copy + PartialEq> Scene<'a, A> {
    pub fn new(fonts: &'a mut Fonts, bounds: Rect) -> Self {
        Scene {
            fonts,
            items: Vec::new(),
            hits: Vec::new(),
            stops: Vec::new(),
            clip: bounds,
            focus: None,
            hover: None,
            pressed: None,
            bounds,
            above: (Vec::new(), Vec::new()),
        }
    }

    /// Puts open lists and messages above everything else.
    pub fn finish(mut self) -> Drawn<A> {
        self.items.append(&mut self.above.0);
        self.hits.append(&mut self.above.1);
        Drawn {
            items: self.items,
            hits: self.hits,
            stops: self.stops,
        }
    }
}

impl<A: Copy + PartialEq> Scene<'_, A> {
    /// Nothing that is drawn here leaves the area or changes what is outside,
    /// not even a dialog.
    pub fn within<R>(&mut self, area: Rect, draw: impl FnOnce(&mut Self) -> R) -> R {
        let area = area.intersection(self.clip);
        let around = (
            replace(&mut self.clip, area),
            replace(&mut self.bounds, area),
        );
        let mut items = take(&mut self.items);
        let mut hits = take(&mut self.hits);
        let mut stops = take(&mut self.stops);
        let mut above = take(&mut self.above);
        let result = draw(self);
        items.append(&mut self.items);
        hits.append(&mut self.hits);
        stops.append(&mut self.stops);
        above.0.append(&mut self.above.0);
        above.1.append(&mut self.above.1);
        (self.items, self.hits, self.stops, self.above) = (items, hits, stops, above);
        (self.clip, self.bounds) = around;
        result
    }

    /// Draws above everything else, also above what follows.
    pub(crate) fn above(&mut self, draw: impl FnOnce(&mut Self)) {
        let clip = replace(&mut self.clip, self.bounds);
        let below = (take(&mut self.items), take(&mut self.hits));
        (self.items, self.hits) = replace(&mut self.above, below);
        draw(self);
        let above = (take(&mut self.items), take(&mut self.hits));
        (self.items, self.hits) = replace(&mut self.above, above);
        self.clip = clip;
    }

    /// Only what follows can be used.
    pub(crate) fn cover(&mut self) {
        self.items.append(&mut self.above.0);
        self.above.1.clear();
        self.hits.clear();
        self.stops.clear();
    }

    pub(crate) fn mark(&self) -> Mark {
        Mark([
            self.items.len(),
            self.hits.len(),
            self.stops.len(),
            self.above.0.len(),
            self.above.1.len(),
        ])
    }

    /// Removes everything drawn since then.
    pub(crate) fn back_to(&mut self, mark: &Mark) {
        let Mark([items, hits, stops, items_above, hits_above]) = *mark;
        self.items.truncate(items);
        self.hits.truncate(hits);
        self.stops.truncate(stops);
        self.above.0.truncate(items_above);
        self.above.1.truncate(hits_above);
    }

    /// The height of something, without drawing it.
    pub(crate) fn measure(&mut self, draw: impl FnOnce(&mut Self) -> i32) -> i32 {
        let around = (take(&mut self.clip), take(&mut self.bounds));
        let mark = self.mark();
        let height = draw(self);
        self.back_to(&mark);
        (self.clip, self.bounds) = around;
        height
    }

    /// Whether something between two heights is visible.
    pub(crate) fn shows(&self, y: i32, height: i32) -> bool {
        !self.clip.is_empty() && y < self.clip.bottom() && y + height > self.clip.y
    }

    /// Draws any shape above what is there.
    pub fn draw(&mut self, shape: Shape) {
        let area = shape.area(self.fonts);
        self.add(shape, area);
    }

    pub(crate) fn add(&mut self, shape: Shape, area: Rect) {
        let visible = area.intersection(self.clip);
        if !visible.is_empty() {
            self.items.push(Item { shape, visible });
        }
    }

    pub fn fill(&mut self, rect: Rect, radius: i32, color: u32) {
        let border = None;
        self.add(
            Shape::Box {
                rect,
                radius,
                color,
                border,
            },
            rect,
        );
    }

    pub fn outline(&mut self, rect: Rect, radius: i32, color: u32, width: i32) {
        let border = Some(width);
        self.add(
            Shape::Box {
                rect,
                radius,
                color,
                border,
            },
            rect,
        );
    }

    pub fn line(&mut self, from: (i32, i32), to: (i32, i32), width: i32, color: u32) {
        self.add(
            Shape::Line {
                from,
                to,
                width,
                color,
            },
            line_area(from, to, width),
        );
    }

    /// Draws an icon in the usual size.
    pub fn icon(&mut self, (x, y): (i32, i32), icon: Icon, color: u32) {
        let rect = Rect::new(x, y, ICON, ICON);
        self.add(Shape::Icon { icon, rect, color }, rect);
    }

    /// Draws one line with its upper edge at `y` and returns its width.
    pub fn text(
        &mut self,
        (x, y): (i32, i32),
        size: Size,
        face: Face,
        color: u32,
        text: &str,
    ) -> i32 {
        let style = size.style(face);
        let width = self.fonts.width(style, text);
        let baseline = y + size.baseline();
        let area = text_area(x, baseline, style, width);
        if !area.intersection(self.clip).is_empty() {
            self.add(
                Shape::Text {
                    x,
                    baseline,
                    style,
                    color,
                    text: text.to_string(),
                },
                area,
            );
        }
        libm::ceilf(width) as i32
    }

    pub fn page(&mut self, page: &Page, (x, y): (i32, i32), color: u32) {
        for area in &page.boxes {
            let rect = Rect::new(x + area.x, y + area.y, area.width, area.height);
            self.fill(rect, 8, RAISED);
        }
        for piece in &page.pieces {
            let (x, baseline) = (x + piece.x, y + piece.baseline);
            let area = text_area(x, baseline, piece.style, piece.width);
            if area.intersection(self.clip).is_empty() {
                continue;
            }
            self.add(
                Shape::Text {
                    x,
                    baseline,
                    style: piece.style,
                    color,
                    text: piece.text.clone(),
                },
                area,
            );
        }
    }

    /// Text on several lines. Returns its height.
    pub fn paragraph(
        &mut self,
        (x, y): (i32, i32),
        size: Size,
        face: Face,
        color: u32,
        text: &str,
        width: i32,
    ) -> i32 {
        let page = plain(self.fonts, text, size, face, width);
        self.page(&page, (x, y), color);
        page.height
    }

    pub fn hit(&mut self, area: Rect, action: A) {
        let area = area.intersection(self.clip);
        if !area.is_empty() {
            self.hits.push((area, action));
        }
    }

    /// Marks an area as a button and returns whether the pointer is on it.
    pub fn active(&mut self, rect: Rect, radius: i32, action: A) -> bool {
        let hover = self.reachable(rect, action);
        if self.focus == Some(action) {
            self.outline(rect.grown(3), radius + 3, TEXT, 2);
        }
        hover
    }

    /// Like `active`, but shows no focus.
    pub(crate) fn reachable(&mut self, area: Rect, action: A) -> bool {
        self.hit(area, action);
        self.stops.push(Stop {
            area,
            action,
            clip: self.clip,
        });
        self.is_below_pointer(action)
    }

    pub(crate) fn is_below_pointer(&self, action: A) -> bool {
        self.hover == Some(action) && self.pressed.is_none_or(|pressed| pressed == action)
    }

    /// The start of a text that is too long for one line.
    pub fn shortened(&mut self, size: Size, face: Face, text: &str, width: i32) -> String {
        let style = size.style(face);
        let dots = self.fonts.width(style, "...");
        let mut end = None;
        let mut trimmed = 0;
        let (mut all, mut until_trimmed) = (0.0, 0.0);
        for (index, letter) in text.char_indices() {
            if until_trimmed + dots <= width as f32 {
                end = Some(trimmed);
            }
            all += self.fonts.glyph(style, letter).advance;
            if all > width as f32 {
                return end.map_or(String::new(), |end| text[..end].to_string() + "...");
            }
            if !letter.is_whitespace() {
                (trimmed, until_trimmed) = (index + letter.len_utf8(), all);
            }
        }
        text.to_string()
    }

    pub fn button_width(&mut self, label: &str) -> i32 {
        let width = self.fonts.width(BODY.style(Face::Regular), label);
        libm::ceilf(width) as i32 + 2 * INSET
    }

    /// Returns the width.
    pub fn button(&mut self, (x, y): (i32, i32), action: A, label: &str, look: Look) -> i32 {
        let width = self.button_width(label);
        self.button_in(Rect::new(x, y, width, BUTTON), action, label, look);
        width
    }

    pub fn button_in(&mut self, rect: Rect, action: A, label: &str, look: Look) {
        self.draw_button(rect, INSET, &Button::new(Some(action), label, look));
    }

    /// Buttons next to each other, on more lines if needed.
    pub fn buttons(&mut self, at: At, buttons: &[Button<A>]) -> i32 {
        let (mut x, mut y) = (0, 0);
        for button in buttons {
            let width = self.width_of(button).min(at.width);
            if x > 0 && x + width > at.width {
                (x, y) = (0, y + BUTTON + BESIDE);
            }
            self.shortened_button(Rect::new(at.x + x, at.y + y, width, BUTTON), button);
            x += width + BESIDE;
        }
        if buttons.is_empty() { 0 } else { y + BUTTON }
    }

    pub fn width_of(&mut self, button: &Button<A>) -> i32 {
        match (button.icon, button.label) {
            (Some(_), "") => BUTTON,
            (Some(_), label) => self.button_width(label) + ICON + NEAR,
            (None, label) => self.button_width(label),
        }
    }

    /// A button that fills `rect`, with the label in the middle.
    pub fn shortened_button(&mut self, rect: Rect, button: &Button<A>) {
        let own = self.width_of(button);
        let around = own - self.button_width(button.label) + 2 * INSET;
        let label = self.shortened(BODY, Face::Regular, button.label, rect.width - around);
        let label = label.as_str();
        let inset = INSET + (rect.width - own).max(0) / 2;
        self.draw_button(rect, inset, &Button { label, ..*button });
    }

    fn draw_button(&mut self, rect: Rect, inset: i32, button: &Button<A>) {
        let hover = button
            .action
            .is_some_and(|action| self.active(rect, RADIUS, action));
        let (ground, edge, color) = match (button.look, hover) {
            (Look::Quiet, _) if button.action.is_none() => (None, None, MUTED),
            _ if button.action.is_none() => (None, Some(LINE), MUTED),
            (Look::Strong, false) => (Some(PINK), None, ON_PINK),
            (Look::Strong, true) => (Some(TEXT), None, ON_PINK),
            (Look::Danger, false) => (None, Some(RED), RED),
            (Look::Danger, true) => (Some(RED), None, ON_PINK),
            (Look::Filled, false) => (Some(RAISED), None, TEXT),
            (Look::Outlined, false) => (None, Some(EDGE), TEXT),
            (Look::Outlined, true) => (Some(RAISED_MORE), Some(EDGE), TEXT),
            (Look::Quiet, false) => (None, None, TEXT),
            (Look::Quiet | Look::Filled, true) => (Some(RAISED_MORE), None, TEXT),
        };
        if let Some(ground) = ground {
            self.fill(rect, RADIUS, ground);
        }
        if let Some(edge) = edge {
            self.outline(rect, RADIUS, edge, 1);
        }
        let mut x = rect.x + inset;
        if let Some(icon) = button.icon {
            let alone = button.label.is_empty();
            let left = if alone {
                (rect.width - ICON) / 2
            } else {
                inset
            };
            let place = (rect.x + left, rect.y + (rect.height - ICON) / 2);
            self.icon(place, icon, color);
            x += ICON + NEAR;
        }
        let place = (x, rect.y + (rect.height - BODY.1) / 2);
        self.text(place, BODY, Face::Regular, color, button.label);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::style::SMALL;

    #[test]
    fn shortened_text_is_the_longest_that_fits() {
        let mut fonts = Fonts::new();
        let mut scene: Scene<u8> = Scene::new(&mut fonts, Rect::new(0, 0, 100, 100));
        for text in ["", "one two  three", "Straßenbeleuchtung", "   ", "a  "] {
            for limit in -5..150 {
                let style = SMALL.style(Face::Bold);
                let fits = |scene: &mut Scene<u8>, text: &str| {
                    scene.fonts.width(style, text) <= limit as f32
                };
                let mut expected = text.to_string();
                let mut left = text;
                while !fits(&mut scene, &expected) {
                    let Some((end, _)) = left.char_indices().next_back() else {
                        expected.clear();
                        break;
                    };
                    left = &left[..end];
                    expected = left.trim_end().to_string() + "...";
                }
                let short = scene.shortened(SMALL, Face::Bold, text, limit);
                assert_eq!(short, expected, "{text:?} {limit}");
            }
        }
    }

    #[test]
    fn a_view_stays_in_its_area() {
        let mut fonts = Fonts::new();
        let whole = Rect::new(0, 0, 300, 200);
        let area = Rect::new(50, 50, 100, 100);
        let mut scene = Scene::new(&mut fonts, whole);
        scene.button((0, 0), 1, "Outside", Look::Quiet);
        scene.within(area, |scene| {
            scene.button((0, 60), 2, "Covered", Look::Quiet);
            scene.cover();
            scene.fill(whole, 0, TEXT);
            scene.above(|scene| scene.hit(whole, 3));
        });
        assert_eq!(scene.clip, whole);
        let drawn = scene.finish();
        let actions: Vec<i32> = drawn.hits.iter().map(|hit| hit.1).collect();
        assert_eq!(actions, [1, 3]);
        assert_eq!(drawn.hits[1].0, area);
        assert_eq!(drawn.items.last().unwrap().visible, area);
        assert_eq!(drawn.stops.len(), 1);
    }

    #[test]
    fn what_is_above_covers_what_follows() {
        let mut fonts = Fonts::new();
        let mut scene = Scene::new(&mut fonts, Rect::new(0, 0, 300, 200));
        scene.above(|scene| scene.button_in(Rect::new(0, 0, 90, 36), 1, "", Look::Strong));
        scene.button_in(Rect::new(0, 0, 90, 36), 2, "", Look::Strong);
        let drawn = scene.finish();
        assert_eq!(drawn.hits.last().unwrap().1, 1);
    }
}
