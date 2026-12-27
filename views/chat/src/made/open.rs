//! Views that are open: their time, their keys and what changes in them.

use alloc::{boxed::Box, format, string::String};
use core::time::Duration;
use evolos_elements::font::Fonts;
use evolos_made::{Live, Made, Screen};
use evolos_protocol::{Key, ViewKind, keys};
use evolos_view_parts::{Checked, Parts};
use evolos_views::check;

use super::{Content, draft::is_in_parts, origin::Origin};
use crate::{
    app::{App, View},
    hosted::Hosted,
    web::Page,
};

/// How many views keep their values.
pub(super) const MOST_OPEN: usize = 4;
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
}

impl Open {
    fn new(origin: Origin, is_in_parts: bool, content: Content) -> Open {
        Open {
            origin,
            is_in_parts,
            content,
            page: None,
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

    /// The model corrects what went wrong when the view was used.
    pub(crate) fn repair_view(&mut self) {
        if let Some((problem, of)) = self.open.last().and_then(Open::problem)
            && self.can_ask()
        {
            self.focus = None;
            self.ask_view(format!("Repair this: {problem}"), Some(of), false);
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
            keys::TAB => _ = self.step_around(!key.shift),
            keys::LEFT if key.alt => self.previous_page(),
            _ => {}
        }
    }

    /// The keys while the focus is inside of the view.
    pub(crate) fn key_on_screen(&mut self, key: Key) {
        match key.usage {
            keys::TAB => return self.move_focus_around(!key.shift),
            keys::PAGE_UP | keys::PAGE_DOWN => {
                if let Some(scroll) = self.scroll_of_menus() {
                    return scroll.page(key.usage == keys::PAGE_DOWN);
                }
            }
            _ => {}
        }
        let layout = self.setup.layout;
        let is_used = self.on_screen(|view, fonts| view.key(fonts, key, layout));
        if is_used != Some(true) && key.usage == keys::ESCAPE {
            self.escape();
        }
    }
}
