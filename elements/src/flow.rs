//! Places elements below and next to each other, and scrolls them.

use alloc::vec::Vec;

use crate::{
    paint::Rect,
    scene::Scene,
    style::{APART, BODY, EDGE, GAP, LEAST_COLUMN, MARGIN, NEAR, SCROLLBAR, SMALL},
};

/// Where an element begins and how wide it may be. Every element returns the
/// height it needed.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct At {
    pub x: i32,
    pub y: i32,
    pub width: i32,
}

impl At {
    pub fn new(x: i32, y: i32, width: i32) -> Self {
        let width = width.max(0);
        At { x, y, width }
    }

    pub(crate) fn down(self, by: i32) -> Self {
        At {
            y: self.y + by,
            ..self
        }
    }
}

/// Elements below each other.
pub struct Flow {
    at: At,
    height: i32,
}

impl Flow {
    pub fn new(at: At) -> Self {
        Flow { at, height: 0 }
    }

    pub fn add(&mut self, draw: impl FnOnce(At) -> i32) {
        self.after(GAP, draw);
    }

    /// Belongs to the element above.
    pub fn near(&mut self, draw: impl FnOnce(At) -> i32) {
        self.after(NEAR, draw);
    }

    /// Begins another subject.
    pub fn apart(&mut self, draw: impl FnOnce(At) -> i32) {
        self.after(APART, draw);
    }

    fn after(&mut self, gap: i32, draw: impl FnOnce(At) -> i32) {
        let gap = if self.height > 0 { gap } else { 0 };
        let height = draw(self.at.down(self.height + gap));
        if height > 0 {
            self.height += gap + height;
        }
    }

    pub fn height(&self) -> i32 {
        self.height
    }
}

/// Elements next to each other. Without enough width, they go below each other.
pub struct Row {
    flow: Flow,
    /// Left edge and width.
    columns: Vec<(i32, i32)>,
    next: usize,
    highest: i32,
}

impl Row {
    /// One column for each weight. Equal weights give equal columns.
    pub fn new(at: At, weights: &[u32]) -> Self {
        let weights = weights.iter().map(|&weight| i64::from(weight.max(1)));
        let count = weights.len() as i64;
        let all: i64 = weights.clone().sum::<i64>().max(1);
        let width = i64::from(at.width) - i64::from(GAP) * (count - 1);
        let mut columns = Vec::new();
        let mut before = 0;
        for (index, weight) in weights.enumerate() {
            let left = width * before / all;
            before += weight;
            let right = width * before / all;
            let x = i64::from(at.x) + left + index as i64 * i64::from(GAP);
            columns.push((x as i32, (right - left) as i32));
        }
        if columns.iter().any(|&(_, width)| width < LEAST_COLUMN) || columns.is_empty() {
            columns = Vec::from([(at.x, at.width)]);
        }
        Row {
            flow: Flow::new(at),
            columns,
            next: 0,
            highest: 0,
        }
    }

    pub fn add(&mut self, draw: impl FnOnce(At) -> i32) {
        if self.next == self.columns.len() {
            self.end_line();
        }
        let (x, width) = self.columns[self.next];
        let gap = if self.flow.height > 0 { GAP } else { 0 };
        let y = self.flow.at.y + self.flow.height + gap;
        self.highest = self.highest.max(draw(At { x, y, width }));
        self.next += 1;
    }

    /// For a button next to a field with a label.
    pub fn under_label(&mut self, draw: impl FnOnce(At) -> i32) {
        const LABEL: i32 = SMALL.1 + NEAR;
        if self.columns.len() == 1 {
            return self.add(draw);
        }
        self.add(|at| LABEL + draw(at.down(LABEL)));
    }

    fn end_line(&mut self) {
        let height = self.highest;
        self.flow.add(|_| height);
        (self.next, self.highest) = (0, 0);
    }

    pub fn height(mut self) -> i32 {
        self.end_line();
        self.flow.height
    }
}

/// A part of the screen with more content than space.
#[derive(Clone, Debug, Default)]
pub struct Scroll {
    /// Pixels that are scrolled away.
    pub top: i32,
    /// Largest useful `top`.
    pub limit: i32,
    pub area: Rect,
    /// Follows new content at the end.
    pub follows: bool,
}

