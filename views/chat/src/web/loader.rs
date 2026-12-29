//! Shares the connections for web pages between the open ones.

use alloc::{collections::VecDeque, rc::Rc, string::String, vec::Vec};
use evolos_protocol::{FetchProblem, MAX_TEXT, WebEvent, WebRequest};

use super::cookies::origin;

pub const LOADERS: usize = 4;
/// Servers that send in circles.
const MOST_MOVES: u32 = 5;
/// Longer ones are not kept anyway.
const LONGEST_COOKIE: usize = 5000;

/// What a person sends with a form.
#[derive(Debug, PartialEq, Eq)]
pub(crate) struct Content {
    pub kind: String,
    pub data: Vec<u8>,
    /// The page that the form is on.
    pub from: String,
}

/// A file that a view wants.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct File {
    /// The number of the cell that waits for it.
    pub view: u32,
    /// How the view calls it.
    pub id: u32,
    pub address: String,
    pub content: Option<Rc<Content>>,
    moves: u32,
    /// What came of it before this news.
    pub bytes: usize,
}

impl File {
    pub fn new(view: u32, id: u32, address: String) -> File {
        File {
            view,
            id,
            address,
            content: None,
            moves: 0,
            bytes: 0,
        }
    }
}

#[derive(Debug, PartialEq, Eq)]
pub(crate) enum News {
    Found {
        kind: String,
    },
    Data(Vec<u8>),
    Done,
    /// The server wants it to be kept.
    Cookie(String),
    Moved(String),
    /// Like the one before, but the content goes there too.
    Again(String),
    Failed(FetchProblem),
}

#[derive(Default)]
struct Loader {
    is_connected: bool,
    /// With the number that the loader knows it by.
    file: Option<(u32, File)>,
    /// What came of a cookie.
    cookie: String,
}

#[derive(Default)]
pub(crate) struct Loaders {
    loaders: [Loader; LOADERS],
    waiting: VecDeque<File>,
    last: u32,
}

impl Loaders {
    pub fn want(&mut self, file: File) {
        self.waiting.push_back(file);
    }

    /// Goes on at another address, before everything that waits.
    pub fn follow(&mut self, file: File, address: String) -> Result<(), File> {
        if file.moves == MOST_MOVES {
            return Err(file);
        }
        self.waiting.push_front(File {
            address,
            moves: file.moves + 1,
            bytes: 0,
            ..file
        });
        Ok(())
    }

    /// Gives waiting files to connections without work.
    pub fn start(&mut self, cookies: impl Fn(&File) -> String) -> Vec<(usize, WebRequest)> {
        let mut requests = Vec::new();
        for (index, loader) in self.loaders.iter_mut().enumerate() {
            if loader.is_connected
                && loader.file.is_none()
                && let Some(file) = self.waiting.pop_front()
            {
                self.last = self.last.wrapping_add(1);
                let parts = parts(self.last, &file, &cookies(&file));
                requests.extend(parts.into_iter().map(|part| (index, part)));
                loader.cookie.clear();
                loader.file = Some((self.last, file));
            }
        }
        requests
    }

    /// What it means for which file, if anybody still waits for it.
    pub fn event(&mut self, index: usize, event: WebEvent) -> Option<(File, News)> {
        let (id, news) = match event {
            WebEvent::Found { id, kind } => (id, News::Found { kind }),
            WebEvent::Data { id, data } => (id, News::Data(data)),
            WebEvent::Done { id } => (id, News::Done),
            WebEvent::Moved { id, address } => (id, News::Moved(address)),
            WebEvent::Failed { id, problem } => (id, News::Failed(problem)),
            WebEvent::Again { id, address } => (id, News::Again(address)),
            WebEvent::Cookie { id, text, has_more } => {
                let loader = self.loaders.get_mut(index)?;
                loader.file.as_ref().filter(|(asked, _)| *asked == id)?;
                if loader.cookie.len() <= LONGEST_COOKIE {
                    loader.cookie += &text;
                }
                if has_more {
                    return None;
                }
                (id, News::Cookie(core::mem::take(&mut loader.cookie)))
            }
        };
        let loader = self.loaders.get_mut(index)?;
        let (_, waiting) = loader.file.as_mut().filter(|(asked, _)| *asked == id)?;
        let file = waiting.clone();
        match &news {
            News::Found { .. } | News::Cookie(_) => {}
            News::Data(data) => waiting.bytes += data.len(),
            _ => loader.file = None,
        }
        Some((file, news))
    }

    pub fn connected(&mut self, index: usize) -> Option<(File, News)> {
        let lost = self.lost(index);
        if let Some(loader) = self.loaders.get_mut(index) {
            loader.is_connected = true;
        }
        lost
    }

    pub fn lost(&mut self, index: usize) -> Option<(File, News)> {
        let loader = core::mem::take(self.loaders.get_mut(index)?);
        let (_, file) = loader.file?;
        Some((file, News::Failed(FetchProblem::Broken)))
    }

    /// Nobody waits for these files any more.
    pub fn forget(&mut self, is_old: impl Fn(&File) -> bool) -> Vec<(usize, WebRequest)> {
        self.waiting.retain(|file| !is_old(file));
        let loaders = self.loaders.iter_mut().enumerate();
        let stopped = loaders.filter_map(|(index, loader)| {
            let old = loader.file.take_if(|(_, file)| is_old(file));
            old.map(|_| (index, WebRequest::Stop))
        });
        stopped.collect()
    }

    /// The view that gets what this connection brings.
    pub fn view_of(&self, index: usize) -> Option<u32> {
        let (_, file) = self.loaders.get(index)?.file.as_ref()?;
        Some(file.view)
    }
}

