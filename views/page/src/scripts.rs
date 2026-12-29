//! Runs the scripts of a page. A person has allowed them, but they are still
//! code of strangers, so they get files only through `Wishes` and end at a limit.

use std::{
    collections::HashMap,
    io, mem,
    sync::{Arc, Mutex, MutexGuard},
    time::Duration,
};

use blitz_dom::{
    DocGuard, DocGuardMut, Document as _, DocumentConfig, EventDriver, NoopEventHandler,
};
use blitz_traits::{
    events::{DomEvent, UiEvent},
    net::{Bytes, NetHandler, NetProvider as _, Request, Url},
    time::Timestamp,
};
use blitz_vibey_script::{CookieProvider, FetchError, ScriptDocument, ScriptFetcher};

use crate::wishes::{Wishes, letters};

/// Passes of one loop.
const MOST_PASSES: u64 = 10_000_000;
/// Calls within calls.
const MOST_DEPTH: usize = 400;
/// Values that wait for their use.
const MOST_VALUES: usize = 200_000;
/// What scripts can ask for by themselves. The program counts all files again.
const MOST_REQUESTS: usize = 200;
/// Scripts that start each other without a pause wait for the next picture then.
const MOST_ROUNDS: usize = 8;
/// How the engine names a limit that was reached, and memory that is not there.
/// A script can catch only the last two.
const AT_LIMIT: [&str; 3] = [
    "RuntimeLimitError",
    "while allocating data block",
    "cannot allocate a buffer",
];
const PRELUDE: &str = include_str!("scripts/prelude.js");

/// What has arrived, by address. `None` if it is not there.
#[derive(Clone, Default)]
struct Files(Arc<Mutex<HashMap<String, Option<String>>>>);

impl Files {
    fn all(&self) -> MutexGuard<'_, HashMap<String, Option<String>>> {
        self.0.lock().expect("one thread")
    }

    fn has(&self, address: &str) -> bool {
        self.all().contains_key(address)
    }
}

impl ScriptFetcher for Files {
    fn fetch(&self, url: &Url) -> Result<String, FetchError> {
        let file = self.all().get(url.as_str()).cloned().flatten();
        file.ok_or_else(|| FetchError::Io(io::Error::other("not there")))
    }
}

struct Arrival {
    files: Files,
    wishes: Arc<Wishes>,
    /// What the page calls it. It may come from somewhere else.
    address: String,
}

impl Arrival {
    fn put(self, text: Option<String>) {
        self.files.all().insert(self.address, text);
        self.wishes.changed();
    }
}

impl NetHandler for Arrival {
    fn bytes(self: Box<Self>, _from: String, data: Bytes) {
        self.put(Some(letters(data.into())));
    }

    fn error(self: Box<Self>, _from: String, _error: String) {
        self.put(None);
    }
}

/// The program keeps the cookies, if the person allowed them.
struct Cookies(Arc<Wishes>);

impl CookieProvider for Cookies {
    fn cookies(&self, _page: &Url) -> String {
        self.0.cookies()
    }

    fn set_cookie(&mut self, _page: &Url, cookie: &str) {
        self.0.set_cookie(cookie);
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum State {
    /// Their files are on the way.
    Waiting,
    Running,
    /// They have reached a limit. The page stays as it is.
    Stopped,
}

pub struct Scripts {
    document: ScriptDocument,
    state: State,
    files: Files,
    wishes: Arc<Wishes>,
    /// What has to be there before the first script runs.
    needed: Vec<String>,
    /// What scripts asked for, by their own number.
    requests: Vec<(u64, String)>,
    request_count: usize,
}

impl Scripts {
    /// `started` is when the time was 0, since 1970.
    pub fn new(
        text: &str,
        config: DocumentConfig,
        wishes: Arc<Wishes>,
        started: Duration,
    ) -> Scripts {
        web_time::set(started + config.time_origin.since_origin());
        let files = Files::default();
        let mut document = ScriptDocument::from_markup(text, config)
            .without_timer_thread()
            .with_virtual_time()
            .with_fetcher(files.clone())
            .with_cookie_provider(Cookies(wishes.clone()));
        document.eval(PRELUDE);
        let limits = document.runtime_limits_mut();
        limits.set_loop_iteration_limit(MOST_PASSES);
        limits.set_recursion_limit(MOST_DEPTH);
        limits.set_stack_size_limit(MOST_VALUES);
        let addresses = document.external_script_urls();
        let scripts = Scripts {
            document,
            state: State::Waiting,
            files,
            wishes,
            needed: addresses.iter().map(|url| url.as_str().into()).collect(),
            requests: Vec::new(),
            request_count: 0,
        };
        for address in addresses {
            scripts.load(address);
        }
        scripts
    }

    pub fn look(&self) -> DocGuard<'_> {
        self.document.inner()
    }

    pub fn change(&mut self) -> DocGuardMut<'_> {
        self.document.inner_mut()
    }

