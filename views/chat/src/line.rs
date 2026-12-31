//! One line to the model at the lower end of every view. It opens to the whole
//! conversation: beside the view on a wide screen, over its lower half on others.

mod draw;
mod sight;
mod steps;

use alloc::string::String;
use evolos_elements::{
    flow::{is_at_end, next_stop},
    paint::Rect,
    style::{BESIDE, BUTTON},
};
use evolos_protocol::{Key, keys};

use crate::{
    app::{Action, App, View},
    view::{HEADER, PANEL},
};
pub(crate) use sight::{LITTLE, MUCH, framed, without_frame};
pub(crate) use steps::Steps;

/// How high it is while it is closed.
const STRIP: i32 = BUTTON + 2 * BESIDE;
/// From this width on, the conversation has room beside a view.
const WIDE: i32 = 1200;
/// Below this height, a part of the screen is too little for a conversation.
const LOW: i32 = 420;
/// Touching the upper edge of a full screen shows the header.
const EDGE_OF_SCREEN: i32 = 2;
const K: u8 = keys::A + 10;

#[derive(Default)]
pub(crate) struct Line {
    pub(crate) is_open: bool,
    /// The next message says what should change in the open view.
    pub(crate) changes: bool,
    /// The open view has the screen for itself.
    pub(crate) is_full: bool,
    /// The pointer called for the header.
    peeks: bool,
    /// What the model on this PC read last about a view. It remembers that.
    pub(crate) told: Option<String>,
    /// The view that the last question was about, if a model can use it.
    asked_at: Option<View>,
}

/// How a view and the line share the screen.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Places {
    pub(crate) view: Rect,
    pub(crate) line: Option<Rect>,
    is_column: bool,
}

impl App {
    /// Every view has the line, unless there is a reason not to.
    pub(crate) fn has_line(&self) -> bool {
        match self.view {
            // It is the conversation itself.
            View::Chat => false,
            // The first start leads through a few steps, one after the other.
            View::Setup => self.setup.is_finished,
            View::Devices
            | View::Automation
            | View::Tasks
            | View::Music
            | View::Workshop
            | View::Analysis => true,
            View::Made(_) => !self.line.is_full && !self.is_covered(),
        }
    }

    pub(crate) fn has_header(&self) -> bool {
        !self.line.is_full || self.line.peeks
    }

    pub(crate) fn places(&self) -> Places {
        let (width, height) = self.size;
        let whole = Rect::new(0, 0, width, height);
        let is_framed = matches!(self.view, View::Made(_)) && !self.line.is_full;
        let base = if is_framed {
            let menus = self.menus(whole);
            let (left, right) = menus.map_or((0, width), |(views, cells)| (views.right(), cells.x));
            Rect::new(left, HEADER, right - left, (height - HEADER).max(0))
        } else {
            whole
        };
        let above = (base.height - STRIP).max(0);
        let is_column = self.line.is_open && base.width >= WIDE;
        let (view, line) = if !self.has_line() {
            (base, None)
        } else if is_column {
            let width = base.width - PANEL;
            let line = Rect::new(base.x + width, base.y, PANEL, base.height);
            (Rect { width, ..base }, Some(line))
        } else {
            let mut height = base.height - above;
            if self.line.is_open {
                let most = if base.height < LOW {
                    base.height
                } else {
                    base.height * 11 / 20
                };
                height = height.max(most);
            }
            let line = Rect::new(base.x, base.bottom() - height, base.width, height);
            let height = above;
            (Rect { height, ..base }, Some(line))
        };
        Places {
            view,
            line,
            is_column,
        }
    }

    /// The focus of the text field. In the chat, it is the usual one.
    pub(crate) fn field(&self) -> Option<Action> {
        self.has_line().then_some(Action::Write)
    }

    /// The model has something to say that a single line cannot show.
    pub(crate) fn show_conversation(&mut self) {
        if self.view != View::Chat {
            self.line.is_open = true;
            self.scroll.follows = true;
        }
    }

    /// The next view begins as usual. Beside it, the conversation can stay.
    pub(crate) fn settle_line(&mut self) {
        self.line.changes = false;
        self.line.is_full = false;
        self.line.peeks = false;
        self.line.is_open &= self.size.0 >= WIDE;
        self.builds &= self.view == View::Chat;
    }

    pub(crate) fn toggle_line(&mut self) {
        self.line.is_open = !self.line.is_open;
        self.leave_focus();
        self.focus = self.field().filter(|_| self.line.is_open);
    }

    pub(crate) fn toggle_change(&mut self) {
        self.line.changes = !self.line.changes;
        self.line.is_full = false;
        self.leave_focus();
        self.focus = self.field().filter(|_| self.line.changes);
    }

    pub(crate) fn toggle_full(&mut self) {
        if let View::Made(_) = self.view {
            self.line.is_full = !self.line.is_full;
            self.line.peeks = false;
            self.shown = None;
            self.focus = None;
        }
    }

