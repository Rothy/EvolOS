//! Elements that only show something.

use alloc::{format, string::String, vec::Vec};
use libm::{ceilf, round, roundf};

use crate::{
    field::number_text,
    flow::{At, Flow},
    font::{Face, is_visible},
    icon::Icon,
    layout::{Size, plain},
    paint::Rect,
    scene::{Button, Scene},
    style::{
        AMBER, BADGE, BAR, BAR_ROW, BESIDE, BLUE, BODY, CLOCK, DOT, GAP, HEADING, ICON, INSET,
        LEAST_COLUMN, LINE, LIVING, MUTED, NEAR, PINK, RADIUS, RED, SHADE, SMALL, TEXT, TINT,
        TITLE, TRACK,
    },
};

/// What a message means.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Tone {
    #[default]
    Plain,
    Info,
    Success,
    Warning,
    Danger,
}

impl Tone {
    pub fn color(self) -> u32 {
        match self {
            Tone::Plain => MUTED,
            Tone::Info => BLUE,
            Tone::Success => LIVING,
            Tone::Warning => AMBER,
            Tone::Danger => RED,
        }
    }

    pub(crate) fn icon(self) -> Icon {
        match self {
            Tone::Plain | Tone::Info => Icon::Info,
            Tone::Success => Icon::Check,
            Tone::Warning | Tone::Danger => Icon::Warning,
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Align {
    #[default]
    Start,
    Center,
    End,
}

impl Align {
    /// How far to go to the right with some free space.
    pub(crate) fn shift(self, free: i32) -> i32 {
        match self {
            Align::Start => 0,
            Align::Center => free / 2,
            Align::End => free,
        }
    }
}

impl<A: Copy + PartialEq> Scene<'_, A> {
    /// Level 1 is the title of a page, 2 begins a part, 3 a smaller one.
    pub fn heading(&mut self, at: At, level: u8, text: &str) -> i32 {
        let size = match level {
            0 | 1 => TITLE,
            2 => HEADING,
            _ => BODY,
        };
        self.words(at, size, Face::Bold, TEXT, text)
    }

    pub fn body(&mut self, at: At, text: &str) -> i32 {
        self.words(at, BODY, Face::Regular, TEXT, text)
    }

    /// Less important than the text around it.
    pub fn note(&mut self, at: At, text: &str) -> i32 {
        self.words(at, SMALL, Face::Regular, MUTED, text)
    }

    fn words(&mut self, at: At, size: Size, face: Face, color: u32, text: &str) -> i32 {
        if !is_visible(text) {
            return 0;
        }
        self.paragraph((at.x, at.y), size, face, color, text, at.width)
    }

    pub fn divider(&mut self, at: At) -> i32 {
        self.fill(Rect::new(at.x, at.y, at.width, 1), 0, LINE);
        1
    }

    /// Something the user should know now.
    pub fn alert(&mut self, at: At, tone: Tone, title: &str, text: &str) -> i32 {
        if !is_visible(title) && !is_visible(text) {
            return 0;
        }
        const PADDING: i32 = 12;
        let left = INSET + ICON + BESIDE;
        let inner = At::new(at.x + left, at.y + PADDING, at.width - left - INSET);
        let draw = |scene: &mut Self| {
            let title = scene.words(inner, BODY, Face::Bold, TEXT, title);
            title + scene.body(inner.down(title), text)
        };
        let height = self.measure(draw) + 2 * PADDING;
        let rect = Rect::new(at.x, at.y, at.width, height);
        self.fill(rect, RADIUS, TINT | tone.color());
        let icon = (at.x + INSET, inner.y + (BODY.1 - ICON) / 2);
        self.icon(icon, tone.icon(), tone.color());
        draw(self);
        height
    }

    /// One or two words about a state.
    pub fn badge(&mut self, at: At, tone: Tone, text: &str) -> i32 {
        if self.badge_in((at.x, at.y), tone, text, at.width) > 0 {
            BADGE
        } else {
            0
        }
    }

    /// Badges next to each other, on more lines if needed.
    pub fn badges(&mut self, at: At, tone: Tone, texts: &[&str]) -> i32 {
        let (mut x, mut y) = (0, 0);
        for text in texts {
            let mark = self.mark();
            let mut width = self.badge_in((at.x + x, at.y + y), tone, text, i32::MAX);
            if x + width > at.width {
                self.back_to(&mark);
                if x > 0 {
                    (x, y) = (0, y + BADGE + NEAR);
                }
                width = self.badge_in((at.x, at.y + y), tone, text, at.width);
            }
            if width > 0 {
                x += width + NEAR;
            }
        }
        if x == 0 { 0 } else { y + BADGE }
    }

    /// Returns the width.
    pub(crate) fn badge_in(
        &mut self,
        (x, y): (i32, i32),
        tone: Tone,
        text: &str,
        room: i32,
    ) -> i32 {
        const PADDING: i32 = 10;
        let has_dot = tone != Tone::Plain;
        let left = PADDING + i32::from(has_dot) * (DOT + NEAR);
        let text = self.shortened(SMALL, Face::Regular, text, room - left - PADDING);
        if !is_visible(&text) {
            return 0;
        }
        let place = (x + left, y + (BADGE - SMALL.1) / 2);
        let text_width = self.fonts.width(SMALL.style(Face::Regular), &text);
        let rect = Rect::new(x, y, left + ceilf(text_width) as i32 + PADDING, BADGE);
        self.fill(rect, BADGE / 2, TINT | tone.color());
        if has_dot {
            let dot = Rect::new(x + PADDING, y + (BADGE - DOT) / 2, DOT, DOT);
            self.fill(dot, DOT / 2, tone.color());
        }
        self.text(place, SMALL, Face::Regular, TEXT, &text);
        rect.width
    }

    /// `part` goes from 0 to 1.
    pub fn progress(&mut self, at: At, label: &str, part: f64) -> i32 {
        let part = if part.is_nan() {
            0.0
        } else {
            part.clamp(0.0, 1.0)
        };
        // Only what is complete shows 100.
        let percent = (part * 100.0) as i32;
        let top = self.ends(at, label, &format!("{percent}%")) + NEAR;
        let track = Rect::new(at.x, at.y + top, at.width, TRACK);
        self.fill(track, TRACK / 2, LINE);
        let width = round(part * f64::from(at.width)) as i32;
        self.fill(Rect { width, ..track }, TRACK / 2, PINK);
        top + TRACK
    }

    /// Names with their values.
    pub fn facts(&mut self, at: At, facts: &[(&str, &str)]) -> i32 {
        let most = at.width * 2 / 5;
        let names = facts.iter().map(|(name, _)| *name);
        let column = self.widest(names, most) + GAP;
        let is_narrow = at.width < 2 * LEAST_COLUMN;
        let mut flow = Flow::new(at);
        for &(name, value) in facts {
            flow.near(|at| {
                let (place, regular) = ((at.x, at.y), Face::Regular);
                if is_narrow {
                    let name = self.paragraph(place, SMALL, regular, MUTED, name, at.width);
                    return name + self.body(at.down(name), value);
                }
                let name = self.paragraph(place, BODY, regular, MUTED, name, column - GAP);
                let value = self.body(At::new(at.x + column, at.y, at.width - column), value);
                name.max(value)
            });
        }
        flow.height()
    }

    /// Says what is missing and offers a way on.
    pub fn empty(&mut self, at: At, title: &str, text: &str, buttons: &[Button<A>]) -> i32 {
        let mut flow = Flow::new(at);
        flow.add(|at| self.heading(at, 3, title));
        flow.near(|at| self.words(at, BODY, Face::Regular, MUTED, text));
        flow.add(|at| self.buttons(at, buttons));
        flow.height()
    }

    /// Compares numbers as bars. The unit goes behind every number.
    pub fn chart(&mut self, at: At, bars: &[(&str, f64)], unit: &str) -> i32 {
        let values = || {
            let values = bars.iter().map(|bar| bar.1);
            values.filter(|value| value.is_finite())
        };
        let largest = values().fold(0.0, |most: f64, value| most.max(value.abs()));
        let scaled = |value: f64| if largest > 0.0 { value / largest } else { 0.0 };
        let least = scaled(values().fold(0.0, f64::min));
        let most = scaled(values().fold(0.0, f64::max));
        let span = if most > least { most - least } else { 1.0 };

        let height = BAR_ROW.saturating_mul(bars.len().min(1 << 20) as i32);
        let label = self.widest(bars.iter().map(|bar| bar.0), at.width * 2 / 5);
        let is_shown = |scene: &Self, index: usize| {
            scene.shows(at.y.saturating_add(BAR_ROW * index as i32), BAR_ROW)
        };
        let shown: Vec<(usize, String)> = (0..bars.len().min(1 << 20))
            .filter(|&index| is_shown(self, index))
            .map(|index| {
                let value = bars[index].1;
                let unit = if value.is_finite() { unit } else { "" };
                (index, format!("{}{unit}", number_text(value)))
            })
            .collect();
        let numbers = shown.iter().map(|(_, text)| text.as_str());
        let number = self.widest(numbers, at.width / 3);
        let room = (at.width - label - number - 2 * BESIDE).max(0);
        let zero = at.x + label + BESIDE + round(-least / span * f64::from(room)) as i32;
        for (index, text) in shown {
            let (name, value) = bars[index];
            let y = at.y + BAR_ROW * index as i32;
            let line = y + (BAR_ROW - BODY.1) / 2;
            let name = self.shortened(BODY, Face::Regular, name, label);
            self.text((at.x, line), BODY, Face::Regular, TEXT, &name);
            let mut end = zero;
            if value.is_finite() {
                let width = round(scaled(value) / span * f64::from(room)) as i32;
                end = zero + width.max(0);
                let bar = Rect::new(
                    zero + width.min(0),
                    y + (BAR_ROW - BAR) / 2,
                    width.abs().max(2).min(room),
                    BAR,
                );
                self.fill(bar, 3, PINK);
            }
            let text = self.shortened(BODY, Face::Regular, &text, number);
            self.text((end + BESIDE, line), BODY, Face::Regular, MUTED, &text);
        }
        height
    }

    /// The width of the longest text, or `most`.
    fn widest<'t>(&mut self, texts: impl Iterator<Item = &'t str>, most: i32) -> i32 {
        let style = BODY.style(Face::Regular);
        let mut widest = 0;
        for text in texts {
            let mut width = 0.0;
            for letter in text.chars() {
                width += self.fonts.glyph(style, letter).advance;
                if width >= most as f32 {
                    return most;
                }
            }
            widest = widest.max(ceilf(width) as i32);
        }
        widest.min(most)
    }

    /// Large text such as the time, as large as its place allows.
    pub fn clock(&mut self, at: At, text: &str, align: Align) -> i32 {
        const LEAST: u16 = SMALL.0;
        if !is_visible(text) {
            return 0;
        }
        let face = Face::Mono;
        let sample = self.fonts.width(Size(100, 0).style(face), "0").max(1.0);
        let count = text.chars().count().min(1000) as f32;
        let fitting = at.width as f32 * 100.0 / (sample * count);
        let font = (fitting as u16).clamp(LEAST, CLOCK);
        let size = Size(font, i32::from(font) * 6 / 5);
        let text = self.shortened(size, face, text, at.width);
        let page = plain(self.fonts, &text, size, face, at.width.max(1));
        let place = (at.x + align.shift((at.width - page.width).max(0)), at.y);
        let depth = i32::from(font) / 32 + 1;
        for (across, down) in [(0, depth), (0, 2 * depth), (-depth, depth), (depth, depth)] {
            self.page(&page, (place.0 + across, place.1 + down), SHADE);
        }
        self.page(&page, place, TEXT);
        page.height + 2 * depth
    }

    /// One line at a side of a space. Returns the width.
    pub(crate) fn aligned(
        &mut self,
        (x, y): (i32, i32),
        size: Size,
        face: Face,
        color: u32,
        (text, room, align): (&str, i32, Align),
    ) -> i32 {
        let text = self.shortened(size, face, text, room);
        let width = roundf(self.fonts.width(size.style(face), &text)) as i32;
        self.text((x + align.shift(room - width), y), size, face, color, &text);
        width
    }
}
