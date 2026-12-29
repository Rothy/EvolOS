//! Web pages as views: the question before one opens, its files and its links.

mod address;
mod loader;
mod page;

use alloc::{format, string::String, vec, vec::Vec};
use evolos_protocol::{FetchProblem, FromView, NetworkRequest, ToView, WebEvent};
use evolos_setup::Effect as Request;

use crate::{
    app::{Action, App, Effect, Question, View},
    made::{Open, Origin, symbol},
};
pub(crate) use address::{is_on, secure, site, typed};
pub use loader::LOADERS;
pub(crate) use page::{Failure, Page, State};

use loader::{File, Loaders, News};
use page::Next;

/// The network remembers no more at once.
const MOST_SITES: usize = 64;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Why {
    /// The person wrote the address.
    Open,
    /// The open page leads there.
    Follow,
    /// The open page wants files from there.
    Files,
}

/// What the person is asked about.
#[derive(Debug, PartialEq, Eq)]
pub(crate) struct Asked {
    address: String,
    pub sites: Vec<String>,
    why: Why,
}

impl Asked {
    pub fn is_for_files(&self) -> bool {
        self.why == Why::Files
    }

    /// The question and what it means.
    pub fn words(&self) -> (String, String) {
        let Some((last, others)) = self.sites.split_last() else {
            return (String::new(), String::new());
        };
        if self.is_for_files() {
            let sites = if others.is_empty() {
                last.clone()
            } else {
                format!("{} and {last}", others.join(", "))
            };
            let text = format!("This page also uses files from {sites}.");
            ("Load more files?".into(), text)
        } else {
            let text = "EvolOS loads the page and its files from there, without cookies. It \
                        runs in a cell of its own.";
            (format!("Open {last}?"), text.into())
        }
    }
}

#[derive(Default)]
pub(crate) struct Web {
    pub asked: Option<Asked>,
    loaders: Loaders,
    /// The sites that the network opens connections to.
    told: Vec<String>,
}

impl App {
    fn ask_for_sites(&mut self, asked: Asked) {
        self.focus = Some(Action::Cancel);
        self.web.asked = Some(asked);
        self.question = Some(Question::Sites);
    }

    /// The person wrote an address. Without an answer yet, the text stays.
    pub(crate) fn open_address(&mut self, address: String) {
        let Some(site) = site(&address).map(String::from) else {
            return;
        };
        if let Some(id) = self.kept.at(&address) {
            self.editor.clear();
            self.open_kept(id);
        } else if self.kept.agrees_to(&address) {
            self.editor.clear();
            self.open_page(address, vec![site]);
        } else {
            self.ask_for_sites(Asked {
                address,
                sites: vec![site],
                why: Why::Open,
            });
        }
    }

    fn open_page(&mut self, address: String, sites: Vec<String>) {
        let id = self.kept.begin_page(address, sites);
        self.open_kept(id);
    }

    /// The person agreed to what the question names.
    pub(crate) fn agree(&mut self) {
        self.question = None;
        self.focus = None;
        let Some(Asked {
            address,
            sites,
            why,
        }) = self.web.asked.take()
        else {
            return;
        };
        match why {
            Why::Open => {
                self.editor.clear();
                self.open_page(address, sites);
            }
            Why::Follow => {
                self.allow(&sites, false);
                self.go_to(address);
            }
            Why::Files => {
                self.allow(&sites, true);
                self.open_again();
            }
        }
    }

    /// For the page on the screen, and for good if the menu has it.
    fn allow(&mut self, sites: &[String], for_good: bool) {
        let Some(open) = self.open.last_mut() else {
            return;
        };
        if let Some(page) = &mut open.page {
            page.allow(sites);
            if let Origin::Kept(id) = open.origin
                && for_good
            {
                self.kept.allow(id, &page.address, sites);
                self.save_views();
            }
        }
    }

    fn go_to(&mut self, address: String) {
        self.turn_page(|page| page.go_to(address));
    }

    pub(crate) fn previous_page(&mut self) {
        if self.shows_page(Page::can_go_back) {
            self.turn_page(Page::go_back);
        }
    }

    pub(crate) fn shows_page(&self, is_so: impl Fn(&Page) -> bool) -> bool {
        let page = self.open.last().and_then(|open| open.page.as_ref());
        page.is_some_and(is_so)
    }

