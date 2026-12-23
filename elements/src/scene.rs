//! The elements a view is made of.

use alloc::{
    format,
    string::{String, ToString},
    vec::Vec,
};

use crate::{
    font::{Face, Fonts},
    layout::{Page, Size, plain},
    paint::{Item, Rect, Shape, line_area, text_area},
    style::{BODY, BUTTON, EDGE, ON_PINK, PINK, RAISED, RAISED_MORE, TEXT},
};

#[derive(Clone, Copy, PartialEq)]
pub enum Look {
    /// Only text until the pointer is above it.
    Quiet,
    Outlined,
    Filled,
    Strong,
}

/// Collects what a view shows. `A` names what the user can do in it.
pub struct Scene<'a, A> {
    pub fonts: &'a mut Fonts,
    pub items: Vec<Item>,
    pub hits: Vec<(Rect, A)>,
    pub clip: Rect,
    pub focus: Option<A>,
    pub hover: Option<A>,
    pub pressed: Option<A>,
}

impl<A: Copy + PartialEq> Scene<'_, A> {
    fn add(&mut self, shape: Shape, area: Rect) {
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
        self.add(
            Shape::Text {
                x,
                baseline,
                style,
                color,
                text: text.to_string(),
            },
            text_area(x, baseline, style, width),
        );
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
        self.hit(rect, action);
        if self.focus == Some(action) {
            self.outline(rect.grown(3), radius + 3, TEXT, 2);
        }
        self.hover == Some(action) && self.pressed.is_none_or(|pressed| pressed == action)
    }

    /// The start of a text that is too long for one line.
    pub fn shortened(&mut self, size: Size, face: Face, text: &str, width: i32) -> String {
        let style = size.style(face);
        if self.fonts.width(style, text) <= width as f32 {
            return text.to_string();
        }
        let mut short = text.to_string();
        while short.pop().is_some() {
            let shown = format!("{}...", short.trim_end());
            if self.fonts.width(style, &shown) <= width as f32 {
                return shown;
            }
        }
        short
    }

    pub fn button_width(&mut self, label: &str) -> i32 {
        libm::ceilf(self.fonts.width(BODY.style(Face::Regular), label)) as i32 + 28
    }

    /// Returns the width.
    pub fn button(&mut self, (x, y): (i32, i32), action: A, label: &str, look: Look) -> i32 {
        let width = self.button_width(label);
        self.button_in(Rect::new(x, y, width, BUTTON), action, label, look);
        width
    }

    pub fn button_in(&mut self, rect: Rect, action: A, label: &str, look: Look) {
        let hover = self.active(rect, 10, action);
        let (color, text) = match (look, hover) {
            (Look::Strong, false) => (Some(PINK), ON_PINK),
            (Look::Strong, true) => (Some(TEXT), ON_PINK),
            (Look::Filled, false) => (Some(RAISED), TEXT),
            (_, true) => (Some(RAISED_MORE), TEXT),
            (Look::Quiet | Look::Outlined, false) => (None, TEXT),
        };
        if let Some(color) = color {
            self.fill(rect, 10, color);
        }
        if look == Look::Outlined {
            self.outline(rect, 10, EDGE, 1);
        }
        let place = (rect.x + 14, rect.y + (rect.height - BODY.1) / 2);
        self.text(place, BODY, Face::Regular, text, label);
    }
}
