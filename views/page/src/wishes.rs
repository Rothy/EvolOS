//! What a page asks for: its files, other pages and a new picture. Nothing in
//! here reaches the network. The program with the window decides on everything.

use std::{
    mem,
    sync::{
        Mutex, MutexGuard,
        atomic::{AtomicBool, AtomicU32, Ordering},
    },
};

use blitz_traits::{
    navigation::{NavigationOptions, NavigationProvider},
    net::{Body, Bytes, Method, NetHandler, NetProvider, Request, Url},
    shell::ShellProvider,
};
use data_url::DataUrl;
use evolos_protocol::MAX_TEXT;

use crate::forms::{self, Content};

/// Where the person goes next.
#[derive(Debug, PartialEq, Eq)]
pub struct Chosen {
    pub address: String,
    /// What a form sends there.
    pub content: Option<Content>,
}

/// What scripts know of the cookies of the page.
struct Cookies {
    text: String,
    /// The last part has come.
    is_whole: bool,
    /// New ones for the program, which decides on them.
    set: Vec<String>,
}

/// More at once is not for a page.
const MOST_COOKIES: usize = 100;

struct File {
    id: u32,
    address: String,
    /// Where it came from in the end.
    found: Option<String>,
    data: Vec<u8>,
    handlers: Vec<Box<dyn NetHandler>>,
}

#[derive(Default)]
pub struct Wishes {
    files: Mutex<Vec<File>>,
    /// Files that nobody was asked for yet.
    wanted: Mutex<Vec<(u32, String)>>,
    chosen: Mutex<Option<Chosen>>,
    /// `None` if the page may not have any.
    cookies: Mutex<Option<Cookies>>,
    is_changed: AtomicBool,
    /// The page uses one byte for each letter and expects the same back.
    has_old_letters: AtomicBool,
    last_id: AtomicU32,
}

fn lock<T>(shared: &Mutex<T>) -> MutexGuard<'_, T> {
    shared.lock().expect("one thread")
}

impl Wishes {
    /// Never the same number again, so an answer for the last page finds nobody.
    pub fn next_id(&self) -> u32 {
        self.last_id.fetch_add(1, Ordering::Relaxed) + 1
    }

    pub fn take_wanted(&self) -> Vec<(u32, String)> {
        mem::take(&mut *lock(&self.wanted))
    }

    /// The last link or search that the person chose.
    pub fn take_chosen(&self) -> Option<Chosen> {
        lock(&self.chosen).take()
    }

    pub fn changed(&self) {
        self.is_changed.store(true, Ordering::Relaxed);
    }

    pub fn set_old_letters(&self, has_old_letters: bool) {
        self.has_old_letters
            .store(has_old_letters, Ordering::Relaxed);
    }

    /// Whether something has to be arranged and drawn again.
    pub fn take_changed(&self) -> bool {
        self.is_changed.swap(false, Ordering::Relaxed)
    }

    /// Drops everything the last page wanted.
    pub fn forget(&self) {
        let files = mem::take(&mut *lock(&self.files));
        drop(files);
        lock(&self.wanted).clear();
        lock(&self.chosen).take();
        lock(&self.cookies).take();
    }

    /// Takes a part of the cookies that count from now on.
    pub fn add_cookies(&self, text: &str, is_last: bool) {
        let mut cookies = lock(&self.cookies);
        let cookies = cookies.get_or_insert(Cookies {
            text: String::new(),
            is_whole: true,
            set: Vec::new(),
        });
        if mem::replace(&mut cookies.is_whole, is_last) {
            cookies.text.clear();
        }
        cookies.text += text;
    }

    pub fn cookies(&self) -> String {
        let cookies = lock(&self.cookies);
        cookies.as_ref().map_or(String::new(), |it| it.text.clone())
    }

    /// The script sees it at once, and the program says later what it made of it.
    pub fn set_cookie(&self, cookie: &str) {
        let mut cookies = lock(&self.cookies);
        let Some(cookies) = cookies.as_mut() else {
            return;
        };
        let pair = cookie.split(';').next().unwrap_or("").trim();
        let Some((name, _)) = pair.split_once('=') else {
            return;
        };
        if cookie.len() > MAX_TEXT || cookies.set.len() == MOST_COOKIES {
            return;
        }
        let others = cookies.text.split("; ").filter(|other| {
            let other = other.split_once('=').map(|(name, _)| name);
            other.is_some_and(|other| other != name.trim())
        });
        let all: Vec<&str> = others.chain([pair]).collect();
        cookies.text = all.join("; ");
        cookies.set.push(cookie.into());
    }