    /// The person chose the page again that is on the screen.
    pub(crate) fn open_from_start(&mut self) {
        let start = self.open.last().and_then(|open| match open.origin {
            Origin::Kept(id) => self.kept.get(id)?.address.clone(),
            Origin::Message(_) | Origin::Camera => None,
        });
        match start {
            Some(start) if self.shows_page(|page| page.address != start) => self.go_to(start),
            Some(_) => self.open_again(),
            None => {}
        }
    }

    /// Loads what failed or changed, in a new cell if the last one is gone.
    pub(crate) fn open_again(&mut self) {
        if self.view == View::Made(Origin::Camera) {
            return self.start_camera();
        }
        if let Some(open) = self.open.last_mut().filter(|open| open.page.is_none()) {
            if open.content.is_over() {
                self.focus = None;
                open.content.restart("", false);
                open.content.begin();
            }
            return;
        }
        self.turn_page(Page::again);
    }

    fn turn_page(&mut self, turn: impl FnOnce(&mut Page)) {
        self.focus = None;
        let open = self.open.last_mut();
        let Some((page, view)) = open.and_then(Open::page_in_cell) else {
            return;
        };
        turn(page);
        let old = view.serial;
        if view.is_over() {
            view.restart(&page.address, page.runs_scripts());
        } else {
            view.open(&page.address, page.runs_scripts());
        }
        let stopped = self.web.loaders.forget(|file| file.view == old);
        let stopped = stopped.into_iter();
        self.effects
            .extend(stopped.map(|(index, request)| Effect::Web(index, request)));
    }

    /// Only a person decides this, and only for the page on the screen.
    pub(crate) fn toggle_scripts(&mut self) {
        let is_on = !self.shows_page(Page::runs_scripts);
        self.set_scripts(self.open.len().wrapping_sub(1), is_on);
        self.open_again();
    }

    fn set_scripts(&mut self, index: usize, is_on: bool) {
        let Some(open) = self.open.get_mut(index) else {
            return;
        };
        if let Some(page) = &mut open.page {
            page.set_scripts(is_on);
            if let Origin::Kept(id) = open.origin {
                self.kept.set_scripts(id, &page.address, is_on);
                self.save_views();
            }
        }
    }

    /// Not every script can be stopped alone. If the cell ended with one, the
    /// page comes back without them.
    fn leave_scripts(&mut self) {
        for index in 0..self.open.len() {
            let open = &self.open[index];
            // Without a word from the cell, the scripts did not even start.
            let has_begun = !open.content.engine.is_empty();
            let has_scripts = open.page.as_ref().is_some_and(Page::runs_scripts);
            if !(open.content.is_over() && has_begun && has_scripts) {
                continue;
            }
            self.set_scripts(index, false);
            if let Some((page, view)) = self.open[index].page_in_cell() {
                page.again();
                page.has_lost_scripts = true;
                view.restart(&page.address, false);
            }
        }
    }

    /// The page moved to a site that the person did not agree to before.
    pub(crate) fn follow_move(&mut self) {
        let page = self.open.last().and_then(|open| open.page.as_ref());
        let Some(State::Failed(Failure::Moved(address))) = page.map(|page| &page.state) else {
            return;
        };
        if let Some(site) = site(address).map(String::from) {
            self.allow(&[site], true);
            self.open_again();
        }
    }

    /// Asks for the servers whose files the page went without.
    pub(crate) fn ask_for_files(&mut self) {
        let page = self.open.last().and_then(|open| open.page.as_ref());
        let Some(page) = page.filter(|page| !page.left_out.is_empty()) else {
            return;
        };
        let asked = Asked {
            address: page.address.clone(),
            sites: page.left_out.clone(),
            why: Why::Files,
        };
        self.ask_for_sites(asked);
    }

    /// What an open page wants. It can be anything.
    pub(crate) fn page_event(&mut self, serial: u32, event: FromView) {
        let is_shown = self.is_on_screen();
        let last = self.open.len().wrapping_sub(1);
        let Some((index, open)) = open_with(&mut self.open, serial) else {
            return;
        };
        let origin = open.origin;
        let Some((page, view)) = open.page_in_cell() else {
            return;
        };
        match event {
            FromView::Load { id, address } => match page.wants(id, &address) {
                Some(address) => self.web.loaders.want(File::new(serial, id, address)),
                None => view.tell(ToView::Failed { id }),
            },
            FromView::Drawn { .. } if page.drawn() => {
                let name = address::name(&page.address, &view.title);
                let icon = match symbol(&view.icon) {
                    none if none.is_empty() => symbol(&view.title),
                    icon => icon,
                };
                if let Origin::Kept(id) = origin {
                    let wall = self.setup.clock.on_the_wall();
                    self.kept.page_there(id, &name, icon, wall);
                    self.save_views();
                }
            }
            FromView::Open { address } if is_shown && index == last => {
                let Some(address) = secure(&address) else {
                    return;
                };
                if page.may_load(&address) {
                    self.go_to(address);
                } else if let Some(site) = site(&address).map(String::from) {
                    self.ask_for_sites(Asked {
                        address,
                        sites: vec![site],
                        why: Why::Follow,
                    });
                }
            }
            _ => {}
        }
    }

