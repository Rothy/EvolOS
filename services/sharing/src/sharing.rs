//! Signs a person in at GitHub and sends one contribution after another. Reaches
//! nothing itself.

use alloc::{collections::VecDeque, format, string::String, vec::Vec};
use core::time::Duration;
use evolos_driver_files::SharedDriver;
use evolos_protocol::{
    DriverPart, FetchProblem, MAX_POST, MAX_SHARING, MAX_TEXT, PostEvent, PostPlace, PostRequest,
    SharingEvent, SharingProblem, SharingRequest, SignIn,
};

use crate::{
    answers::{self, BROKEN, Code, KeyAnswer},
    contribution::Contribution,
};

/// In bytes. GitHub takes less, but it counts letters.
const LONGEST: usize = 128 << 10;

pub enum Input {
    ChatConnected,
    ChatLost,
    Chat(SharingRequest),
    FetcherConnected,
    FetcherLost,
    Fetcher(PostEvent),
    /// Only time has passed.
    Nothing,
}

#[derive(Debug, PartialEq, Eq)]
pub enum Output {
    Chat(SharingEvent),
    Fetcher(PostRequest<PostPlace>),
}

pub struct Sharing {
    /// The number of EvolOS at GitHub.
    client: &'static str,
    has_fetcher: bool,
    access: Access,
    arriving: Option<Arriving>,
    waiting: VecDeque<(u32, Contribution)>,
    post: Option<Post>,
    posts: u32,
    outputs: Vec<Output>,
}

enum Access {
    Out,
    Asking,
    Code {
        code: Code,
        ends: Duration,
        /// When to ask GitHub again whether the person entered it.
        next: Duration,
    },
    In {
        key: String,
        ends: Duration,
    },
}

struct Arriving {
    id: u32,
    content: Content,
    /// Why it cannot be sent, whatever still comes.
    problem: Option<SharingProblem>,
}

enum Content {
    View(String),
    Driver(SharedDriver),
    OldDevice(String),
}

enum Part {
    View(String),
    Driver(DriverPart),
    OldDevice(String),
}

impl Content {
    fn new(part: &Part) -> Content {
        match part {
            Part::View(_) => Content::View(String::new()),
            Part::Driver(_) => Content::Driver(SharedDriver::default()),
            Part::OldDevice(_) => Content::OldDevice(String::new()),
        }
    }

    fn problem(&self) -> SharingProblem {
        match self {
            Content::View(_) => SharingProblem::View,
            Content::Driver(_) => SharingProblem::Driver,
            Content::OldDevice(_) => SharingProblem::OldDevice,
        }
    }

    fn add(&mut self, part: Part) -> Result<(), SharingProblem> {
        match (self, part) {
            (Content::View(text), Part::View(new))
            | (Content::OldDevice(text), Part::OldDevice(new))
                if text.len() + new.len() <= LONGEST =>
            {
                *text += &new;
                Ok(())
            }
            (Content::Driver(driver), Part::Driver(new)) => driver.add(new),
            (content, _) => Err(content.problem()),
        }
    }

    fn contribution(&self) -> Result<Contribution, SharingProblem> {
        match self {
            Content::View(text) => Contribution::new(text),
            Content::Driver(driver) => Contribution::of_driver(driver),
            Content::OldDevice(text) => Contribution::of_old_device(text),
        }
    }
}

/// What is on its way to GitHub, and the answer so far.
struct Post {
    id: u32,
    about: About,
    status: Option<u16>,
    answer: Vec<u8>,
}

#[derive(Clone, Copy)]
enum About {
    Code,
    Key,
    /// `None` if nobody waits for the answer any more.
    Issue(Option<u32>),
}

impl Sharing {
    pub fn new(client: &'static str) -> Self {
        Sharing {
            client,
            has_fetcher: false,
            access: Access::Out,
            arriving: None,
            waiting: VecDeque::new(),
            post: None,
            posts: 0,
            outputs: Vec::new(),
        }
    }

    pub fn handle(&mut self, input: Input, now: Duration) -> Vec<Output> {
        match input {
            Input::ChatConnected => self.tell_state(),
            Input::ChatLost => {
                self.stop();
                if let Some(post) = &mut self.post {
                    post.about = About::Issue(None);
                }
            }
            Input::Chat(SharingRequest::View { id, text, last }) => {
                self.arrive(id, Part::View(text), last);
            }
            Input::Chat(SharingRequest::Driver { id, part, last }) => {
                self.arrive(id, Part::Driver(part), last);
            }
            Input::Chat(SharingRequest::OldDevice { id, text, last }) => {
                self.arrive(id, Part::OldDevice(text), last);
            }
            Input::Chat(SharingRequest::Stop) => self.stop(),
            Input::FetcherConnected => self.has_fetcher = true,
            Input::FetcherLost => {
                self.has_fetcher = false;
                if let Some(post) = self.post.take() {
                    self.lost(post.about, FetchProblem::Broken, now);
                }
            }
            Input::Fetcher(event) => self.fetcher(event, now),
            Input::Nothing => {}
        }
        self.pass_time(now);
        self.go_on();
        core::mem::take(&mut self.outputs)
    }