    /// What covers a part of the view goes first.
    fn close_sheet(&mut self) -> bool {
        let places = self.places();
        let covers = self.line.is_open && places.line.is_some() && !places.is_column;
        if covers {
            self.line.is_open = false;
            self.line.changes = false;
            self.focus = None;
        }
        covers
    }

    /// Keys that work wherever the focus is.
    pub(crate) fn key_of_line(&mut self, key: Key) -> bool {
        match key.usage {
            K if key.control && self.view != View::Chat => {
                let is_there = self.focus == Some(Action::Write);
                self.line.is_full = false;
                if self.is_covered() {
                    self.shown = None;
                }
                self.leave_focus();
                self.focus = self.field().filter(|_| !is_there);
                true
            }
            keys::F11 if matches!(self.view, View::Made(_)) => {
                self.toggle_full();
                true
            }
            keys::ESCAPE if self.shown.is_none() => self.close_sheet(),
            _ => false,
        }
    }

    /// In a full screen, the header comes when the pointer asks for it.
    pub(crate) fn peek(&mut self) {
        let reach = if self.line.peeks {
            HEADER
        } else {
            EDGE_OF_SCREEN
        };
        self.line.peeks = self.line.is_full && (0..reach).contains(&self.pointer.1);
    }

    pub(crate) fn is_over_line(&self) -> bool {
        let line = self.places().line;
        line.is_some_and(|line| line.contains(self.pointer))
    }

    pub(crate) fn is_in_system_view(&self) -> bool {
        let is_one = !matches!(self.view, View::Chat | View::Made(_));
        is_one && self.question.is_none()
    }

    /// The focus is in the line or in the header, not in the view.
    pub(crate) fn is_around_view(&self) -> bool {
        self.focus.is_some() && (self.is_in_system_view() || self.is_on_screen())
    }

    /// No element of the open view has the focus any more.
    pub(crate) fn leave_focus(&mut self) {
        match self.view {
            View::Chat => {}
            View::Setup => self.setup.leave_focus(),
            View::Devices => self.devices.leave_focus(),
            View::Automation => self.automation.leave_focus(),
            View::Tasks => self.tasks.leave_focus(),
            View::Music => self.player.leave_focus(),
            View::Workshop => self.workshop.leave_focus(),
            View::Analysis => self.analysis.leave_focus(),
            View::Made(_) => _ = self.on_screen(|view| view.leave()),
        }
    }

    /// Moves the focus inside of the open view, or leaves it at its end.
    fn step_in_view(&mut self, forward: bool) -> bool {
        let is_at_end = match self.view {
            View::Chat => true,
            View::Setup => self.setup.is_at_end(forward),
            View::Devices => self.devices.is_at_end(forward),
            View::Automation => self.automation.is_at_end(forward),
            View::Tasks => self.tasks.is_at_end(forward),
            View::Music => self.player.is_at_end(forward),
            View::Workshop => self.workshop.is_at_end(forward),
            View::Analysis => self.analysis.is_at_end(forward),
            View::Made(_) => self.on_screen(|view| view.step(forward)) != Some(true),
        };
        if is_at_end {
            self.leave_focus();
            return false;
        }
        match self.view {
            View::Setup => self.setup.move_focus(forward),
            View::Devices => self.devices.move_focus(forward),
            View::Automation => self.automation.move_focus(forward),
            View::Tasks => self.tasks.move_focus(forward),
            View::Music => self.player.move_focus(forward),
            View::Workshop => self.workshop.move_focus(forward),
            View::Analysis => self.analysis.move_focus(forward),
            View::Chat | View::Made(_) => {}
        }
        true
    }

    /// The focus goes through the view, then through what is around it.
    pub(crate) fn move_focus_around(&mut self, forward: bool) {
        if self.focus.is_none() || is_at_end(&self.stops, self.focus, forward) {
            self.focus = None;
            if self.step_in_view(forward) {
                return;
            }
        }
        if !self.step_around(forward) {
            self.step_in_view(forward);
        }
    }

    /// Moves the focus only through what is around the view.
    pub(crate) fn step_around(&mut self, forward: bool) -> bool {
        let Some(stop) = next_stop(&self.stops, self.focus, forward) else {
            return false;
        };
        self.focus = Some(stop.action);
        self.show_in_menus(&stop);
        self.scroll.show(&stop);
        true
    }

    pub(crate) fn key_around(&mut self, key: Key) {
        match (key.usage, self.focus) {
            (keys::ESCAPE, _) => self.escape(),
            (keys::TAB, _) => self.move_focus_around(!key.shift),
            (keys::PAGE_UP | keys::PAGE_DOWN, _) => {
                let is_down = key.usage == keys::PAGE_DOWN;
                if let Some(scroll) = self.scroll_of_menus() {
                    scroll.page(is_down);
                } else if self.line.is_open {
                    self.scroll.page(is_down);
                } else {
                    self.on_screen(|view| view.key(key, None));
                }
            }
            (_, Some(Action::Write)) => self.edit(key),
            (keys::ENTER | keys::KEYPAD_ENTER | keys::SPACE, Some(action)) => self.press(action),
            _ => {}
        }
    }
}

#[cfg(test)]
mod tests;
