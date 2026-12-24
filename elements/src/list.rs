//! Lists and tables. Only the visible rows cost time.

use alloc::vec::Vec;

use crate::{
    content::{Align, Tone},
    flow::At,
    font::{Face, is_visible},
    icon::Icon,
    paint::Rect,
    scene::{Button, Scene},
    style::{
        BADGE, BESIDE, BODY, BUTTON, EDGE, ICON, INSET, LINE, MUTED, NEAR, PINK, RADIUS,
        RAISED_MORE, ROW, ROW_WITH_DETAIL, SMALL, STROKE, TABLE_ROW, TEXT,
    },
};

/// A row of a list. Without an action, it only shows something.
#[derive(Clone, Copy)]
pub struct Entry<'a, A> {
    pub title: &'a str,
    pub detail: &'a str,
    /// Text at the end.
    pub trailing: &'a str,
    pub badge: Option<(Tone, &'a str)>,
    pub button: Option<Button<'a, A>>,
    pub is_selected: bool,
    pub action: Option<A>,
}

impl<A> Default for Entry<'_, A> {
    fn default() -> Self {
        Entry {
            title: "",
            detail: "",
            trailing: "",
            badge: None,
            button: None,
            is_selected: false,
            action: None,
        }
    }
}

impl<A> Entry<'_, A> {
    fn height(&self) -> i32 {
        if is_visible(self.detail) {
            ROW_WITH_DETAIL
        } else {
            ROW
        }
    }
}

/// A column of a table.
#[derive(Clone, Copy)]
pub struct Column<'a> {
    pub title: &'a str,
    pub align: Align,
    /// Share of the width.
    pub weight: u32,
}

impl<A: Copy + PartialEq> Scene<'_, A> {
    pub fn list(&mut self, at: At, entries: &[Entry<A>]) -> i32 {
        let mut height = 0;
        for (index, entry) in entries.iter().enumerate() {
            let rect = Rect::new(at.x, at.y + height, at.width, entry.height());
            height += rect.height;
            if self.shows(rect.y, rect.height) {
                self.entry(rect, entry);
                if index + 1 < entries.len() {
                    let line = Rect::new(at.x, rect.bottom() - 1, at.width, 1);
                    self.fill(line, 0, LINE);
                }
                continue;
            }
            // The keyboard also reaches what is scrolled away.
            for action in [entry.action, entry.button.and_then(|button| button.action)] {
                action.map(|action| self.reachable(rect, action));
            }
        }
        height
    }

    fn entry(&mut self, rect: Rect, entry: &Entry<A>) {
        // Leaves the line between two rows free.
        let inner = Rect::new(rect.x, rect.y + 2, rect.width, rect.height - 5);
        let mut is_focused = false;
        if let Some(action) = entry.action {
            let hover = self.reachable(inner, action);
            is_focused = self.focus == Some(action);
            if hover || entry.is_selected {
                self.fill(inner, RADIUS, RAISED_MORE);
            }
        } else if entry.is_selected {
            self.fill(inner, RADIUS, RAISED_MORE);
        }
        let inset = INSET.min(rect.width / 8);
        let left = rect.x + inset;
        let mut right = rect.right() - inset;
        let middle = |height: i32| rect.y + (rect.height - height) / 2;
        // The title keeps at least this much.
        let title = (rect.width / 3).min(right - left);
        let room = |right: i32| (right - left - title - BESIDE).max(0);

        if entry.is_selected && room(right) >= ICON {
            right -= ICON;
            self.icon((right, middle(ICON)), Icon::Check, PINK);
            right -= BESIDE;
        }
        if let Some(button) = &entry.button {
            let width = self.width_of(button).min(room(right));
            right -= width;
            let place = Rect::new(right, middle(BUTTON), width, BUTTON);
            self.shortened_button(place, button);
            right -= BESIDE;
        }
        if let Some((tone, text)) = entry.badge {
            let mark = self.mark();
            let width = self.badge_in((left, middle(BADGE)), tone, text, room(right));
            self.back_to(&mark);
            if width > 0 {
                right -= width;
                self.badge_in((right, middle(BADGE)), tone, text, width);
                right -= BESIDE;
            }
        }
        if is_visible(entry.trailing) {
            let space = room(right);
            let place = (right - space, middle(BODY.1));
            let text = (entry.trailing, space, Align::End);
            right -= self.aligned(place, BODY, Face::Regular, MUTED, text) + BESIDE;
        }

        let has_detail = is_visible(entry.detail);
        let height = BODY.1 + i32::from(has_detail) * SMALL.1;
        let y = middle(height);
        let text = self.shortened(BODY, Face::Regular, entry.title, right - left);
        self.text((left, y), BODY, Face::Regular, TEXT, &text);
        if has_detail {
            let text = self.shortened(SMALL, Face::Regular, entry.detail, right - left);
            let place = (left, y + BODY.1);
            self.text(place, SMALL, Face::Regular, MUTED, &text);
        }
        if is_focused {
            self.outline(inner, RADIUS, TEXT, STROKE);
        }
    }

    /// Rows with less cells than columns leave the others empty.
    pub fn table<Row: AsRef<[Cell]>, Cell: AsRef<str>>(
        &mut self,
        at: At,
        columns: &[Column],
        rows: &[Row],
    ) -> i32 {
        if columns.is_empty() {
            return 0;
        }
        let all: i64 = columns.iter().map(weight).sum();
        let gaps = i64::from(BESIDE) * (columns.len() as i64 - 1);
        let width = (i64::from(at.width - 2 * NEAR) - gaps).max(0);
        // Left edge, width and alignment.
        let mut places = Vec::new();
        let mut before = 0;
        for (index, column) in columns.iter().enumerate() {
            let left = width * before / all;
            before += weight(column);
            let x = i64::from(at.x + NEAR) + left + i64::from(BESIDE) * index as i64;
            if x >= i64::from(self.clip.right()) {
                break;
            }
            let room = width * before / all - left;
            places.push((x as i32, room as i32, column.align));
        }
        if self.shows(at.y, TABLE_ROW) {
            for (&(x, room, align), column) in places.iter().zip(columns) {
                let place = (x, at.y + (TABLE_ROW - BODY.1) / 2);
                let title = (column.title, room, align);
                self.aligned(place, BODY, Face::Bold, MUTED, title);
            }
            let edge = Rect::new(at.x, at.y + TABLE_ROW - 1, at.width, 1);
            self.fill(edge, 0, EDGE);
        }
        let above = (i64::from(self.clip.y) - i64::from(at.y)) / i64::from(TABLE_ROW) - 1;
        let first = above.max(0) as usize;
        let count = (self.clip.height / TABLE_ROW) as usize + 2;
        for (index, row) in rows.iter().enumerate().skip(first).take(count) {
            let y = at.y + TABLE_ROW * (index as i32 + 1);
            if !self.shows(y, TABLE_ROW) {
                continue;
            }
            for (&(x, room, align), cell) in places.iter().zip(row.as_ref()) {
                let place = (x, y + (TABLE_ROW - BODY.1) / 2);
                let cell = (cell.as_ref(), room, align);
                self.aligned(place, BODY, Face::Regular, TEXT, cell);
            }
            if index + 1 < rows.len() {
                let edge = Rect::new(at.x, y + TABLE_ROW - 1, at.width, 1);
                self.fill(edge, 0, LINE);
            }
        }
        TABLE_ROW.saturating_mul(rows.len().min(1 << 20) as i32 + 1)
    }
}

fn weight(column: &Column) -> i64 {
    column.weight.max(1).into()
}