    /// When something happens without a message.
    pub fn deadline(&self) -> Option<Duration> {
        match &self.access {
            Access::Out | Access::Asking => None,
            Access::Code { ends, .. } if self.post.is_some() => Some(*ends),
            Access::Code { ends, next, .. } => Some(*ends.min(next)),
            Access::In { ends, .. } => Some(*ends),
        }
    }

    fn arrive(&mut self, id: u32, part: Part, last: bool) {
        if let Some(before) = self.arriving.take_if(|before| before.id != id) {
            self.fail(before.id, before.content.problem());
        }
        let mut arriving = self.arriving.take().unwrap_or_else(|| Arriving {
            id,
            content: Content::new(&part),
            problem: None,
        });
        if arriving.problem.is_none() {
            arriving.problem = arriving.content.add(part).err();
        }
        if !last {
            self.arriving = Some(arriving);
            return;
        }
        if self.waiting.len() == MAX_SHARING {
            return self.fail(id, arriving.content.problem());
        }
        let made = match arriving.problem {
            Some(problem) => Err(problem),
            None => arriving.content.contribution(),
        };
        match made {
            Ok(contribution) => self.waiting.push_back((id, contribution)),
            Err(problem) => self.fail(id, problem),
        }
    }

    fn stop(&mut self) {
        self.arriving = None;
        self.waiting.clear();
        if matches!(self.access, Access::Asking | Access::Code { .. }) {
            self.stop_post();
            self.change(Access::Out);
        }
    }

    fn stop_post(&mut self) {
        if self.post.take().is_some() {
            self.outputs.push(Output::Fetcher(PostRequest::Stop));
        }
    }

    fn fetcher(&mut self, event: PostEvent, now: Duration) {
        let (PostEvent::Answer { id, .. }
        | PostEvent::Data { id, .. }
        | PostEvent::Done { id }
        | PostEvent::Failed { id, .. }) = event;
        let Some(mut post) = self.post.take_if(|post| post.id == id) else {
            return;
        };
        match event {
            PostEvent::Answer { status, .. } => {
                post.status = Some(status);
                self.post = Some(post);
            }
            PostEvent::Data { data, .. } => {
                let is_too_long = post.answer.len() + data.len() > MAX_POST;
                let about = post.about;
                post.answer.extend(data);
                self.post = Some(post);
                if is_too_long {
                    self.stop_post();
                    self.lost(about, FetchProblem::Broken, now);
                }
            }
            PostEvent::Done { .. } => match post.status {
                Some(status) => self.answered(post.about, status, &post.answer, now),
                None => self.lost(post.about, FetchProblem::Broken, now),
            },
            PostEvent::Failed { problem, .. } => self.lost(post.about, problem, now),
        }
    }

    /// There is no answer. An issue is not sent again, because GitHub may have
    /// it already.
    fn lost(&mut self, about: About, problem: FetchProblem, now: Duration) {
        let is_sent = problem == FetchProblem::Broken;
        let problem = SharingProblem::Connection(problem);
        match about {
            About::Code => self.fail_sign_in(problem),
            About::Key => self.ask_later(None, now),
            About::Issue(id) if is_sent => self.end_issue(id, SharingProblem::Unconfirmed),
            About::Issue(id) => self.end_issue(id, problem),
        }
    }

    fn answered(&mut self, about: About, status: u16, answer: &[u8], now: Duration) {
        match about {
            About::Code => match answers::code(status, answer) {
                Ok(code) => self.change(Access::Code {
                    ends: now.saturating_add(code.lasts),
                    next: now.saturating_add(code.interval),
                    code,
                }),
                Err(problem) => self.fail_sign_in(problem),
            },
            About::Key => {
                let Access::Code { code, .. } = &self.access else {
                    return;
                };
                match answers::key(status, answer, code.interval) {
                    Ok(KeyAnswer::Key(key)) => self.change(Access::In {
                        ends: now.saturating_add(key.lasts),
                        key: key.text,
                    }),
                    Ok(KeyAnswer::Wait(interval)) => self.ask_later(interval, now),
                    Err(BROKEN) => self.ask_later(None, now),
                    Err(problem) => self.fail_sign_in(problem),
                }
            }
            About::Issue(id) => match answers::published(status, answer) {
                Ok(published) => {
                    if let Some(id) = id {
                        self.outputs.push(Output::Chat(SharingEvent::Shared {
                            id,
                            number: published.number,
                            by: published.by,
                        }));
                    }
                }
                Err(problem) => {
                    self.end_issue(id, problem);
                    if problem == SharingProblem::SignedOut {
                        self.fail_sign_in(problem);
                    }
                }
            },
        }
    }

