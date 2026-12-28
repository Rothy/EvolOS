//! What a page asks for: its files, other pages and a new picture. Nothing in
//! here reaches the network. The program with the window decides on everything.

use std::{
    borrow::Cow,
    mem,
    sync::{
        Mutex, MutexGuard,
        atomic::{AtomicBool, AtomicU32, Ordering},
    },
};

use blitz_traits::{
    navigation::{NavigationOptions, NavigationProvider},
    net::{Bytes, Method, NetHandler, NetProvider, Request, Url},
    shell::ShellProvider,
};
use data_url::DataUrl;
use evolos_protocol::MAX_TEXT;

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
    chosen: Mutex<Option<String>>,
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
    pub fn take_chosen(&self) -> Option<String> {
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

/// One byte for each letter, and a number for those that have none.
fn old_letters(text: &str) -> Cow<'_, [u8]> {
    let mut bytes = Vec::new();
    for letter in text.chars() {
        match u8::try_from(letter) {
            Ok(byte) => bytes.push(byte),
            Err(_) => bytes.extend(format!("&#{};", u32::from(letter)).into_bytes()),
        }
    }
    bytes.into()
}

/// Blitz always writes what a form holds as UTF-8.
fn with_old_letters(url: &mut Url) {
    let pairs: Vec<(String, String)> = url.query_pairs().into_owned().collect();
    let mut query = url.query_pairs_mut();
    query.clear().encoding_override(Some(&old_letters));
    query.extend_pairs(pairs);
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
    /// Links, and forms that put everything into the address, such as a search.
    fn navigate_to(&self, mut to: NavigationOptions) {
        // Only a form names the kind of its content.
        if to.content_type.is_some() && self.has_old_letters.load(Ordering::Relaxed) {
            with_old_letters(&mut to.url);
        }
        let is_address = to.method == Method::GET;
        let is_page = matches!(to.url.scheme(), "http" | "https");
        if is_address && is_page && to.url.as_str().len() <= MAX_TEXT {
            *lock(&self.chosen) = Some(to.url.into());
        }
    }
}

impl ShellProvider for Wishes {
    fn request_redraw(&self) {
        self.changed();
    }
}
