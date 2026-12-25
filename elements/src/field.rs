//! Elements that take text and numbers.

use alloc::{
    format,
    string::{String, ToString},
};
use libm::{floor, round};

use crate::{
    editor::{Edit, Editor},
    flow::At,
    font::{Face, is_visible},
    icon::Icon,
    paint::Rect,
    scene::{Button, Look, Scene},
    style::{
        BESIDE, BODY, BUTTON, EDGE, GAP, GROUND, HEADING, INSET, KNOB, LEAST_COLUMN, LINE, MUTED,
        NEAR, NUMBER, PINK, RADIUS, RED, SMALL, TEXT, TRACK,
    },
};

/// The words around a field. An empty one is not shown.
#[derive(Clone, Copy, Default)]
pub struct Field<'a> {
    pub label: &'a str,
    pub placeholder: &'a str,
    /// What is wrong with the content.
    pub error: &'a str,
}

/// Numbers that make sense, and how far apart they are.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Limits {
    pub least: f64,
    pub most: f64,
    pub step: f64,
}

/// More could not be told apart any more.
const HUGE: f64 = 1e15;

impl Limits {
    fn sane(self) -> Self {
        let least = tame(self.least, -HUGE);
        let most = tame(self.most, HUGE).max(least);
        let step = tame(self.step, 1.0).abs();
        let step = if step > 0.0 { step } else { 1.0 };
        Limits { least, most, step }
    }

    /// The closest number that is allowed.
    pub fn clean(self, value: f64) -> f64 {
        let Limits { least, most, .. } = self.sane();
        tidy(if value.is_nan() { least } else { value }).clamp(least, most)
    }

    /// What a key does to a number. With `word`, it goes ten steps.
    pub fn edit(self, value: f64, edit: Edit) -> f64 {
        let Limits { least, most, step } = self.sane();
        let value = self.clean(value);
        self.clean(match edit {
            Edit::Right { word: true } => value + step * 10.0,
            Edit::Left { word: true } => value - step * 10.0,
            Edit::Right { .. } | Edit::Up => value + step,
            Edit::Left { .. } | Edit::Down => value - step,
            Edit::Home => least,
            Edit::End => most,
            _ => value,
        })
    }

    /// The number below the pointer on a slider that was drawn there.
    pub fn at(self, slider: Rect, x: i32) -> f64 {
        let Limits { least, most, step } = self.sane();
        let room = f64::from((slider.width - KNOB).max(1));
        let left = f64::from(x) - f64::from(slider.x + KNOB / 2);
        let part = (left / room).clamp(0.0, 1.0);
        if part == 1.0 {
            return most;
        }
        self.clean(least + round(part * (most - least) / step) * step)
    }

    /// The number somebody wrote, with a point or a comma.
    pub fn read(self, text: &str) -> Option<f64> {
        let value: f64 = text.trim().replace(',', ".").parse().ok()?;
        (value.is_finite() && self.clean(value) == tidy(value)).then(|| tidy(value))
    }

    fn part(self, value: f64) -> f64 {
        let Limits { least, most, .. } = self.sane();
        if most > least {
            (self.clean(value) - least) / (most - least)
        } else {
            0.0
        }
    }
}

fn tame(value: f64, instead: f64) -> f64 {
    if value.is_nan() {
        instead
    } else {
        value.clamp(-HUGE, HUGE)
    }
}

/// Without the noise that adding decimals leaves.
fn tidy(value: f64) -> f64 {
    const DECIMALS: f64 = 1e6;
    if value.abs() < HUGE / DECIMALS {
        round(value * DECIMALS) / DECIMALS
    } else {
        value
    }
}

/// As short as possible, with at most six decimals.
pub fn number_text(value: f64) -> String {
    let value = tidy(value);
    if !value.is_finite() {
        "no value".into()
    } else if value.abs() >= HUGE {
        format!("{value:.3e}")
    } else if floor(value) == value {
        // Also turns -0 into 0.
        (value as i64).to_string()
    } else {
        let text = format!("{value:.6}");
        text.trim_end_matches('0').to_string()
    }
}

/// What the parts of a number field do.
#[derive(Clone, Copy)]
pub struct NumberActions<A> {
    pub less: A,
    pub write: A,
    pub more: A,
}