    pub fn web_connected(&mut self, index: usize) {
        let news = self.web.loaders.connected(index);
        self.file_news(news);
    }

    pub fn web_lost(&mut self, index: usize) {
        let news = self.web.loaders.lost(index);
        self.file_news(news);
    }

    pub fn web(&mut self, index: usize, event: WebEvent) {
        let news = self.web.loaders.event(index, event);
        self.file_news(news);
    }

    /// The place of the view that this connection loads for.
    pub fn place_of_loader(&self, index: usize) -> Option<usize> {
        self.places.of(self.web.loaders.view_of(index)?)
    }

    fn file_news(&mut self, news: Option<(File, News)>) {
        let Some((file, news)) = news else {
            return;
        };
        let open = open_with(&mut self.open, file.view);
        let Some((page, view)) = open.and_then(|(_, open)| open.page_in_cell()) else {
            return;
        };
        let (id, address) = (file.id, file.address.clone());
        let news = match page.got(id, file.bytes, news) {
            Next::Tell(news) => news,
            Next::Follow(address) => match self.web.loaders.follow(file, address) {
                Ok(()) => return,
                Err(file) => {
                    page.got(id, file.bytes, News::Failed(FetchProblem::Broken));
                    News::Failed(FetchProblem::Broken)
                }
            },
        };
        let is_failed = matches!(news, News::Failed(_) | News::Moved(_));
        view.tell(match news {
            News::Found { .. } => ToView::Found { id, address },
            News::Data(data) => ToView::Data { id, data },
            News::Done => ToView::Done { id },
            News::Moved(_) | News::Failed(_) => ToView::Failed { id },
        });
        if is_failed {
            let serial = view.serial;
            let loaders = &mut self.web.loaders;
            let stopped = loaders.forget(|file| file.view == serial && file.id == id);
            let stopped = stopped.into_iter();
            self.effects
                .extend(stopped.map(|(index, request)| Effect::Web(index, request)));
        }
    }

    pub fn network_connected(&mut self) {
        self.web.told.clear();
        self.setup.network_connected();
    }

    /// The network hears of a site before anything is loaded from it.
    pub(crate) fn load_for_pages(&mut self) {
        self.leave_scripts();
        self.forget_new_pages();
        let mut sites: Vec<&String> = Vec::new();
        for page in self.open.iter().filter_map(|open| open.page.as_ref()) {
            sites.extend(page.sites.iter());
        }
        sites.sort();
        sites.dedup();
        sites.truncate(MOST_SITES);
        let told = &mut self.web.told;
        let mut requests = Vec::new();
        let new = sites.iter().filter(|site| !told.contains(site)).count();
        let is_over = sites.is_empty() && !told.is_empty();
        if is_over || told.len() + new > MOST_SITES {
            told.clear();
            requests.push(NetworkRequest::ForgetSites);
        }
        for site in sites {
            if !told.contains(site) {
                told.push(site.clone());
                requests.push(NetworkRequest::AllowSite(site.clone()));
            }
        }
        let requests = requests.into_iter().map(Request::Network);
        self.effects.extend(requests.map(Effect::Setup));

        let views = self.open.iter().map(|open| &open.content);
        let views: Vec<u32> = views
            .filter(|view| !view.is_over())
            .map(|view| view.serial)
            .collect();
        let mut requests = self.web.loaders.forget(|file| !views.contains(&file.view));
        requests.extend(self.web.loaders.start());
        let requests = requests.into_iter();
        self.effects
            .extend(requests.map(|(index, request)| Effect::Web(index, request)));
    }

    /// Pages that never showed a picture leave nothing behind.
    fn forget_new_pages(&mut self) {
        let open = &self.open;
        self.kept
            .forget_new(|id| open.iter().any(|open| open.origin == Origin::Kept(id)));
    }
}

fn open_with(open: &mut [Open], serial: u32) -> Option<(usize, &mut Open)> {
    let mut open = open.iter_mut().enumerate();
    open.find(|(_, open)| open.content.serial == serial)
}

#[cfg(test)]
mod tests;