    pub fn take_set_cookies(&self) -> Vec<String> {
        let mut cookies = lock(&self.cookies);
        cookies
            .as_mut()
            .map_or(Vec::new(), |it| mem::take(&mut it.set))
    }

    pub fn found(&self, id: u32, address: String) {
        if let Some(file) = lock(&self.files).iter_mut().find(|file| file.id == id) {
            file.found = Some(address);
        }
    }

    pub fn data(&self, id: u32, data: &[u8]) {
        if let Some(file) = lock(&self.files).iter_mut().find(|file| file.id == id) {
            file.data.extend_from_slice(data);
        }
    }

    pub fn done(&self, id: u32) {
        if let Some(file) = self.take(id) {
            let address = file.found.unwrap_or(file.address);
            let data = Bytes::from(file.data);
            for handler in file.handlers {
                handler.bytes(address.clone(), data.clone());
            }
        }
    }

    pub fn failed(&self, id: u32) {
        if let Some(file) = self.take(id) {
            for handler in file.handlers {
                handler.error(file.address.clone(), "not there".into());
            }
        }
    }

    /// A handler can ask for the next file at once, so nothing is locked while it runs.
    fn take(&self, id: u32) -> Option<File> {
        let mut files = lock(&self.files);
        let place = files.iter().position(|file| file.id == id)?;
        Some(files.remove(place))
    }
}

/// Files with another alphabet than UTF-8 are rare and old. Most use one byte
/// for each letter.
pub fn letters(data: Vec<u8>) -> String {
    String::from_utf8(data)
        .unwrap_or_else(|error| error.into_bytes().into_iter().map(char::from).collect())
}

fn content_of(url: &Url) -> Option<Vec<u8>> {
    let content = DataUrl::process(url.as_str()).ok()?.decode_to_vec().ok()?;
    Some(content.0)
}

impl NetProvider for Wishes {
    fn fetch(&self, _page: usize, request: Request, handler: Box<dyn NetHandler>) {
        let mut url = request.url;
        if url.scheme() == "data" {
            return match content_of(&url) {
                Some(content) => handler.bytes(url.into(), content.into()),
                None => handler.error(url.into(), "broken".into()),
            };
        }
        url.set_fragment(None);
        let address = String::from(url);
        let is_allowed = address.starts_with("https://") && request.method == Method::GET;
        if !is_allowed || address.len() > MAX_TEXT {
            return handler.error(address, "not allowed".into());
        }
        let mut files = lock(&self.files);
        if let Some(file) = files.iter_mut().find(|file| file.address == address) {
            return file.handlers.push(handler);
        }
        let id = self.next_id();
        lock(&self.wanted).push((id, address.clone()));
        files.push(File {
            id,
            address,
            found: None,
            data: Vec::new(),
            handlers: vec![handler],
        });
    }
}

impl NavigationProvider for Wishes {
    /// Links and forms.
    fn navigate_to(&self, mut to: NavigationOptions) {
        let has_old_letters = self.has_old_letters.load(Ordering::Relaxed);
        // Only a form names the kind of its content.
        if to.content_type.is_some() && to.method == Method::GET && has_old_letters {
            forms::use_old_letters(&mut to.url);
        }
        let is_page = matches!(to.url.scheme(), "http" | "https");
        if !is_page || to.url.as_str().len() > MAX_TEXT {
            return;
        }
        let content = match (to.method, to.document_resource) {
            (Method::GET, _) => None,
            (Method::POST, Body::Form(form)) => {
                let kind = to.content_type.unwrap_or_default();
                Some(forms::content(&form, &kind, has_old_letters))
            }
            _ => return,
        };
        *lock(&self.chosen) = Some(Chosen {
            address: to.url.into(),
            content,
        });
    }
}

impl ShellProvider for Wishes {
    fn request_redraw(&self) {
        self.changed();
    }
}