impl<A: Copy + PartialEq> Scene<'_, A> {
    /// One line of text.
    pub fn field(&mut self, at: At, field: &Field, editor: &mut Editor, action: Option<A>) -> i32 {
        self.long_field(at, field, 1, editor, action)
    }

    /// A field that shows a number of lines and scrolls if there are more.
    pub fn long_field(
        &mut self,
        at: At,
        field: &Field,
        lines: u16,
        editor: &mut Editor,
        action: Option<A>,
    ) -> i32 {
        const PADDING: i32 = (BUTTON - BODY.1) / 2;
        let label = self.label(at, field.label);
        let height = i32::from(lines.clamp(1, 100)) * BODY.1 + 2 * PADDING;
        let frame = Rect::new(at.x, at.y + label, at.width, height);
        self.frame(frame, field, action);
        let inset = INSET.min(at.width / 4);
        let area = Rect::new(
            frame.x + inset,
            frame.y + PADDING,
            frame.width - 2 * inset,
            height - 2 * PADDING,
        );
        self.content(area, field, editor, action);
        label + height + self.error(at.down(label + height), field.error)
    }

    /// A number to write, or to change in steps.
    pub fn number(
        &mut self,
        at: At,
        field: &Field,
        editor: &mut Editor,
        limits: Limits,
        actions: Option<NumberActions<A>>,
    ) -> i32 {
        let label = self.label(at, field.label);
        let frame = Rect::new(at.x, at.y + label, at.width.min(NUMBER), BUTTON);
        self.frame(frame, field, actions.map(|actions| actions.write));
        let button = BUTTON.min(frame.width / 3);
        let inset = INSET.min(frame.width / 8);
        let area = Rect::new(
            frame.x + inset,
            frame.y + (BUTTON - BODY.1) / 2,
            (frame.width - 2 * button - 2 * inset).max(0),
            BODY.1,
        );
        self.content(area, field, editor, actions.map(|actions| actions.write));

        let value = limits.read(&editor.text());
        let ends = [Edit::Home, Edit::End].map(|edit| limits.edit(0.0, edit));
        let less = actions.filter(|_| value != Some(ends[0]));
        let more = actions.filter(|_| value != Some(ends[1]));
        let steps = [
            (less.map(|actions| actions.less), Icon::Minus),
            (more.map(|actions| actions.more), Icon::Plus),
        ];
        for (index, (action, icon)) in steps.into_iter().enumerate() {
            let x = frame.right() - button * (2 - index as i32);
            let rect = Rect::new(x, frame.y, button, BUTTON);
            self.shortened_button(rect, &Button::new(action, "", Look::Quiet).icon(icon));
            self.fill(Rect::new(x, frame.y + 1, 1, BUTTON - 2), 0, LINE);
        }
        label + BUTTON + self.error(at.down(label + BUTTON), field.error)
    }

    /// A number that is only changed in steps.
    pub fn counter(
        &mut self,
        at: At,
        label: &str,
        text: &str,
        less: Option<A>,
        more: Option<A>,
    ) -> i32 {
        const LEAST: i32 = 56;
        let button = BUTTON.min(at.width / 3);
        let most = (at.width - 2 * button).max(0);
        let text = self.shortened(HEADING, Face::Bold, text, most);
        let width = self.fonts.width(HEADING.style(Face::Bold), &text) as i32;
        let middle = (width + 2 * NEAR).max(LEAST).min(most);
        let left = at.width - 2 * button - middle - GAP;
        let own = self.fonts.width(BODY.style(Face::Regular), label) as i32 + 1;
        let is_beside = is_visible(label) && left >= own.min(LEAST_COLUMN);
        let (x, y) = if is_beside {
            let down = (BUTTON - BODY.1) / 2;
            let label = self.shortened(BODY, Face::Regular, label, left);
            self.text((at.x, at.y + down), BODY, Face::Regular, TEXT, &label);
            (at.x + left + GAP, at.y)
        } else {
            (at.x, at.y + self.label(at, label))
        };
        let place = x + button + (middle - width).max(0) / 2;
        let down = (BUTTON - HEADING.1) / 2;
        self.text((place, y + down), HEADING, Face::Bold, TEXT, &text);
        for (x, action, icon) in [
            (x, less, Icon::Minus),
            (x + button + middle, more, Icon::Plus),
        ] {
            let rect = Rect::new(x, y, button, BUTTON);
            self.shortened_button(rect, &Button::new(action, "", Look::Outlined).icon(icon));
        }
        y - at.y + BUTTON
    }

    /// Chooses a number by feel. `shown` is the number with its unit.
    pub fn slider(
        &mut self,
        at: At,
        label: &str,
        value: f64,
        limits: Limits,
        shown: &str,
        action: Option<A>,
    ) -> i32 {
        const HEIGHT: i32 = 28;
        let head = self.ends(at, label, shown);
        let area = Rect::new(at.x, at.y + head, at.width, HEIGHT);
        let hover = action.is_some_and(|action| self.active(area, RADIUS, action));
        let track = Rect::new(area.x, area.y + (HEIGHT - TRACK) / 2, area.width, TRACK);
        self.fill(track, TRACK / 2, LINE);
        let knob = KNOB.min(area.width);
        let x = area.x + round(limits.part(value) * f64::from(area.width - knob)) as i32;
        let (color, on_knob) = match (action, hover) {
            (None, _) => (EDGE, EDGE),
            (_, false) => (PINK, PINK),
            (_, true) => (PINK, TEXT),
        };
        let done = Rect::new(track.x, track.y, x - track.x + knob / 2, TRACK);
        self.fill(done, TRACK / 2, color);
        let place = Rect::new(x, area.y + (HEIGHT - knob) / 2, knob, knob);
        self.fill(place, knob / 2, on_knob);
        head + HEIGHT
    }

    /// Above a field. Returns the height with the gap.
    pub(crate) fn label(&mut self, at: At, label: &str) -> i32 {
        if !is_visible(label) {
            return 0;
        }
        let place = (at.x, at.y);
        self.paragraph(place, SMALL, Face::Regular, TEXT, label, at.width) + NEAR
    }

    /// Two small texts at both ends of a line. Returns the height.
    pub(crate) fn ends(&mut self, at: At, left: &str, right: &str) -> i32 {
        if !is_visible(left) && !is_visible(right) {
            return 0;
        }
        let right = self.shortened(SMALL, Face::Regular, right, at.width / 2);
        let width = self.fonts.width(SMALL.style(Face::Regular), &right);
        let width = libm::ceilf(width) as i32;
        let place = (at.x + at.width - width, at.y);
        self.text(place, SMALL, Face::Regular, MUTED, &right);
        let left = self.shortened(SMALL, Face::Regular, left, at.width - width - BESIDE);
        self.text((at.x, at.y), SMALL, Face::Regular, TEXT, &left);
        SMALL.1
    }

    fn error(&mut self, at: At, error: &str) -> i32 {
        if !is_visible(error) {
            return 0;
        }
        let place = (at.x, at.y + NEAR);
        NEAR + self.paragraph(place, SMALL, Face::Regular, RED, error, at.width)
    }

    /// The box of a field.
    pub(crate) fn frame(&mut self, rect: Rect, field: &Field, action: Option<A>) {
        let hover = action.is_some_and(|action| self.active(rect, RADIUS, action));
        let edge = match action {
            None => LINE,
            _ if is_visible(field.error) => RED,
            _ if hover => MUTED,
            _ => EDGE,
        };
        if action.is_some() {
            self.fill(rect, RADIUS, GROUND);
        }
        self.outline(rect, RADIUS, edge, 1);
    }

    fn content(&mut self, area: Rect, field: &Field, editor: &mut Editor, action: Option<A>) {
        let focused = action.is_some() && self.focus == action;
        let mut placeholder = field.placeholder;
        if !focused && editor.letters().is_empty() {
            // Without a cursor, it begins where the text will.
            let text = self.shortened(BODY, Face::Regular, placeholder, area.width);
            self.text((area.x, area.y), BODY, Face::Regular, MUTED, &text);
            placeholder = "";
        }
        self.editor(area, editor, placeholder, focused);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const LIMITS: Limits = Limits {
        least: -1.0,
        most: 2.0,
        step: 0.1,
    };
    const BROKEN: [f64; 6] = [
        f64::NAN,
        f64::INFINITY,
        f64::NEG_INFINITY,
        f64::MAX,
        -0.0,
        1e-300,
    ];

    #[test]
    fn numbers_go_in_steps() {
        let more = Edit::Right { word: false };
        let value = (0..3).fold(0.0, |value, _| LIMITS.edit(value, more));
        assert_eq!(value, 0.3);
        assert_eq!(LIMITS.edit(value, Edit::Right { word: true }), 1.3);
        assert_eq!(LIMITS.edit(value, Edit::Left { word: true }), -0.7);
        assert_eq!(LIMITS.edit(1.95, Edit::Up), 2.0);
        assert_eq!(LIMITS.edit(0.0, Edit::Home), -1.0);
        assert_eq!(LIMITS.edit(0.0, Edit::End), 2.0);
        assert_eq!(LIMITS.edit(0.5, Edit::Insert('x')), 0.5);
    }

    #[test]
    fn a_slider_reaches_both_ends() {
        let area = Rect::new(100, 0, 100 + KNOB, 30);
        assert_eq!(LIMITS.at(area, i32::MIN / 2), -1.0);
        assert_eq!(LIMITS.at(area, 109 + 50), 0.5);
        assert_eq!(LIMITS.at(area, i32::MAX), 2.0);
        let uneven = Limits {
            least: 0.0,
            most: 10.0,
            step: 4.0,
        };
        assert_eq!(uneven.at(area, 109 + 45), 4.0);
        assert_eq!(uneven.at(area, 109 + 100), 10.0);
    }

    #[test]
    fn written_numbers_are_read() {
        assert_eq!(LIMITS.read(" 1,5 "), Some(1.5));
        for wrong in ["", "x", "3", "nan", "inf", "1e999", "-2", "1.5.2"] {
            assert_eq!(LIMITS.read(wrong), None, "{wrong}");
        }
        for (value, text) in [
            (3.0, "3"),
            (-0.0, "0"),
            (0.1 + 0.2, "0.3"),
            (-12.5, "-12.5"),
            (1e14, "100000000000000"),
            (1e300, "1.000e300"),
            (f64::NAN, "no value"),
        ] {
            assert_eq!(number_text(value), text);
        }
    }

    #[test]
    fn broken_numbers_are_harmless() {
        for least in BROKEN {
            for most in BROKEN {
                for step in BROKEN {
                    let limits = Limits { least, most, step };
                    for value in BROKEN {
                        assert!(limits.clean(value).is_finite());
                        assert!(limits.edit(value, Edit::Up).is_finite());
                        assert!(limits.at(Rect::default(), value as i32).is_finite());
                        assert!((0.0..=1.0).contains(&limits.part(value)));
                        limits.read(&number_text(value));
                    }
                }
            }
        }
    }
}