impl Scroll {
    pub fn by(&mut self, pixels: i32) {
        self.top = self.top.saturating_add(pixels).clamp(0, self.limit);
        self.follows = self.top == self.limit;
    }

    /// Steps as a mouse reports them, upwards if positive.
    pub fn wheel(&mut self, steps: i32) {
        const STEP: i32 = 78;
        let pixels = steps.saturating_neg().saturating_mul(STEP);
        self.by(pixels.clamp(-5000, 5000));
    }

    pub fn page(&mut self, down: bool) {
        let page = (self.area.height - BODY.1 * 2).max(BODY.1);
        self.by(if down { page } else { -page });
    }

    /// Tells how high the content is and where it is shown.
    pub fn fit(&mut self, content: i32, area: Rect) {
        self.area = area;
        self.limit = (content - area.height).max(0);
        self.top = if self.follows {
            self.limit
        } else {
            self.top.min(self.limit)
        };
    }

    /// Moves something into view if it belongs to this part of the screen.
    pub fn show<A>(&mut self, stop: &Stop<A>) {
        if stop.clip.is_empty() || stop.clip != self.area {
            return;
        }
        let area = stop.area.grown(MARGIN);
        let above = area.y - self.area.y;
        let below = area.bottom() - self.area.bottom();
        if above < 0 {
            self.by(above);
        } else if below > 0 {
            self.by(below.min(above));
        }
    }
}

/// Something that can be used.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Stop<A> {
    pub action: A,
    pub area: Rect,
    /// The part of the screen that shows it.
    pub clip: Rect,
}

/// Whether no further stop follows in this direction.
pub fn is_at_end<A: Copy + PartialEq>(stops: &[Stop<A>], focus: Option<A>, forward: bool) -> bool {
    let end = if forward { stops.last() } else { stops.first() };
    end.is_none_or(|stop| Some(stop.action) == focus)
}

/// Where the focus goes with the Tab key.
pub fn next_stop<A: Copy + PartialEq>(
    stops: &[Stop<A>],
    focus: Option<A>,
    forward: bool,
) -> Option<Stop<A>> {
    let now = stops.iter().position(|stop| Some(stop.action) == focus);
    let next = match (now, forward) {
        (None, true) => 0,
        (None, false) => stops.len().checked_sub(1)?,
        (Some(now), true) => (now + 1) % stops.len(),
        (Some(now), false) => (now + stops.len() - 1) % stops.len(),
    };
    stops.get(next).copied()
}

