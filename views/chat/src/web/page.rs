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
/// Sites that send a page to each other in circles.
const MOST_TURNS: u32 = 10;
/// How a form is written, besides the one in parts.
const PLAIN_KINDS: [&str; 2] = ["application/x-www-form-urlencoded", "text/plain"];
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
    /// What the person opened. The server can send it on from there.
    pub opened: String,
    /// The page of another site that led here.
    from: Option<String>,
    /// How often sites have sent it on to each other.
    moves: u32,
    /// Sites that forms may send to.
    receivers: Vec<String>,
    /// What the person agreed to.
    pub sites: Vec<String>,
    pub state: State,
    /// Servers that it wanted files from without having them.
    pub left_out: Vec<String>,
    /// Sites whose pages may run scripts here.
    scripts: Vec<String>,
    /// Sites that may keep cookies here, each with what is below it.
    cookies: Vec<String>,
    /// The person entered too much for one form.
    pub has_too_much: bool,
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
    Follow {
        address: String,
        is_again: bool,
    },
    /// The page itself is on another site.
    Turn {
        address: String,
        is_again: bool,
    },
}

impl Page {
    pub fn new(address: String, sites: Vec<String>) -> Page {
        Page {
            opened: address.clone(),
            address,
            from: None,
            moves: 0,
            receivers: Vec::new(),
            has_too_much: false,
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

    /// For the site that it is on, and for the one that sent it there: nobody
    /// ever sees that one, but a login goes back to it. Returns those that
    /// changed.
    pub fn set_cookies(&mut self, is_on: bool) -> Vec<String> {
        let (own, first) = (server(&self.address), server(&self.opened));
        let own = [own.unwrap_or(""), first.unwrap_or("")];
        if is_on {
            let addresses = [&self.address, &self.opened];
            let sites = addresses.into_iter().filter_map(|it| site(it));
            let mut sites: Vec<String> = sites.map(String::from).collect();
            sites.dedup();
            self.cookies.retain(|it| !sites.contains(it));
            self.cookies.extend_from_slice(&sites);
            return sites;
        }
        let is_for = |site: &mut String| own.iter().any(|own| is_in_site(own, site));
        self.cookies.extract_if(.., is_for).collect()
    }

    /// Whether a form may send there without a question.
    pub fn may_send(&self, address: &str) -> bool {
        let is_own = is_on(address, &[self.site().into()]);
        let is_one_login = self
            .cookie_site()
            .is_some_and(|it| is_on(address, &[it.into()]));
        self.may_load(address) && (is_own || is_one_login || is_on(address, &self.receivers))
    }

    pub fn allow_sending(&mut self, sites: &[String]) {
        self.receivers.extend_from_slice(sites);
    }

    /// The cell knows of this page and speaks of it, not of the last one.
    pub fn is_asked_for(&self) -> bool {
        self.main.is_some()
    }

    /// Who wants this file, for the cookies that go along.
    pub fn asks(&self, file: &File) -> By {
        let site = self.cookie_site().unwrap_or("");
        let from = self.from.as_deref().and_then(server);
        let from = from.filter(|_| self.is_main(file.id));
        match from {
            Some(from) if is_in_site(from, site) => By::Own,
            Some(_) if file.content.is_some() => By::Foreign,
            Some(_) => By::Link,
            None => By::Own,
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
        self.has_too_much = data.len() > MAX_CONTENT;
        let mark = kind.strip_prefix("multipart/form-data; boundary=");
        let is_mark = |mark: &str| {
            let mut letters = mark.bytes();
            (1..=70).contains(&mark.len())
                && letters.all(|it| it.is_ascii_alphanumeric() || it == b'-')
        };
        if !PLAIN_KINDS.contains(&&*kind) && !mark.is_some_and(is_mark) {
            return None;
        }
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
        self.from = None;
        self.has_too_much = false;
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

    /// From the start, because where a server sends a page can be good only once.
    pub fn again(&mut self) {
        self.address = self.opened.clone();
        self.moves = 0;
        self.begin();
    }

    pub fn go_to(&mut self, address: String) {
        self.opened = address.clone();
        self.moves = 0;
        let last = core::mem::replace(&mut self.address, address);
        if self.before.len() == MOST_HISTORY {
            self.before.remove(0);
        }
        self.before.push(last);
        self.begin();
    }

    /// Goes where the page itself leads.
    pub fn follow(&mut self, address: String) {
        let from = self.address.clone();
        self.go_to(address);
        self.from = Some(from);
    }

    /// The server sent the page on to another site. That is a page of its own,
    /// with its own scripts and cookies.
    pub fn turn(&mut self, address: String, content: Option<Rc<Content>>) {
        self.move_to(&address);
        let from = core::mem::replace(&mut self.address, address);
        let misses_cookies = self.misses_cookies;
        self.begin();
        self.from = Some(from);
        self.moves += 1;
        self.misses_cookies = misses_cookies;
        self.is_answer = content.is_some();
        self.content = content;
    }

    /// To load it again must not end at a form.
    fn move_to(&mut self, address: &str) {
        if self.is_answer {
            self.opened = address.into();
        }
    }

    /// Goes to the answer to a form.
    pub fn send(&mut self, address: String, content: Rc<Content>) {
        self.follow(address);
        self.content = Some(content);
        self.is_answer = true;
    }

    pub fn go_back(&mut self) {
        if let Some(address) = self.before.pop() {
            self.opened = address.clone();
            self.moves = 0;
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
                    let is_again = matches!(news, News::Again(_));
                    let is_here = !is_page || site(&address) == Some(self.site());
                    if is_here {
                        if is_page {
                            self.move_to(&address);
                            self.address = address.clone();
                        }
                        return Next::Follow { address, is_again };
                    }
                    if is_again && !self.may_send(&address) {
                        // What the person entered was not meant for this one.
                        Failure::Moved(address)
                    } else if self.moves < MOST_TURNS {
                        return Next::Turn { address, is_again };
                    } else {
                        Failure::Fetch(FetchProblem::Broken)
                    }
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
