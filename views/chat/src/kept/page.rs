//! Web pages among the views.

use super::{Kept, Views};
use crate::web::{is_on, site};
use alloc::{string::String, vec::Vec};

impl Views {
    pub fn at(&self, address: &str) -> Option<u32> {
        let mut views = self.views.iter();
        let page = views.find(|view| view.address.as_deref() == Some(address))?;
        Some(page.id)
    }

    /// Whether the person agreed to its server before.
    pub fn agrees_to(&self, address: &str) -> bool {
        self.views.iter().any(|view| is_on(address, &view.sites))
    }

    /// Nobody sees it in the menu before it has a picture.
    pub fn begin_page(&mut self, address: String, sites: Vec<String>) -> u32 {
        let id = self.next_id();
        self.views.push(Kept {
            id,
            address: Some(address),
            sites,
            is_new: true,
            ..Kept::default()
        });
        id
    }

    /// Its first picture is there. The name stays from then on.
    pub fn page_there(&mut self, id: u32, name: &str, icon: String, wall: Option<u64>) {
        if !self.get(id).is_some_and(|view| view.is_new) {
            return;
        }
        let name = self.free_name(name, id);
        let place = if self.has_room() {
            None
        } else {
            self.make_room(wall)
        };
        if let Some(view) = self.views.iter_mut().find(|view| view.id == id) {
            view.name = name;
            view.icon = icon;
            view.place = place;
            view.is_new = false;
            view.is_saved = false;
        }
    }

    /// The person agreed to more for the page at this address.
    pub fn allow(&mut self, id: u32, address: &str, sites: &[String]) {
        let mut views = self.views.iter_mut();
        let page = views.find(|view| view.id == id && view.address.as_deref() == Some(address));
        let Some(page) = page else {
            return;
        };
        for site in sites {
            if !page.sites.contains(site) {
                page.sites.push(site.clone());
                page.is_saved = false;
            }
        }
    }

    /// Another site that the page leads to does not change it.
    pub fn set_scripts(&mut self, id: u32, address: &str, is_on: bool) {
        let Some(page) = self.views.iter_mut().find(|view| view.id == id) else {
            return;
        };
        let own = page.address.as_deref().and_then(site);
        if own.is_some() && own == site(address) && page.has_scripts != is_on {
            page.has_scripts = is_on;
            page.is_saved = false;
        }
    }

    /// For these sites. Only the one of the page itself is kept.
    pub fn set_cookies(&mut self, id: u32, sites: &[String], is_on: bool) {
        let Some(page) = self.views.iter_mut().find(|view| view.id == id) else {
            return;
        };
        let own = page.address.as_deref().and_then(site);
        let is_own = own.is_some_and(|own| sites.iter().any(|site| site == own));
        if is_own && page.has_cookies != is_on {
            page.has_cookies = is_on;
            page.is_saved = false;
        }
    }

    pub fn forget_new(&mut self, is_open: impl Fn(u32) -> bool) {
        self.views.retain(|view| !view.is_new || is_open(view.id));
    }
}
