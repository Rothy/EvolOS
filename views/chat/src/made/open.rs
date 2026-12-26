//! Views that are open: their time, their keys and what changes in them.

use alloc::{
    format,
    string::{String, ToString},
};
use core::time::Duration;
use evolos_elements::{
    editor::Editor,
    flow::{Stop, next_stop},
    font::Fonts,
};
use evolos_made::{Live, Made, Screen};
use evolos_parts::{Checked, Parts};
use evolos_protocol::{Key, keys};
use evolos_setup::keyboard;
use evolos_views::check;

use super::draft::is_in_parts;
use crate::app::{Action, App, View};

/// How many views keep their values.
pub(super) const MOST_OPEN: usize = 4;
const MAX_LETTERS: usize = 2000;
const SECOND: u64 = 1000;
/// Between two pictures of something that moves.
const PICTURE: Duration = Duration::from_millis(16);
const LONGEST_REST: Duration = Duration::from_secs(60);

/// What a description becomes if nothing is wrong with it.
enum Ready {
    Json(evolos_views::Description),
    Parts(Checked),
}

impl Ready {
    fn read(text: &str) -> Option<Ready> {
        if is_in_parts(text) {
            let view = evolos_parts::check(&Parts::read(text).ok()?).ok()?;
            Some(Ready::Parts(view))
        } else {
            check(text).ok().map(Ready::Json)
        }
    }
}

/// A view with its values.
pub(crate) struct Open {
    pub(crate) message: usize,
    is_in_parts: bool,
    pub screen: Screen,
    /// What should change in it.
    pub(super) change: Editor,
    pub(super) is_change_open: bool,
}

impl Open {
    /// What went wrong when it was used, and the message it is in.
    pub(super) fn problem(&self) -> Option<(String, usize)> {
        let problem = self.is_in_parts.then(|| self.screen.problem())??;
        Some((problem.to_string(), self.message))
    }
}

impl App {
    pub(crate) fn open_view(&mut self, message: usize) {
        let old = self.open.iter().position(|open| open.message == message);
        let open = if let Some(old) = old {
            self.open.remove(old)
        } else {
            let (now, seed) = (self.seconds(), self.seed());
            let Some(answer) = self.messages.get_mut(message) else {
                return;
            };
            let (Some(ready), Some(view)) = (Ready::read(&answer.text), &mut answer.view) else {
                return;
            };
            let is_first = !core::mem::replace(&mut view.was_open, true);
            // The next version goes on where the one before was.
            let before = view.of.filter(|_| is_first);
            let before = before.and_then(|of| {
                let mut open = self.open.iter();
                open.position(|open| open.message == of && open.is_in_parts)
            });
            match (ready, before) {
                (Ready::Parts(ready), Some(before)) => {
                    let mut open = self.open.remove(before);
                    open.screen.change(ready);
                    open.message = message;
                    open
                }
                (ready, _) => {
                    if self.open.len() == MOST_OPEN {
                        self.open.remove(0);
                    }
                    let is_in_parts = matches!(ready, Ready::Parts(_));
                    let screen = match ready {
                        Ready::Json(view) => Screen::new(Made::new(view, now, seed)),
                        Ready::Parts(view) => Screen::parts(Live::new(view, now, seed)),
                    };
                    Open {
                        message,
                        is_in_parts,
                        screen,
                        change: Editor::line(MAX_LETTERS),
                        is_change_open: false,
                    }
                }
            }
        };
        self.open.push(open);
        self.show(View::Made(message));
    }

    pub(crate) fn send_change(&mut self) {
        let can_ask = self.can_ask();
        if let Some(open) = self.open.last_mut()
            && can_ask
            && !open.change.is_blank()
        {
            let (text, of) = (open.change.text().trim().to_string(), open.message);
            open.change.clear();
            self.close_change();
            self.ask_view(text, Some(of), false);
        }
    }

    pub(crate) fn toggle_change(&mut self) {
        if self.close_change() {
            return;
        }
        if let Some(open) = self.open.last_mut() {
            open.is_change_open = true;
            open.screen.leave();
            self.focus = Some(Action::WriteChange);
        }
    }

    /// Returns whether it was open. What is written there stays.
    pub(crate) fn close_change(&mut self) -> bool {
        let is_shown = matches!(self.view, View::Made(_));
        let open = self.open.last_mut().filter(|_| is_shown);
        let was_open = open.is_some_and(|open| core::mem::take(&mut open.is_change_open));
        if was_open {
            self.focus = None;
        }
        was_open
    }