    fn ask_later(&mut self, new: Option<Duration>, now: Duration) {
        if let Access::Code { code, next, .. } = &mut self.access {
            code.interval = new.unwrap_or(code.interval);
            *next = now.saturating_add(code.interval);
        }
    }

    fn pass_time(&mut self, now: Duration) {
        match &self.access {
            Access::Code { ends, .. } if *ends <= now => {
                self.stop_post();
                self.fail_sign_in(SharingProblem::TooLate);
            }
            Access::Code { next, .. } if *next > now || self.post.is_some() => {}
            Access::Code { .. } if !self.has_fetcher => self.ask_later(None, now),
            Access::Code { code, .. } => {
                let form = format!(
                    "client_id={}&device_code={}&grant_type={}",
                    encoded(self.client),
                    encoded(&code.device),
                    encoded("urn:ietf:params:oauth:grant-type:device_code"),
                );
                self.send(About::Key, PostPlace::SignInKey, String::new(), form.into());
            }
            Access::In { ends, .. } if *ends <= now => self.change(Access::Out),
            _ => {}
        }
    }

    /// Does the next thing if nothing is on its way.
    fn go_on(&mut self) {
        if self.post.is_some() || self.waiting.is_empty() {
            return;
        }
        match &self.access {
            Access::Asking | Access::Code { .. } => {}
            _ if !self.has_fetcher => {
                self.fail_waiting(SharingProblem::Connection(FetchProblem::Offline));
            }
            Access::Out => {
                self.change(Access::Asking);
                let form = format!("client_id={}", encoded(self.client));
                let place = PostPlace::SignInCode;
                self.send(About::Code, place, String::new(), form.into());
            }
            Access::In { key, .. } => {
                let key = key.clone();
                if let Some((id, contribution)) = self.waiting.pop_front() {
                    let about = About::Issue(Some(id));
                    self.send(about, PostPlace::Issues, key, contribution.issue());
                }
            }
        }
    }

    fn send(&mut self, about: About, place: PostPlace, key: String, data: Vec<u8>) {
        self.posts = self.posts.wrapping_add(1);
        let id = self.posts;
        self.post = Some(Post {
            id,
            about,
            status: None,
            answer: Vec::new(),
        });
        let first = PostRequest::Post {
            id,
            place,
            key,
            size: data.len() as u32,
        };
        self.outputs.push(Output::Fetcher(first));
        let parts = data.chunks(MAX_TEXT).map(|part| PostRequest::Data {
            id,
            data: part.into(),
        });
        self.outputs.extend(parts.map(Output::Fetcher));
    }

    fn fail_sign_in(&mut self, problem: SharingProblem) {
        self.change(Access::Out);
        self.fail_waiting(problem);
    }

    fn fail_waiting(&mut self, problem: SharingProblem) {
        for (id, _) in core::mem::take(&mut self.waiting) {
            self.fail(id, problem);
        }
    }

    fn end_issue(&mut self, id: Option<u32>, problem: SharingProblem) {
        if let Some(id) = id {
            self.fail(id, problem);
        }
    }

    fn fail(&mut self, id: u32, problem: SharingProblem) {
        let event = SharingEvent::Failed { id, problem };
        self.outputs.push(Output::Chat(event));
    }

    fn change(&mut self, access: Access) {
        self.access = access;
        self.tell_state();
    }

    fn tell_state(&mut self) {
        let state = match &self.access {
            Access::Out => SignIn::Out,
            Access::Asking => SignIn::Asking,
            Access::Code { code, .. } => SignIn::Code(code.user.clone()),
            Access::In { .. } => SignIn::In,
        };
        self.outputs.push(Output::Chat(SharingEvent::State(state)));
    }
}

/// As forms need it.
fn encoded(text: &str) -> String {
    let mut form = String::new();
    for byte in text.bytes() {
        if byte.is_ascii_alphanumeric() || b"-._~".contains(&byte) {
            form.push(byte.into());
        } else {
            form += &format!("%{byte:02X}");
        }
    }
    form
}

#[cfg(test)]
mod chain;
#[cfg(test)]
mod tests;
