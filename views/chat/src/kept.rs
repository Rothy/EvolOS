//! The views of the user, as the menu shows them and the stick keeps them.

pub(crate) mod menu;
mod name;
mod record;

use alloc::{format, string::String, vec, vec::Vec};
use core::cmp::Reverse;
use evolos_protocol::{MAX_TEXT, Saving, ViewsEvent, ViewsRequest};
use evolos_saved::{MAX_VIEW, MAX_VIEWS};

const DAY: u64 = 86_400_000;
const DAYS: u64 = 30;
/// Belongs to EvolOS and is always there.
pub(crate) const SETUP: u32 = 0;

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(crate) struct Kept {
    pub id: u32,
    pub name: String,
    pub icon: String,
    /// Its name in the catalog, if it comes from there.
    pub entry: Option<String>,
    pub text: String,
    place: Option<u8>,
    last: u64,
    /// How often on which day, only of the last days.
    opened: Vec<(u64, u32)>,
    is_saved: bool,
}

pub(crate) struct NewView {
    pub name: String,
    pub icon: String,
    pub entry: Option<String>,
    pub text: String,
}

pub(crate) struct Views {
    views: Vec<Kept>,
    last_id: u32,
    arriving: Vec<u8>,
    /// Hold something that a newer EvolOS wrote.
    foreign: Vec<u8>,
    can_save: bool,
    cannot_save: bool,
    too_large: Option<String>,
}

impl Default for Views {
    fn default() -> Self {
        let setup = Kept {
            id: SETUP,
            name: "EvolOS Setup".into(),
            is_saved: true,
            ..Kept::default()
        };
        Self {
            views: vec![setup],
            last_id: SETUP,
            arriving: Vec::new(),
            foreign: Vec::new(),
            can_save: false,
            cannot_save: false,
            too_large: None,
        }
    }
}

impl Views {
    pub fn connected(&mut self) {
        self.can_save = false;
        self.arriving.clear();
        self.foreign.clear();
    }

    /// Whether the stick just began to refuse views.
    pub fn event(&mut self, event: ViewsEvent) -> bool {
        match event {
            ViewsEvent::Content { place, data, last } => {
                if self.arriving.len() + data.len() <= MAX_VIEW {
                    self.arriving.extend_from_slice(&data);
                }
                if last {
                    let data = core::mem::take(&mut self.arriving);
                    self.arrived(place, &data);
                }
                false
            }
            ViewsEvent::AllSent => {
                self.can_save = true;
                false
            }
            ViewsEvent::Saving(saving) => {
                let could_save = !self.cannot_save;
                self.cannot_save = saving == Saving::Fails;
                could_save && self.cannot_save
            }
        }
    }

    fn arrived(&mut self, place: u8, data: &[u8]) {
        let Some(mut new) = record::read(data) else {
            self.foreign.push(place);
            return;
        };
        new.place = Some(place);
        if new.text.is_empty() {
            let setup = &mut self.views[0];
            if setup.place.is_none() {
                // It may have been opened before the stick was there.
                setup.last = setup.last.max(new.last);
                setup.opened.append(&mut new.opened);
                setup.opened.sort_unstable();
                setup.place = Some(place);
            }
            return;
        }
        let known = self.views.iter_mut().find(|view| view.place == Some(place));
        match known {
            Some(known) if !known.is_saved => {}
            Some(known) if known.text == new.text => {
                new.id = known.id;
                *known = new;
            }
            _ => {
                self.views.retain(|view| view.place != Some(place));
                new.id = self.next_id();
                self.views.push(new);
            }
        }
    }

    fn next_id(&mut self) -> u32 {
        self.last_id += 1;
        self.last_id
    }

    pub fn get(&self, id: u32) -> Option<&Kept> {
        self.views.iter().find(|view| view.id == id)
    }

    /// Without a clock everything happens right after the last opening.
    fn time(&self, wall: Option<u64>) -> u64 {
        let last = self.views.iter().map(|view| view.last).max();
        wall.unwrap_or(last.unwrap_or(0) + 1)
    }

    /// The most used of the last days first.
    pub fn sorted(&self, wall: Option<u64>) -> Vec<&Kept> {
        let today = self.time(wall) / DAY;
        let mut views: Vec<&Kept> = self.views.iter().collect();
        views.sort_by_key(|view| Reverse((view.uses(today), view.last, view.id)));
        views
    }

    /// The values of a ready-made view changed.
    pub fn set_text(&mut self, id: u32, text: String) {
        if let Some(view) = self.views.iter_mut().find(|view| view.id == id) {
            view.text = text;
            view.is_saved = false;
        }
    }

    pub fn opened(&mut self, id: u32, wall: Option<u64>) {
        let now = self.time(wall);
        let Some(view) = self.views.iter_mut().find(|view| view.id == id) else {
            return;
        };
        let today = now / DAY;
        view.last = now;
        view.opened.retain(|(day, _)| is_recent(*day, today));
        match view.opened.iter_mut().find(|(day, _)| *day == today) {
            Some((_, times)) => *times = times.saturating_add(1),
            None => view.opened.push((today, 1)),
        }
        view.is_saved = false;
    }

