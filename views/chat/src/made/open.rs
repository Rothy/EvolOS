//! Views that are open: their time, their keys and what changes in them.

use alloc::{format, string::String};
use evolos_made::Ready;
use evolos_protocol::{Key, ViewKind, keys};
use evolos_setup::keyboard;

use super::{cell::names, origin::Origin};
use crate::{
    afar::Look,
    app::{App, View},
    hosted::Hosted,
    web::Page,
};

/// How many views keep their values.
pub(super) const MOST_OPEN: usize = 4;

/// A view in its cell.
pub(crate) struct Open {
    pub(crate) origin: Origin,
    is_in_parts: bool,
    pub content: Hosted,
    /// Set if it is a web page.
    pub page: Option<Page>,
    /// Set if it is the screen of another computer.
    pub look: Option<Look>,
}

impl Open {
    pub(crate) fn afar(origin: Origin, content: Hosted, look: Look) -> Open {
        Open {
            origin,
            is_in_parts: false,
            content,
            page: None,
            look: Some(look),
        }
    }

    /// What went wrong when it was used, and which view it is.
    pub(super) fn problem(&self) -> Option<(String, Origin)> {
        let problem = &self.content.problem;
        let has_problem = self.is_in_parts && !problem.is_empty();
        has_problem.then(|| (problem.clone(), self.origin))
    }

    pub(crate) fn page_in_cell(&mut self) -> Option<(&mut Page, &mut Hosted)> {
        Some((self.page.as_mut()?, &mut self.content))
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
            let (has_scripts, has_cookies) = (kept.has_scripts, kept.has_cookies);
            let content = Hosted::new(ViewKind::Page, &address, has_scripts);
            let mut page = Page::new(address, kept.sites.clone());
            page.set_scripts(has_scripts);
            page.set_cookies(has_cookies);
            return Some(Open {
                origin,
                is_in_parts: false,
                content,
                page: Some(page),
                look: None,
            });
        }
        if origin == Origin::Camera {
            return Some(Open {
                origin,
                is_in_parts: false,
                content: self.camera_view()?,
                page: None,
                look: None,
            });
        }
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
        let names = names(&ready);
        if let Some(before) = before.filter(|_| is_in_parts) {
            let mut open = self.open.remove(before);
            open.content.change(names);
            return Some(Open { origin, ..open });
        }
        Some(Open {
            origin,
            is_in_parts,
            content: Hosted::made(names),
            page: None,
            look: None,
        })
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

    pub(crate) fn tick_views(&mut self) {
        for open in &mut self.open {
            open.content.tick(self.now);
        }
        self.watch_steps();
    }

    /// Whether the keys and the pointer can reach a made view.
    pub(crate) fn is_on_screen(&self) -> bool {
        matches!(self.view, View::Made(_)) && self.question.is_none() && !self.is_covered()
    }

    pub(crate) fn on_screen<R>(&mut self, act: impl FnOnce(&mut Hosted) -> R) -> Option<R> {
        let can_reach = self.is_on_screen();
        let open = self.open.last_mut().filter(|_| can_reach)?;
        if open.notice().is_some() {
            return None;
        }
        Some(act(&mut open.content))
    }

    /// The view had no use for this key.
    pub(crate) fn unused_key(&mut self, serial: u32, key: Key) {
        let is_meant = self.still_means(key);
        let view = self.open.last();
        let is_last = view.is_some_and(|open| open.content.serial == serial);
        if !is_meant || !is_last || !self.is_on_screen() || self.focus.is_some() {
            return;
        }
        match key.usage {
            keys::ESCAPE => self.escape(),
            keys::TAB => {
                self.leave_focus();
                self.step_around(!key.shift);
                // The person chose it with this key, which only comes back now.
                self.has_chosen();
            }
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
        let letter = keyboard::letter(self.layout(), key);
        let is_used = self.on_screen(|view| view.key(key, letter));
        if is_used == Some(true) {
            self.has_sent(key);
        }
        if is_used != Some(true) && key.usage == keys::ESCAPE {
            self.escape();
        }
    }
}