impl<A: Copy + PartialEq> Scene<'_, A> {
    /// Draws a column in the middle of an area, with a margin around it.
    pub fn scroll(
        &mut self,
        area: Rect,
        width: i32,
        scroll: &mut Scroll,
        mut draw: impl FnMut(&mut Self, At) -> i32,
    ) {
        let area = area.intersection(self.clip);
        let around = core::mem::replace(&mut self.clip, area);
        let width = width.min(area.width - 2 * MARGIN).max(0);
        let x = area.x + (area.width - width) / 2;
        let mark = self.mark();
        // Only the second time, the new height is known.
        for _ in 0..2 {
            let top = scroll.top;
            let height = draw(self, At::new(x, area.y + MARGIN - top, width));
            scroll.fit(height + 2 * MARGIN, area);
            if scroll.top == top {
                break;
            }
            self.back_to(&mark);
        }
        self.thumb(scroll);
        self.clip = around;
    }

    /// Shows how much is scrolled away.
    pub(crate) fn thumb(&mut self, scroll: &Scroll) {
        let area = scroll.area;
        if scroll.limit > 0 {
            let content = i64::from(scroll.limit) + i64::from(area.height);
            let room = i64::from(area.height - 2 * NEAR).max(0);
            let height = (room * i64::from(area.height) / content).max(room.min(APART.into()));
            let y = (room - height) * i64::from(scroll.top) / i64::from(scroll.limit);
            let bar = Rect::new(
                area.right() - SCROLLBAR - NEAR,
                area.y + NEAR + y as i32,
                SCROLLBAR,
                height as i32,
            );
            self.fill(bar, SCROLLBAR / 2, EDGE);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{font::Fonts, scene::Look};

    #[test]
    fn a_flow_keeps_its_gaps() {
        let mut flow = Flow::new(At::new(10, 100, 50));
        let mut places = Vec::new();
        let mut draw = |at: At, height| {
            places.push(at.y);
            height
        };
        flow.add(|at| draw(at, 0));
        flow.apart(|at| draw(at, 20));
        flow.near(|at| draw(at, 0));
        flow.near(|at| draw(at, 20));
        flow.add(|at| draw(at, 20));
        assert_eq!(places, [100, 100, 120 + NEAR, 120 + NEAR, 140 + NEAR + GAP]);
        assert_eq!(flow.height(), 60 + NEAR + GAP);
        assert_eq!(At::new(0, 0, -5).width, 0);
    }

    #[test]
    fn a_row_fills_its_width() {
        let columns = |width, weights: &[u32], count| {
            let mut row = Row::new(At::new(0, 0, width), weights);
            let mut places = Vec::new();
            for index in 0..count {
                row.add(|at| {
                    places.push(at);
                    10 * (index + 1)
                });
            }
            (places, row.height())
        };
        let (places, height) = columns(616, &[1, 3], 3);
        assert_eq!(places[0], At::new(0, 0, 150));
        assert_eq!(places[1], At::new(166, 0, 450));
        assert_eq!(places[2], At::new(0, 20 + GAP, 150));
        assert_eq!(height, 20 + GAP + 30);
        let (places, height) = columns(LEAST_COLUMN * 2, &[1, 1], 2);
        assert_eq!(places[1], At::new(0, 10 + GAP, LEAST_COLUMN * 2));
        assert_eq!(height, 30 + GAP);
        for weights in [&[] as &[u32], &[0, 0], &[u32::MAX; 300]] {
            assert_eq!(columns(300, weights, 3).0.len(), 3);
        }
        assert_eq!(columns(0, &[1], 0), (Vec::new(), 0));
    }

    #[test]
    fn scrolling_stays_inside() {
        let mut scroll = Scroll::default();
        scroll.fit(1000, Rect::new(0, 0, 100, 300));
        scroll.by(i32::MAX);
        assert_eq!((scroll.top, scroll.follows), (700, true));
        scroll.fit(1200, scroll.area);
        assert_eq!(scroll.top, 900);
        scroll.wheel(i32::MAX);
        assert_eq!((scroll.top, scroll.follows), (0, false));
        scroll.wheel(-1);
        scroll.page(true);
        assert_eq!(scroll.top, 78 + 300 - 52);
        scroll.wheel(i32::MIN);
        scroll.fit(10, scroll.area);
        assert_eq!(scroll.top, 0);
    }

    #[test]
    fn the_keyboard_reaches_what_is_scrolled_away() {
        let mut fonts = Fonts::new();
        let area = Rect::new(0, 50, 300, 200);
        let mut scroll = Scroll::default();
        let mut focus = None;
        for expected in (0..30).chain(0..2) {
            let mut scene = Scene::new(&mut fonts, Rect::new(0, 0, 300, 300));
            scene.button((0, 0), 0, "Outside", Look::Quiet);
            scene.scroll(area, 200, &mut scroll, |scene, at| {
                let mut flow = Flow::new(at);
                for index in 1..30 {
                    flow.add(|at| {
                        scene.button((at.x, at.y), index, "Inside", Look::Quiet);
                        36
                    });
                }
                flow.height()
            });
            let drawn = scene.finish();
            assert!(drawn.hits.iter().all(|hit| hit.0.bottom() <= 250));
            if let Some(focus) = focus {
                let hit = drawn.hits.iter().find(|hit| hit.1 == focus);
                assert_eq!(hit.expect("a visible focus").0.height, 36);
            }
            let next = next_stop(&drawn.stops, focus, true).unwrap();
            let top = scroll.top;
            scroll.show(&next);
            assert!(next.action > 0 || scroll.top == top);
            focus = Some(next.action);
            assert_eq!(focus, Some(expected));
        }
        assert_eq!(next_stop::<u8>(&[], Some(1), false), None);
    }
}