/// How a loader hears of a file.
fn parts(id: u32, file: &File, cookies: &str) -> Vec<WebRequest> {
    let address = file.address.clone();
    if file.content.is_none() && cookies.is_empty() {
        return [WebRequest::Get { id, address }].into();
    }
    let content = file.content.as_deref();
    let kind = content.map_or(String::new(), |content| content.kind.clone());
    let mut parts = Vec::from([WebRequest::Begin { id, address, kind }]);
    let mut rest = cookies;
    while !rest.is_empty() {
        let (text, others) = rest.split_at(rest.floor_char_boundary(MAX_TEXT));
        parts.push(WebRequest::Cookies(text.into()));
        rest = others;
    }
    if let Some(content) = content {
        parts.push(WebRequest::Origin(origin(&content.from)));
        let data = content.data.chunks(MAX_TEXT);
        parts.extend(data.map(|data| WebRequest::Content(data.to_vec())));
    }
    parts.push(WebRequest::Send);
    parts
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::{format, vec};

    fn file(view: u32, id: u32) -> File {
        File::new(view, id, format!("https://example.com/{id}"))
    }

    fn get(id: u32, file: u32) -> WebRequest {
        let address = format!("https://example.com/{file}");
        WebRequest::Get { id, address }
    }

    #[test]
    fn files_wait_for_a_free_connection() {
        let mut loaders = Loaders::default();
        (1..=3).for_each(|id| loaders.want(file(7, id)));
        assert_eq!(loaders.start(|_| String::new()), []);
        assert_eq!(loaders.connected(0), None);
        loaders.connected(2);
        assert_eq!(
            loaders.start(|_| String::new()),
            [(0, get(1, 1)), (2, get(2, 2))]
        );
        assert_eq!(loaders.start(|_| String::new()), []);
        assert_eq!((loaders.view_of(2), loaders.view_of(1)), (Some(7), None));
        let data = WebEvent::Data {
            id: 1,
            data: vec![1],
        };
        let news = Some((file(7, 1), News::Data(vec![1])));
        assert_eq!(loaders.event(0, data.clone()), news);
        assert_eq!(loaders.event(2, data), None, "of another file");
        let done = loaders.event(0, WebEvent::Done { id: 1 });
        let whole = File {
            bytes: 1,
            ..file(7, 1)
        };
        assert_eq!(done, Some((whole, News::Done)));
        assert_eq!(loaders.start(|_| String::new()), [(0, get(3, 3))]);
        assert_eq!(loaders.event(9, WebEvent::Done { id: 1 }), None);
    }

    #[test]
    fn a_lost_connection_fails_its_file() {
        let mut loaders = Loaders::default();
        loaders.connected(1);
        loaders.want(file(1, 1));
        loaders.start(|_| String::new());
        let failed = Some((file(1, 1), News::Failed(FetchProblem::Broken)));
        assert_eq!(loaders.connected(1), failed);
        loaders.want(file(1, 2));
        assert_eq!(loaders.start(|_| String::new()).len(), 1);
        assert!(loaders.lost(1).is_some() && loaders.lost(1).is_none());
    }

    #[test]
    fn nothing_is_loaded_for_a_view_that_is_gone() {
        let mut loaders = Loaders::default();
        loaders.connected(0);
        (1..=2).for_each(|view| loaders.want(file(view, view)));
        loaders.want(file(1, 3));
        loaders.start(|_| String::new());
        let stopped = loaders.forget(|file| file.view == 1);
        assert_eq!(stopped, [(0, WebRequest::Stop)]);
        assert_eq!(loaders.event(0, WebEvent::Done { id: 1 }), None);
        assert_eq!(loaders.start(|_| String::new()), [(0, get(2, 2))]);
        assert_eq!(loaders.start(|_| String::new()), []);
    }

    #[test]
    fn nobody_is_sent_in_circles() {
        let mut loaders = Loaders::default();
        loaders.connected(0);
        loaders.want(file(1, 1));
        for round in 0..=MOST_MOVES {
            loaders.start(|_| String::new());
            let address = "https://example.com/1".into();
            let moved = WebEvent::Moved {
                id: round + 1,
                address,
            };
            let Some((file, News::Moved(address))) = loaders.event(0, moved) else {
                panic!("round {round}");
            };
            let is_followed = loaders.follow(file, address).is_ok();
            assert_eq!(is_followed, round < MOST_MOVES);
        }
    }

    #[test]
    fn a_form_and_cookies_go_in_parts() {
        let mut loaders = Loaders::default();
        loaders.connected(0);
        let content = Content {
            kind: "text/plain".into(),
            data: vec![7; MAX_TEXT + 1],
            from: "https://example.com/form".into(),
        };
        loaders.want(File {
            content: Some(content.into()),
            ..file(1, 1)
        });
        let requests = loaders.start(|file| format!("of={}", file.id)).into_iter();
        let requests: Vec<WebRequest> = requests.map(|(_, request)| request).collect();
        let begin = WebRequest::Begin {
            id: 1,
            address: "https://example.com/1".into(),
            kind: "text/plain".into(),
        };
        let parts = [
            begin,
            WebRequest::Cookies("of=1".into()),
            WebRequest::Origin("https://example.com".into()),
            WebRequest::Content(vec![7; MAX_TEXT]),
            WebRequest::Content(vec![7]),
            WebRequest::Send,
        ];
        assert_eq!(requests, parts);
        let cookie = |text: &str, has_more| WebEvent::Cookie {
            id: 1,
            text: text.into(),
            has_more,
        };
        assert_eq!(loaders.event(0, cookie("a=", true)), None);
        let news = loaders.event(0, cookie("1", false)).map(|(_, news)| news);
        assert_eq!(news, Some(News::Cookie("a=1".into())));
        assert!(loaders.event(0, WebEvent::Done { id: 1 }).is_some());
    }
}
