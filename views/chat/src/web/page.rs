//! One open web page: where it is, what it may load and what became of it.

use alloc::{format, rc::Rc, string::String, vec::Vec};
use evolos_protocol::{FetchProblem, MAX_CONTENT, is_in_site};

use super::{
    address::{is_on, secure, server, shown, site},
    cookies::By,
    loader::{Content, File, News},
};

const MOST_FILES: u32 = 200;
const MOST_FILE: usize = 8 << 20;
const MOST_BYTES: usize = 32 << 20;
/// Servers that a question can name.
const MOST_NAMES: usize = 12;
const MOST_HISTORY: usize = 50;
const KINDS: [&str; 3] = ["text/html", "application/xhtml+xml", ""];

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum Failure {
    Fetch(FetchProblem),
    /// To a site that the person did not agree to.
    Moved(String),
    NoPage,
    TooLarge,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum State {
    Opening,
    There,
    Failed(Failure),
}

pub(crate) struct Page {
    pub address: String,
    /// What the person agreed to.
    pub sites: Vec<String>,
    pub state: State,
    /// Servers that it wanted files from without having them.
    pub left_out: Vec<String>,
    /// Sites whose pages may run scripts here.
    scripts: Vec<String>,
    /// Sites that may keep cookies here, each with what is below it.
    cookies: Vec<String>,
    /// It wanted to keep one after a form, but may not.
    pub misses_cookies: bool,
    /// What the person sends, until the page itself is asked for.
    content: Option<Rc<Content>>,
    /// Came as the answer to a form.
    is_answer: bool,
    /// Parts of the next content.
    arriving: Vec<u8>,
    /// Its cell ended with scripts in it, so they are off now.
    pub has_lost_scripts: bool,
    before: Vec<String>,
    /// The number of the page itself among its files.
    main: Option<u32>,
    is_loaded: bool,
    files: u32,
    bytes: usize,
}

/// What the view hears about a file.
#[derive(Debug, PartialEq, Eq)]
pub(crate) enum Next {
    Tell(News),
    Follow { address: String, is_again: bool },
}

impl Page {
    pub fn new(address: String, sites: Vec<String>) -> Page {
        Page {
            address,
            sites,
            state: State::Opening,
            left_out: Vec::new(),
            scripts: Vec::new(),
            cookies: Vec::new(),
            misses_cookies: false,
            content: None,
            is_answer: false,
            arriving: Vec::new(),
            has_lost_scripts: false,
            before: Vec::new(),
            main: None,
            is_loaded: false,
            files: 0,
            bytes: 0,
        }
    }

    pub fn site(&self) -> &str {
        site(&self.address).unwrap_or(&self.address)
    }

    pub fn may_load(&self, address: &str) -> bool {
        is_on(address, &self.sites)
    }

    pub fn allow(&mut self, sites: &[String]) {
        for site in sites {
            if !self.sites.contains(site) {
                self.sites.push(site.clone());
            }
        }
    }

    pub fn runs_scripts(&self) -> bool {
        site(&self.address).is_some_and(|site| self.scripts.iter().any(|it| it == site))
    }

    /// Only for the site that it is on.
    pub fn set_scripts(&mut self, is_on: bool) {
        let site = String::from(self.site());
        self.scripts.retain(|it| *it != site);
        if is_on {
            self.scripts.push(site);
        }
    }

    /// The site whose cookies count while this page is open, if the person
    /// allowed them.
    pub fn cookie_site(&self) -> Option<&str> {
        let own = server(&self.address)?;
        let mut sites = self.cookies.iter();
        sites.find(|site| is_in_site(own, site)).map(|it| &**it)
    }

    pub fn has_cookies(&self) -> bool {
        self.cookie_site().is_some()
    }

    /// Only for the site that it is on. Returns the one that has no cookies any
    /// more.
    pub fn set_cookies(&mut self, is_on: bool) -> Option<String> {
        let last = self.cookie_site().map(String::from);
        if is_on {
            if last.is_none() {
                self.cookies.push(self.site().into());
            }
            return None;
        }
        self.cookies.retain(|site| Some(site) != last.as_ref());
        last
    }

    /// Who wants this file, for the cookies that go along.
    pub fn asks(&self, file: &File) -> By {
        let site = self.cookie_site().unwrap_or("");
        let from = file
            .content
            .as_ref()
            .and_then(|content| server(&content.from));
        match from {
            Some(from) if !is_in_site(from, site) => By::Foreign,
            _ => By::Own,
        }
    }

    pub fn add_content(&mut self, data: &[u8]) {
        // One byte too many says that it was too large.
        let room = (MAX_CONTENT + 1).saturating_sub(self.arriving.len());
        self.arriving
            .extend_from_slice(&data[..data.len().min(room)]);
    }

    /// What came until now, if it is not too large.
    pub fn take_content(&mut self, kind: String) -> Option<Content> {
        let data = core::mem::take(&mut self.arriving);
        (data.len() <= MAX_CONTENT).then(|| Content {
            kind,
            data,
            from: self.address.clone(),
        })
    }

    pub fn is_main(&self, id: u32) -> bool {
        self.main == Some(id)
    }

    pub fn is_answer(&self) -> bool {
        self.is_answer
    }

    fn begin(&mut self) {
        self.state = State::Opening;
        self.misses_cookies = false;
        self.content = None;
        self.is_answer = false;
        self.arriving.clear();
        self.has_lost_scripts = false;
        self.left_out.clear();
        self.main = None;
        self.is_loaded = false;
        self.files = 0;
        self.bytes = 0;
    }

    pub fn again(&mut self) {
        self.begin();
    }

    pub fn go_to(&mut self, address: String) {
        let last = core::mem::replace(&mut self.address, address);
        if self.before.len() == MOST_HISTORY {
            self.before.remove(0);
        }
        self.before.push(last);
        self.begin();
    }

    /// Goes to the answer to a form.
    pub fn send(&mut self, address: String, content: Rc<Content>) {
        self.go_to(address);
        self.content = Some(content);
        self.is_answer = true;
    }

    pub fn go_back(&mut self) {
        if let Some(address) = self.before.pop() {
            self.address = address;
            self.begin();
        }
    }

    pub fn can_go_back(&self) -> bool {
        !self.before.is_empty()
    }

    /// How to get this file, if the page may have it.
    pub fn file(&mut self, view: u32, id: u32, address: &str) -> Option<File> {
        let is_page = self.main.is_none();
        let address = self.wants(id, address)?;
        let content = self.content.take_if(|_| is_page);
        let mut file = File::new(view, id, address);
        file.content = content;
        Some(file)
    }

    fn wants(&mut self, id: u32, address: &str) -> Option<String> {
        let address = secure(address)?;
        // A file of the last page can come late.
        if self.main.is_none() && address != self.address {
            return None;
        }
        if !self.may_load(&address) {
            let site = site(&address)?;
            if self.left_out.len() < MOST_NAMES && !self.left_out.iter().any(|it| it == site) {
                self.left_out.push(site.into());
            }
            return None;
        }
        if self.main.is_none() {
            self.main = Some(id);
        } else if self.files == MOST_FILES {
            return None;
        }
        self.files += 1;
        Some(address)
    }

    /// Checks what came from the internet, before the view gets it.
    pub fn got(&mut self, id: u32, bytes: usize, news: News) -> Next {
        let is_page = self.main == Some(id);
        let failure = match &news {
            News::Found { kind } if is_page && !KINDS.contains(&&**kind) => Failure::NoPage,
            News::Data(data) => {
                self.bytes = self.bytes.saturating_add(data.len());
                if self.bytes <= MOST_BYTES && bytes + data.len() <= MOST_FILE {
                    return Next::Tell(news);
                }
                Failure::TooLarge
            }
            News::Moved(address) | News::Again(address) => match secure(address) {
                Some(address) if self.may_load(&address) => {
                    // To load it again must not end at the form.
                    if is_page && self.is_answer {
                        self.address = address.clone();
                    }
                    let is_again = matches!(news, News::Again(_));
                    return Next::Follow { address, is_again };
                }
                Some(address) => Failure::Moved(address),
                None => Failure::Fetch(FetchProblem::Address),
            },
            News::Failed(problem) => Failure::Fetch(*problem),
            News::Done => {
                self.is_loaded |= is_page;
                return Next::Tell(news);
            }
            News::Found { .. } | News::Cookie(_) => return Next::Tell(news),
        };
        if is_page {
            self.state = State::Failed(failure);
        }
        Next::Tell(News::Failed(FetchProblem::Broken))
    }

    /// Returns whether this is the first picture of the page.
    pub fn drawn(&mut self) -> bool {
        let is_first = self.is_loaded && self.state == State::Opening;
        if is_first {
            self.state = State::There;
        }
        is_first
    }

    /// Why it did not open.
    pub fn reason(&self, failure: &Failure) -> String {
        let site = self.site();
        match failure {
            Failure::Moved(_) => "This address sends you to another site.".into(),
            Failure::NoPage => "This is a file and not a page.".into(),
            Failure::TooLarge => "This page is too large.".into(),
            Failure::Fetch(problem) => match problem {
                FetchProblem::Address | FetchProblem::Unreachable => {
                    format!("EvolOS does not reach {site}.")
                }
                FetchProblem::Offline => "This PC is offline.".into(),
                FetchProblem::Refused(404 | 410) => "This page does not exist.".into(),
                FetchProblem::Refused(code) => format!("{site} refused with {code}."),
                FetchProblem::Identity => format!("Somebody else answered instead of {site}."),
                FetchProblem::Date => "The clock of this PC is wrong.".into(),
                FetchProblem::Random => "This processor is too old for encryption.".into(),
                FetchProblem::Broken => "The connection broke.".into(),
            },
        }
    }

    pub fn shown(&self) -> &str {
        shown(&self.address)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::vec;

    fn page() -> Page {
        Page::new("https://example.com/a".into(), vec!["example.com".into()])
    }

    fn found(kind: &str) -> News {
        News::Found { kind: kind.into() }
    }

    const REFUSED: Next = Next::Tell(News::Failed(FetchProblem::Broken));

    #[test]
    fn a_page_is_there_with_its_first_picture() {
        let mut page = page();
        assert_eq!(
            page.wants(4, "https://example.com/a"),
            Some(page.address.clone())
        );
        assert!(!page.drawn(), "this is the picture of the last one");
        for news in [found("text/html"), News::Data(vec![1]), News::Done] {
            assert!(matches!(page.got(4, 0, news), Next::Tell(_)));
        }
        assert_eq!(page.state, State::Opening);
        assert!(page.drawn() && !page.drawn());
        assert_eq!(page.state, State::There);
    }

    #[test]
    fn files_come_only_from_where_the_person_agreed_to() {
        let mut page = page();
        page.wants(1, "https://example.com/a");
        let image = page.wants(2, "http://img.example.com/b.png");
        assert_eq!(image.as_deref(), Some("https://img.example.com/b.png"));
        for address in [
            "https://www.other.example/x",
            "https://other.example/y",
            "https://badexample.com/",
            "https://192.168.1.1/",
            "file:///a",
        ] {
            assert_eq!(page.wants(3, address), None, "{address}");
        }
        assert_eq!(page.left_out, ["other.example", "badexample.com"]);
        let moved = News::Moved("https://other.example/z".into());
        assert_eq!(page.got(2, 0, moved), REFUSED);
        assert_eq!(page.state, State::Opening, "a page can live without a file");
        let moved = News::Moved("http://example.com/c".into());
        let next = Next::Follow {
            address: "https://example.com/c".into(),
            is_again: false,
        };
        assert_eq!(page.got(2, 0, moved), next);
        page.allow(&["other.example".into()]);
        page.again();
        assert_eq!(page.wants(4, "https://other.example/y"), None, "too late");
        page.wants(5, "https://example.com/a");
        assert!(page.wants(6, "https://other.example/y").is_some() && page.left_out.is_empty());
    }

    #[test]
    fn a_page_that_cannot_open_says_why() {
        for (news, failure) in [
            (found("image/png"), Failure::NoPage),
            (
                News::Failed(FetchProblem::Refused(404)),
                Failure::Fetch(FetchProblem::Refused(404)),
            ),
            (
                News::Moved("https://b.example/".into()),
                Failure::Moved("https://b.example/".into()),
            ),
            (
                News::Moved("ftp://b.example/".into()),
                Failure::Fetch(FetchProblem::Address),
            ),
            (News::Data(vec![0; MOST_FILE + 1]), Failure::TooLarge),
        ] {
            let mut page = page();
            page.wants(1, "https://example.com/a");
            assert_eq!(page.got(1, 0, news), REFUSED);
            assert!(!page.reason(&failure).is_empty());
            assert_eq!(page.state, State::Failed(failure));
            assert!(!page.drawn());
        }
    }

    #[test]
    fn a_page_has_limits() {
        let mut page = page();
        for id in 0..MOST_FILES {
            assert!(page.wants(id, "https://example.com/a").is_some());
        }
        assert_eq!(page.wants(MOST_FILES, "https://example.com/a"), None);
        let half = || News::Data(vec![0; MOST_FILE / 2]);
        assert_eq!(page.got(1, MOST_FILE / 2 + 1, half()), REFUSED);
        for _ in 1..2 * MOST_BYTES / MOST_FILE {
            assert_eq!(page.got(1, 0, half()), Next::Tell(half()));
        }
        assert_eq!(page.got(1, 0, News::Data(vec![0])), REFUSED);
        page.again();
        assert!(page.wants(1, "https://example.com/a").is_some());
        assert_eq!(page.got(1, 0, half()), Next::Tell(half()));
    }

    #[test]
    fn the_way_back_leads_over_every_page() {
        let mut page = page();
        page.go_to("https://example.com/b".into());
        page.go_to("https://example.com/c".into());
        page.go_back();
        assert_eq!(page.shown(), "example.com/b");
        page.go_back();
        assert_eq!(page.shown(), "example.com/a");
        assert!(!page.can_go_back());
        page.go_back();
        assert_eq!(page.shown(), "example.com/a");
    }
}