    /// The model corrects what went wrong when the view was used.
    pub(crate) fn repair_view(&mut self) {
        if let Some((problem, of)) = self.open.last().and_then(Open::problem)
            && self.can_ask()
        {
            self.focus = None;
            self.ask_view(format!("Repair this: {problem}"), Some(of), false);
        }
    }

    pub(crate) fn write_change(&mut self) {
        self.focus = Some(Action::WriteChange);
        if let Some(open) = self.open.last_mut() {
            open.change.point(&mut self.fonts, self.pointer);
        }
    }

    /// In milliseconds. Without a known time, the steady clock has to do.
    fn wall(&self) -> u64 {
        let steady = self.now.as_millis().try_into().unwrap_or(u64::MAX);
        self.setup.clock.on_the_wall().unwrap_or(steady)
    }

    fn seconds(&self) -> f64 {
        self.wall() as f64 / SECOND as f64
    }

    fn seed(&self) -> u64 {
        self.wall() ^ (self.now.as_nanos() as u64).rotate_left(32)
    }

    pub(crate) fn tick_views(&mut self) {
        let now = self.seconds();
        for open in &mut self.open {
            open.screen.tick(now);
        }
    }

    /// Until an open view needs the time again. Only the one that is shown gets
    /// it more often than every second.
    pub(crate) fn rest_of_views(&self) -> Option<Duration> {
        let shown = self
            .open
            .len()
            .checked_sub(1)
            .filter(|_| self.is_on_screen());
        let rests = self.open.iter().enumerate().filter_map(|(index, open)| {
            if !open.is_in_parts {
                let next = Duration::from_millis(SECOND - self.wall() % SECOND);
                return open.screen.needs_time().then_some(next);
            }
            let rest = open.screen.rest()?;
            let rest = Duration::try_from_secs_f64(rest).unwrap_or(LONGEST_REST);
            let least = if shown == Some(index) {
                PICTURE
            } else {
                Duration::from_millis(SECOND)
            };
            Some(rest.max(least))
        });
        rests.min()
    }

    /// Whether the keys and the pointer can reach a made view.
    pub(crate) fn is_on_screen(&self) -> bool {
        matches!(self.view, View::Made(_)) && self.question.is_none() && !self.is_covered()
    }

    pub(crate) fn on_screen<R>(
        &mut self,
        act: impl FnOnce(&mut Screen, &mut Fonts) -> R,
    ) -> Option<R> {
        let can_reach = self.is_on_screen();
        let open = self.open.last_mut().filter(|_| can_reach)?;
        Some(act(&mut open.screen, &mut self.fonts))
    }

    pub(crate) fn key_on_screen(&mut self, key: Key) {
        let edit = keyboard::edit(self.setup.layout, key);
        let is_page = matches!(key.usage, keys::PAGE_UP | keys::PAGE_DOWN);
        if is_page && self.shown.is_some() && self.panel_scroll.limit > 0 {
            self.panel_scroll.page(key.usage == keys::PAGE_DOWN);
            return;
        }
        if key.usage == keys::TAB {
            return self.move_focus_on_screen(!key.shift);
        }
        if (is_page || self.focus.is_none())
            && self.on_screen(|screen, fonts| screen.key(fonts, key, edit)) == Some(true)
        {
            return;
        }
        let is_enter = matches!(key.usage, keys::ENTER | keys::KEYPAD_ENTER);
        match self.focus {
            _ if key.usage == keys::ESCAPE => self.escape(),
            Some(Action::WriteChange) if is_enter => self.send_change(),
            Some(Action::WriteChange) => {
                self.hint = None;
                if let (Some(edit), Some(open)) = (edit, self.open.last_mut()) {
                    open.change.edit(&mut self.fonts, edit);
                }
            }
            Some(action) if is_enter || key.usage == keys::SPACE => self.act(action),
            _ => {}
        }
    }

    /// The focus goes through the view, then through what is around it.
    fn move_focus_on_screen(&mut self, forward: bool) {
        let step = |screen: &mut Screen, _: &mut Fonts| screen.step(forward);
        let ends = [self.stops.first(), self.stops.last()];
        let is_at_end = ends[usize::from(forward)].map(|stop| stop.action) == self.focus;
        if self.focus.is_none() || is_at_end {
            self.focus = None;
            if self.on_screen(step) == Some(true) {
                return;
            }
            self.on_screen(|screen, _| screen.leave());
        }
        let next: Option<Stop<Action>> = next_stop(&self.stops, self.focus, forward);
        if let Some(stop) = next {
            self.focus = Some(stop.action);
            self.panel_scroll.show(&stop);
        }
    }
}