    pub fn is_stopped(&self) -> bool {
        self.state == State::Stopped
    }

    /// When a script wants to run again.
    pub fn next(&self) -> Option<Timestamp> {
        let next = self.document.next_timer_deadline();
        next.filter(|_| self.state == State::Running)
    }

    fn load(&self, address: Url) {
        let arrival = Arrival {
            files: self.files.clone(),
            wishes: self.wishes.clone(),
            address: address.as_str().into(),
        };
        self.wishes
            .fetch(0, Request::get(address), Box::new(arrival));
    }

    /// Scripts ask for places and sizes, so the styles have to be there too.
    fn can_start(&self) -> bool {
        let is_styled = !self.look().has_pending_critical_resources();
        is_styled && self.needed.iter().all(|address| self.files.has(address))
    }

    /// Runs what is due.
    pub fn run(&mut self, now: Timestamp) {
        if self.state == State::Waiting && self.can_start() {
            self.state = State::Running;
        }
        if self.state != State::Running {
            let mut document = self.change();
            EventDriver::new(&mut *document, NoopEventHandler).flush_pending_events();
            return;
        }
        self.document.advance_clock_to(now);
        for _ in 0..MOST_ROUNDS {
            let has_run = self.document.poll(None);
            let has_answered = self.answer();
            self.look_at_errors();
            if self.is_stopped() || !(has_run || has_answered) {
                return;
            }
        }
    }

    pub fn take_input(&mut self, event: UiEvent, now: Timestamp) {
        if self.state == State::Running {
            self.document.advance_clock_to(now);
            self.document.handle_ui_event(event);
            self.look_at_errors();
        } else {
            let mut document = self.change();
            EventDriver::new(&mut *document, NoopEventHandler).handle_ui_event(event);
        }
    }

    pub fn take_click(&mut self, click: DomEvent, now: Timestamp) {
        if self.state == State::Running {
            self.document.advance_clock_to(now);
            self.document.dispatch_dom_event(click);
            self.look_at_errors();
        } else {
            let mut document = self.change();
            EventDriver::new(&mut *document, NoopEventHandler).handle_dom_event(click);
        }
    }

    fn look_at_errors(&mut self) {
        let errors = self.document.take_js_errors();
        let is_limit = |error: &String| AT_LIMIT.iter().any(|it| error.contains(it));
        if errors.iter().any(is_limit) {
            self.state = State::Stopped;
        }
    }

    /// Loads what scripts ask for and hands over what has arrived.
    fn answer(&mut self) -> bool {
        for message in self.document.take_messages() {
            let Some((id, address)) = message.split_once(' ') else {
                continue;
            };
            let (Ok(id), Ok(url)) = (id.parse(), Url::parse(address)) else {
                continue;
            };
            let address = String::from(url.as_str());
            self.request_count += 1;
            if self.request_count > MOST_REQUESTS {
                self.files.all().entry(address.clone()).or_default();
            } else if !self.files.has(&address) {
                self.load(url);
            }
            self.requests.push((id, address));
        }
        let requests = mem::take(&mut self.requests).into_iter();
        let (ready, waiting): (Vec<_>, Vec<_>) =
            requests.partition(|(_, address)| self.files.has(address));
        self.requests = waiting;
        for (id, _) in &ready {
            self.document.eval(&format!("__evolos_answer({id})"));
        }
        for (_, address) in &ready {
            self.files.all().remove(address);
        }
        !ready.is_empty()
    }
}
