//! The views of the user, as the menu shows them and the stick keeps them.

mod driver;
pub(crate) mod menu;
pub(crate) mod name;
mod old_device;
mod page;
mod record;

use alloc::{format, string::String, vec, vec::Vec};
use core::cmp::Reverse;
use evolos_protocol::{MAX_TEXT, Saving, ViewsEvent, ViewsRequest};
use evolos_saved::{MAX_VIEW, MAX_VIEWS};

pub(crate) use driver::KeptDriver;
pub(crate) use name::is_part_of_an_order;
pub(crate) use record::one_line;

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
    /// Where it is on the internet, if it is a web page.
    pub address: Option<String>,
    /// What the person agreed to for it.
    pub sites: Vec<String>,
    /// Whether the person lets it run scripts.
    pub has_scripts: bool,
    /// Whether the person lets it keep cookies. They are not saved.
    pub has_cookies: bool,
    /// Had no picture yet and is not in the menu.
    is_new: bool,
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
    drivers: Vec<KeptDriver>,
    analysis: Option<old_device::KeptAnalysis>,
    /// Held a driver or an analysis that the person removed.
    freed: Vec<u8>,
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
            drivers: Vec::new(),
            analysis: None,
            freed: Vec::new(),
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
        if let Some((driver, origin)) = driver::read(data) {
            return self.driver_arrived(place, driver, origin);
        }
        if let Some(text) = old_device::read(data) {
            return self.analysis_arrived(place, text);
        }
        let Some(mut new) = record::read(data) else {
            self.foreign.push(place);
            return;
        };
        new.place = Some(place);
        if new.text.is_empty() && new.address.is_none() {
            // An older EvolOS counted here how often Setup was opened.
            return;
        }
        let known = self.views.iter_mut().find(|view| view.place == Some(place));
        match known {
            Some(known) if !known.is_saved => {}
            Some(known) if known.text == new.text && known.address == new.address => {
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

    fn own(&self) -> impl Iterator<Item = &Kept> {
        let views = self.views.iter();
        views.filter(|view| view.id != SETUP && !view.is_new)
    }

    /// The views of the user, the most used of the last days first.
    pub fn sorted(&self, wall: Option<u64>) -> Vec<&Kept> {
        let today = self.time(wall) / DAY;
        let mut views: Vec<&Kept> = self.own().collect();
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
                let place = if self.has_room() {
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

    fn has_room(&self) -> bool {
        let others = self.drivers.len() + self.foreign.len() + self.analysis.iter().count();
        self.own().count() + others < MAX_VIEWS
    }

    /// Forgets the view that is used least.
    fn make_room(&mut self, wall: Option<u64>) -> Option<u8> {
        let least = self.sorted(wall).last()?.id;
        let index = self.views.iter().position(|view| view.id == least)?;
        self.views.remove(index).place
    }

    /// What the storage has to write.
    pub fn take_requests(&mut self) -> Vec<ViewsRequest> {
        let mut requests = Vec::new();
        if !self.can_save {
            return requests;
        }
        for place in core::mem::take(&mut self.freed) {
            requests.extend(in_parts(place, &[]));
        }
        for index in 0..self.views.len() {
            if self.views[index].is_saved || self.views[index].is_new {
                continue;
            }
            self.views[index].is_saved = true;
            let data = record::write(&self.views[index]);
            let place = self.views[index].place.or_else(|| self.free_place());
            let Some(place) = place.filter(|_| data.len() <= MAX_VIEW) else {
                self.too_large = Some(self.views[index].name.clone());
                continue;
            };
            self.views[index].place = Some(place);
            requests.extend(in_parts(place, &data));
        }
        for index in 0..self.drivers.len() {
            if self.drivers[index].is_saved {
                continue;
            }
            self.drivers[index].is_saved = true;
            let data = driver::write(&self.drivers[index]);
            let place = self.drivers[index].place.or_else(|| self.free_place());
            let Some(place) = place.filter(|_| data.len() <= MAX_VIEW) else {
                self.too_large = Some(self.drivers[index].driver.device.name.clone());
                continue;
            };
            self.drivers[index].place = Some(place);
            requests.extend(in_parts(place, &data));
        }
        let free = self.free_place();
        if let Some(analysis) = self.analysis.as_mut().filter(|it| !it.is_saved) {
            analysis.is_saved = true;
            let data = old_device::write(analysis);
            let place = analysis.place.or(free);
            if let Some(place) = place.filter(|_| data.len() <= MAX_VIEW) {
                analysis.place = Some(place);
                requests.extend(in_parts(place, &data));
            } else {
                self.too_large = Some("Old device".into());
            }
        }
        requests
    }

    fn free_place(&self) -> Option<u8> {
        (0..MAX_VIEWS as u8).find(|place| {
            let views = self.views.iter().map(|view| view.place);
            let used = views.chain(self.drivers.iter().map(|driver| driver.place));
            let mut used = used.chain(self.analysis.iter().map(|it| it.place));
            !used.any(|used| used == Some(*place)) && !self.foreign.contains(place)
        })
    }

    pub fn cannot_save(&self) -> bool {
        self.cannot_save
    }

    /// The name of a view or a driver that the stick has no room for.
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

    /// The names for a model, if the question can be about them. The views of the rooms come
    /// first, as in the menu.
    pub fn names_for<'a>(
        &'a self,
        question: &str,
        rooms: &[&'a str],
        wall: Option<u64>,
    ) -> Vec<&'a str> {
        let all = [&self.names(), rooms].concat();
        if !name::is_about(question, &all) {
            return Vec::new();
        }
        let views = self.sorted(wall).into_iter().chain(self.get(SETUP));
        let views = views.map(|view| &view.name[..]);
        rooms.iter().copied().chain(views).collect()
    }
}

impl Kept {
    fn uses(&self, today: u64) -> u32 {
        let recent = self.opened.iter().filter(|(day, _)| is_recent(*day, today));
        recent.fold(0, |sum, (_, times)| sum.saturating_add(*times))
    }
}

/// Nothing at all frees the place.
fn in_parts(place: u8, data: &[u8]) -> Vec<ViewsRequest> {
    let count = data.len().div_ceil(MAX_TEXT).max(1);
    let parts = (0..count).map(|part| {
        let rest = &data[part * MAX_TEXT..];
        ViewsRequest::Save {
            place,
            data: rest[..rest.len().min(MAX_TEXT)].into(),
            last: part + 1 == count,
        }
    });
    parts.collect()
}

fn is_recent(day: u64, today: u64) -> bool {
    today.saturating_sub(day) < DAYS
}

#[cfg(test)]
mod tests;