    /// Keeps a view that was just opened, instead of the one it was made of.
    pub fn keep(&mut self, new: NewView, replaces: Option<u32>, wall: Option<u64>) -> u32 {
        let is_same = |view: &Kept| {
            view.id != SETUP
                && (Some(view.id) == replaces
                    || view.text == new.text
                    || view.entry.is_some() && view.entry == new.entry)
        };
        let id = match self.views.iter().find(|view| is_same(view)) {
            Some(view) => view.id,
            None => {
                let id = self.next_id();
                let place = if self.views.len() + self.foreign.len() < MAX_VIEWS {
                    None
                } else {
                    self.make_room(wall)
                };
                self.views.push(Kept {
                    id,
                    place,
                    ..Kept::default()
                });
                id
            }
        };
        let name = self.free_name(&record::one_line(&new.name), id);
        if let Some(view) = self.views.iter_mut().find(|view| view.id == id) {
            view.name = name;
            if !new.icon.is_empty() {
                view.icon = record::one_line(&new.icon);
            }
            view.entry = new.entry;
            view.text = new.text;
        }
        self.opened(id, wall);
        id
    }

    fn free_name(&self, name: &str, id: u32) -> String {
        let name = if name.is_empty() { "View" } else { name };
        let is_taken = |name: &str| {
            let mut others = self.views.iter().filter(|view| view.id != id);
            others.any(|view| view.name.to_lowercase() == name.to_lowercase())
        };
        let numbers = (2..).map(|number| format!("{name} {number}"));
        let mut names = core::iter::once(name.into()).chain(numbers);
        names.find(|name| !is_taken(name)).unwrap_or_default()
    }

    /// Forgets the view that is used least.
    fn make_room(&mut self, wall: Option<u64>) -> Option<u8> {
        let least = self.sorted(wall).into_iter().rev();
        let least = least.map(|view| view.id).find(|id| *id != SETUP)?;
        let index = self.views.iter().position(|view| view.id == least)?;
        self.views.remove(index).place
    }

    /// What the storage has to write.
    pub fn take_requests(&mut self) -> Vec<ViewsRequest> {
        let mut requests = Vec::new();
        if !self.can_save {
            return requests;
        }
        for index in 0..self.views.len() {
            if self.views[index].is_saved {
                continue;
            }
            self.views[index].is_saved = true;
            let data = record::write(&self.views[index]);
            if data.len() > MAX_VIEW {
                self.too_large = Some(self.views[index].name.clone());
                continue;
            }
            let place = self.views[index].place.or_else(|| self.free_place());
            let Some(place) = place else { continue };
            self.views[index].place = Some(place);
            let count = data.len().div_ceil(MAX_TEXT);
            for (part, data) in data.chunks(MAX_TEXT).enumerate() {
                requests.push(ViewsRequest::Save {
                    place,
                    data: data.into(),
                    last: part + 1 == count,
                });
            }
        }
        requests
    }

    fn free_place(&self) -> Option<u8> {
        (0..MAX_VIEWS as u8).find(|place| {
            let is_used = self.views.iter().any(|view| view.place == Some(*place));
            !is_used && !self.foreign.contains(place)
        })
    }

    /// The name of a view that the stick has no room for.
    pub fn take_too_large(&mut self) -> Option<String> {
        self.too_large.take()
    }

    fn find(&self, find: impl Fn(&[&str]) -> Option<usize>) -> Option<u32> {
        find(&self.names()).map(|index| self.views[index].id)
    }

    fn names(&self) -> Vec<&str> {
        self.views.iter().map(|view| &view.name[..]).collect()
    }

    pub fn named(&self, text: &str) -> Option<u32> {
        self.find(|names| name::named(text, names))
    }

    pub fn meant(&self, text: &str) -> Option<u32> {
        self.find(|names| name::meant(text, names))
    }

    pub fn called(&self, name: &str) -> Option<u32> {
        self.find(|names| name::called(name, names))
    }

    /// The names for a model, if the question can be about them.
    pub fn names_for(&self, question: &str, wall: Option<u64>) -> Vec<&str> {
        if !name::is_about(question, &self.names()) {
            return Vec::new();
        }
        let views = self.sorted(wall).into_iter();
        views.map(|view| &view.name[..]).collect()
    }
}

impl Kept {
    fn uses(&self, today: u64) -> u32 {
        let recent = self.opened.iter().filter(|(day, _)| is_recent(*day, today));
        recent.fold(0, |sum, (_, times)| sum.saturating_add(*times))
    }
}

fn is_recent(day: u64, today: u64) -> bool {
    today.saturating_sub(day) < DAYS
}

#[cfg(test)]
mod tests;
