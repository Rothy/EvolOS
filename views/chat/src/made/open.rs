//! Views that are open: their time, their keys and what changes in them.

use alloc::{
    boxed::Box,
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
use evolos_protocol::{Key, ViewKind, keys};
use evolos_setup::keyboard;
use evolos_view_parts::{Checked, Parts};
use evolos_views::check;

use super::{Content, draft::is_in_parts, origin::Origin};
use crate::{
    app::{Action, App, View},
    hosted::Hosted,
    web::Page,
};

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
            let view = evolos_view_parts::check(&Parts::read(text).ok()?).ok()?;
            Some(Ready::Parts(view))
        } else {
            check(text).ok().map(Ready::Json)
        }
    }
}

/// A view with its values.
pub(crate) struct Open {
    pub(crate) origin: Origin,
    is_in_parts: bool,
    pub content: Content,
    /// Set if it is a web page.
    pub page: Option<Page>,
    /// What should change in it.
    pub(super) change: Editor,
    pub(super) is_change_open: bool,
}

impl Open {
    fn new(origin: Origin, is_in_parts: bool, content: Content) -> Open {
        Open {
            origin,
            is_in_parts,
            content,
            page: None,
            change: Editor::line(MAX_LETTERS),
            is_change_open: false,
        }
    }

    /// What went wrong when it was used, and which view it is.
    pub(super) fn problem(&self) -> Option<(String, Origin)> {
        let problem = self.is_in_parts.then(|| self.content.problem())??;
        Some((problem, self.origin))
    }

    pub(crate) fn hosted(&self) -> Option<&Hosted> {
        match &self.content {
            Content::Cell(view) => Some(view),
            Content::Here(_) => None,
        }
    }

    pub(crate) fn hosted_mut(&mut self) -> Option<&mut Hosted> {
        match &mut self.content {
            Content::Cell(view) => Some(view),
            Content::Here(_) => None,
        }
    }

    pub(crate) fn page_in_cell(&mut self) -> Option<(&mut Page, &mut Hosted)> {
        match (&mut self.page, &mut self.content) {
            (Some(page), Content::Cell(view)) => Some((page, view)),
            _ => None,
        }
    }
}

impl App {
    pub(crate) fn open_view(&mut self, message: usize) {
        self.open_from(Origin::Message(message));
    }

    pub(super) fn load(&mut self, origin: Origin) -> Option<Open> {
        if let Origin::Kept(id) = origin
            && let Some(kept) = self.kept.get(id)
            && let Some(address) = kept.address.clone()
        {
            let content = Content::Cell(Box::new(Hosted::new(ViewKind::Page, &address)));
            let page = Page::new(address, kept.sites.clone());
            return Some(Open {
                page: Some(page),
                ..Open::new(origin, false, content)
            });
        }
        let (now, seed) = (self.seconds(), self.seed());
        let ready = Ready::read(self.source(origin)?.0)?;
        // The next version goes on where the one before was.
        let mut before = None;
        if let Origin::Message(message) = origin
            && let Some(view) = &mut self.messages[message].view
        {
            let is_first = !core::mem::replace(&mut view.was_open, true);
            before = view.of.filter(|_| is_first);
        }
        let before = before.and_then(|of| {
            let mut open = self.open.iter();
            open.position(|open| open.origin == of && open.is_in_parts)
        });
        let is_in_parts = matches!(ready, Ready::Parts(_));
        let screen = match (ready, before) {
            (Ready::Parts(ready), Some(before)) => {
                let mut open = self.open.remove(before);
                if let Content::Here(screen) = &mut open.content {
                    screen.change(ready);
                }
                return Some(Open { origin, ..open });
            }
            (Ready::Json(view), _) => Screen::new(Made::new(view, now, seed)),
            (Ready::Parts(view), None) => Screen::parts(Live::new(view, now, seed)),
        };
        Some(Open::new(
            origin,
            is_in_parts,
            Content::Here(Box::new(screen)),
        ))
    }

    pub(crate) fn send_change(&mut self) {
        let can_ask = self.can_ask();
        if let Some(open) = self.open.last_mut()
            && can_ask
            && !open.change.is_blank()
        {
            let (text, of) = (open.change.text().trim().to_string(), open.origin);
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
            open.content.leave();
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
            match &mut open.content {
                Content::Here(screen) => screen.tick(now),
                Content::Cell(view) => view.tick(self.now),
            }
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
            let Content::Here(screen) = &open.content else {
                return None;
            };
            if !open.is_in_parts {
                let next = Duration::from_millis(SECOND - self.wall() % SECOND);
                return screen.needs_time().then_some(next);
            }
            let rest = screen.rest()?;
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
        act: impl FnOnce(&mut Content, &mut Fonts) -> R,
    ) -> Option<R> {
        let can_reach = self.is_on_screen();
        let open = self.open.last_mut().filter(|_| can_reach)?;
        if open.notice().is_some() {
            return None;
        }
        Some(act(&mut open.content, &mut self.fonts))
    }

    /// The view in its own cell had no use for this key.
    pub(crate) fn unused_key(&mut self, serial: u32, key: Key) {
        let view = self.open.last().and_then(Open::hosted);
        let is_last = view.is_some_and(|view| view.serial == serial);
        if !is_last || !self.is_on_screen() || self.focus.is_some() {
            return;
        }
        match key.usage {
            keys::ESCAPE => self.escape(),
            keys::TAB => self.move_focus_around(!key.shift),
            keys::LEFT if key.alt => self.previous_page(),
            _ => {}
        }
    }

    pub(crate) fn key_on_screen(&mut self, key: Key) {
        let layout = self.setup.layout;
        let is_page = matches!(key.usage, keys::PAGE_UP | keys::PAGE_DOWN);
        if is_page && let Some(scroll) = self.scroll_of_menus() {
            scroll.page(key.usage == keys::PAGE_DOWN);
            return;
        }
        if key.usage == keys::TAB {
            return self.move_focus_on_screen(!key.shift);
        }
        if (is_page || self.focus.is_none())
            && self.on_screen(|view, fonts| view.key(fonts, key, layout)) == Some(true)
        {
            return;
        }
        let is_enter = matches!(key.usage, keys::ENTER | keys::KEYPAD_ENTER);
        match self.focus {
            _ if key.usage == keys::ESCAPE => self.escape(),
            Some(Action::WriteChange) if is_enter => self.send_change(),
            Some(Action::WriteChange) => {
                self.hint = None;
                let edit = keyboard::edit(layout, key);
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
        let ends = [self.stops.first(), self.stops.last()];
        let is_at_end = ends[usize::from(forward)].map(|stop| stop.action) == self.focus;
        if self.focus.is_none() || is_at_end {
            self.focus = None;
            if self.on_screen(|view, _| view.step(forward)) == Some(true) {
                return;
            }
        }
        self.move_focus_around(forward);
    }

    fn move_focus_around(&mut self, forward: bool) {
        if self.focus.is_none() {
            self.on_screen(|view, _| view.leave());
        }
        let next: Option<Stop<Action>> = next_stop(&self.stops, self.focus, forward);
        if let Some(stop) = next {
            self.focus = Some(stop.action);
            self.show_in_menus(&stop);
        }
    }
}
