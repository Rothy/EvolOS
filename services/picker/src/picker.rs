//! Holds the conversation and hands each question to the best model there is.

use crate::{http, lookup::Lookups, openai};
use alloc::{
    collections::VecDeque,
    format,
    string::{String, ToString},
    vec::Vec,
};
use core::{mem, net::SocketAddrV4, time::Duration};
use evolos_actions::about;
use evolos_protocol::{
    CloudEvent, CloudRequest, ConnectionEvent, ConnectionRequest, End, MAX_CHOSEN, MAX_POST,
    MAX_TEXT, ModelEvent, ModelRequest, ModelsEvent, ModelsRequest, PostEvent, RemoteModel, Server,
    Speed, parts,
};
use evolos_views::{Choice, INSTRUCTIONS, Offers, offers::OPEN};

const LONGEST_QUESTION: usize = 64 << 10;
/// Models sometimes repeat themselves without end.
pub const LONGEST_ANSWER: usize = 32 << 10;
/// The same for the description of a view.
pub const LONGEST_VIEW: usize = 16 << 10;
/// Billions of parameters up to which a model chooses among ready-made views
/// instead of building one.
const SMALL: f32 = 14.0;
/// Older messages are forgotten.
const LONGEST_CONVERSATION: usize = 64 << 10;
const MOST_MESSAGES: usize = 120;
/// How much of the conversation goes to another computer with a question.
const LONGEST_CONTEXT: usize = 24 << 10;
/// The model on this PC reads slowly, so it gets less of what it missed.
const LONGEST_RECAP: usize = 3000;
const LONGEST_RECAP_MESSAGE: usize = 1000;

const CONNECT_LIMIT: Duration = Duration::from_secs(5);
/// A large model has to be loaded first, from a slow disk if need be.
pub const FIRST_WORD_LIMIT: Duration = Duration::from_secs(300);
const NEXT_WORD_LIMIT: Duration = Duration::from_secs(60);
/// For models that think before they answer.
const THINKING_LIMIT: Duration = Duration::from_secs(600);
/// How long a model that failed is left out.
pub const PAUSE: Duration = Duration::from_secs(60);

pub enum Input {
    ChatConnected,
    ChatLost,
    Chat(ModelRequest),
    Models(ModelsRequest),
    LocalConnected,
    LocalLost,
    Local(ModelEvent),
    NetworkConnected,
    NetworkLost,
    Network(ConnectionEvent),
    CloudConnected,
    CloudLost,
    Cloud(CloudEvent),
    /// Only time went by.
    Nothing,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Output {
    Chat(ModelEvent),
    Models(ModelsEvent),
    Local(ModelRequest),
    Network(ConnectionRequest),
    Cloud(CloudRequest),
}

struct Message {
    user: bool,
    text: String,
    end: End,
    by: Option<RemoteModel>,
    /// What models hear instead of the text, if that is the description of a
    /// view.
    summary: Option<String>,
}

impl Message {
    fn summarize(&mut self) {
        let Some(summary) = &mut self.summary else {
            return;
        };
        if let Some(Choice { view, .. }) = Choice::read(&self.text) {
            *summary = view.map_or(
                "There is no ready-made view for this.".into(),
                |id| match &*id {
                    OPEN => "I changed the open view.".into(),
                    _ => format!("I opened the ready-made view \"{id}\"."),
                },
            );
        } else if let Ok(view) = evolos_views::check(&self.text) {
            *summary = format!("I built the view \"{}\".", view.title);
        }
    }

    fn for_models(&self) -> &str {
        self.summary.as_deref().unwrap_or(&self.text)
    }
}

/// The model on this PC.
enum Local {
    Loading(u8),
    Ready { name: String, chat: u32, left: u8 },
    Unavailable(String),
}

struct Pause {
    server: Server,
    /// Without a name, the whole server is left out.
    name: Option<String>,
    until: Duration,
}

/// A question that waits for its answer.
struct Turn {
    facts: String,
    is_view: bool,
    in_words: bool,
    /// The ready-made views for this wish.
    offers: Option<Offers>,
    /// Who else could answer, the best one first.
    others: VecDeque<RemoteModel>,
    /// The model on this PC answers if there is none.
    remote: Option<Remote>,
}

impl Turn {
    /// What the model with this name chooses from, unless it builds the view.
    fn offers_for(&self, name: &str, is_here: bool) -> Option<&Offers> {
        let is_small = billions(name).map_or(is_here, |size| size <= SMALL);
        self.offers.as_ref().filter(|_| is_small)
    }
}

/// The size of a model, if its name says it, as in "gemma3:4b".
fn billions(name: &str) -> Option<f32> {
    let name = name.to_ascii_lowercase();
    let parts = name.split(|letter: char| !letter.is_ascii_alphanumeric() && letter != '.');
    let sizes = parts.filter_map(|part| {
        let size = part.strip_suffix('b')?;
        size.strip_prefix('e').unwrap_or(size).parse::<f32>().ok()
    });
    sizes.reduce(f32::max)
}

/// How a model on another computer is asked for a view.
struct Attempt {
    /// Not every server can hold its models to a schema.
    has_schema: bool,
    /// The answer before and what was wrong with it.
    refused: Option<(String, String)>,
}

struct Remote {
    model: RemoteModel,
    id: u32,
    question: Vec<u8>,
    response: http::Response,
    stream: openai::Stream,
    until: Duration,
    asked: Duration,
    /// When the first text came.
    began: Option<Duration>,
    pieces: u32,
    attempt: Option<Attempt>,
    /// The chat only gets it if it is valid.
    view: String,
}

pub struct Picker {
    now: Duration,
    outputs: Vec<Output>,
    has_chat: bool,
    has_network: bool,
    /// Models on the internet whose keys are open.
    cloud: Vec<RemoteModel>,
    local: Local,
    /// Until its first sign of being ready, the model on this PC tells what was
    /// said before.
    is_local_new: bool,
    /// Answers the model on this PC still has to finish. More than one if
    /// nobody waits for the first any more.
    local_owes: u32,
    history: Vec<Message>,
    /// The last message of it goes on.
    is_history_open: bool,
    /// Nothing was asked yet, so the model on this PC may know more.
    is_fresh: bool,
    chat: u32,
    messages: Vec<Message>,
    /// How many of the messages the model on this PC knows.
    known_here: usize,
    chosen: Vec<RemoteModel>,
    pauses: Vec<Pause>,
    incoming: String,
    facts: String,
    form: String,
    wants_view: bool,
    wants_words: bool,
    turn: Option<Turn>,
    lookups: Lookups,
    ids: u32,
    told_by: Option<RemoteModel>,
    told_status: Option<ModelEvent>,
}

impl Default for Picker {
    fn default() -> Picker {
        Picker {
            now: Duration::ZERO,
            outputs: Vec::new(),
            has_chat: false,
            has_network: false,
            cloud: Vec::new(),
            local: Local::Loading(0),
            is_local_new: true,
            local_owes: 0,
            history: Vec::new(),
            is_history_open: false,
            is_fresh: true,
            chat: 0,
            messages: Vec::new(),
            known_here: 0,
            chosen: Vec::new(),
            pauses: Vec::new(),
            incoming: String::new(),
            facts: String::new(),
            form: String::new(),
            wants_view: false,
            wants_words: false,
            turn: None,
            lookups: Lookups::default(),
            ids: 0,
            told_by: None,
            told_status: None,
        }
    }
}

impl Picker {
    pub fn handle(&mut self, input: Input, now: Duration) -> Vec<Output> {
        self.now = now;
        self.pauses.retain(|pause| now < pause.until);
        match input {
            Input::ChatConnected => self.chat_connected(),
            Input::ChatLost => self.chat_lost(),
            Input::Chat(request) => self.request(request),
            Input::Models(ModelsRequest::Ask(server)) => self.look_up(server),
            Input::Models(ModelsRequest::Use(models)) => self.choose(models),
            Input::LocalConnected => self.local_lost(),
            Input::LocalLost => self.local_lost(),
            Input::Local(event) => self.local(event),
            Input::NetworkConnected => {
                self.network_lost();
                self.has_network = true;
                self.pauses.clear();
            }
            Input::NetworkLost => self.network_lost(),
            Input::Network(event) => self.network(event),
            Input::CloudConnected | Input::CloudLost => self.cloud_lost(),
            Input::Cloud(event) => self.cloud(event),
            Input::Nothing => {}
        }
        if self.remote().is_some_and(|remote| now >= remote.until) {
            self.fail(false);
        }
        self.lookups.go_on(now, &mut self.ids, &mut self.outputs);
        if self.has_chat && self.turn.is_none() {
            let is_alone = matches!(self.local, Local::Unavailable(_));
            if is_alone && self.next_remote().is_none() {
                self.pauses.clear();
            }
            self.tell_status();
        }
        mem::take(&mut self.outputs)
    }

    /// When [`Input::Nothing`] is due if nothing else happens.
    pub fn deadline(&self) -> Option<Duration> {
        let pauses = self.pauses.iter().map(|pause| pause.until);
        let answer = self.remote().map(|remote| remote.until);
        pauses.chain(answer).chain(self.lookups.deadline()).min()
    }

    fn remote(&self) -> Option<&Remote> {
        self.turn.as_ref()?.remote.as_ref()
    }

    // What the chat sees.

    fn tell(&mut self, event: ModelEvent) {
        self.outputs.push(Output::Chat(event));
    }

    fn tell_by(&mut self, by: Option<RemoteModel>) {
        if self.told_by != by {
            self.told_by.clone_from(&by);
            self.tell(ModelEvent::By(by));
        }
    }

    fn tell_status(&mut self) {
        self.tell_by(self.next_remote().cloned());
        let status = self.status();
        if status.is_some() && status != self.told_status {
            self.told_status.clone_from(&status);
            self.outputs.extend(status.map(Output::Chat));
        }
    }

    fn next_remote(&self) -> Option<&RemoteModel> {
        self.chosen.iter().find(|model| self.is_usable(model))
    }

    fn is_usable(&self, model: &RemoteModel) -> bool {
        let is_paused = self.pauses.iter().any(|pause| {
            pause.server == model.server
                && pause.name.as_ref().is_none_or(|name| *name == model.name)
        });
        let is_there = match model.server {
            Server::Computer(_) => self.has_network,
            Server::Cloud(_) => self.cloud.contains(model),
        };
        is_there && !is_paused
    }

    /// `None` as long as the model on this PC gets ready for this conversation.
    fn status(&self) -> Option<ModelEvent> {
        if self.next_remote().is_some() {
            let name = match &self.local {
                Local::Ready { name, .. } => name.clone(),
                _ => String::new(),
            };
            return Some(ModelEvent::Ready {
                name,
                chat: self.chat,
                left: 100,
            });
        }
        match &self.local {
            Local::Loading(percent) => Some(ModelEvent::Loading(*percent)),
            // It does not matter why this PC has no model.
            Local::Unavailable(_) if !self.chosen.is_empty() => {
                let is_computer = |model: &RemoteModel| matches!(model.server, Server::Computer(_));
                let reason = match self.chosen.iter().any(is_computer) {
                    true => "this PC is offline",
                    false => "the keys are locked",
                };
                Some(ModelEvent::Unavailable(reason.into()))
            }
            Local::Unavailable(reason) => Some(ModelEvent::Unavailable(reason.clone())),
            Local::Ready { name, chat, left } => (*chat == self.chat).then(|| ModelEvent::Ready {
                name: name.clone(),
                chat: *chat,
                left: *left,
            }),
        }
    }

    fn chat_connected(&mut self) {
        self.chat_lost();
        self.has_chat = true;
        self.tell_history();
    }

    /// Nobody listens any more, and whoever asked the user is gone, too.
    fn chat_lost(&mut self) {
        self.give_up();
        self.lookups.stop(&mut self.outputs);
        self.incoming.clear();
        self.facts.clear();
        self.form.clear();
        self.wants_view = false;
        self.wants_words = false;
        self.chosen.clear();
        self.has_chat = false;
        self.told_by = None;
        self.told_status = None;
    }

    fn tell_history(&mut self) {
        let mut events = Vec::new();
        let mut by = None;
        for message in &self.messages {
            if !message.user && message.by != by {
                by.clone_from(&message.by);
                events.push(ModelEvent::By(by.clone()));
            }
            let mut rest = parts(&message.text).peekable();
            while let Some(part) = rest.next() {
                events.push(ModelEvent::History {
                    user: message.user,
                    text: part.into(),
                    last: rest.peek().is_none(),
                    end: message.end,
                    view: message.summary.is_some(),
                });
            }
        }
        self.told_by = by;
        self.outputs.extend(events.into_iter().map(Output::Chat));
    }

    fn request(&mut self, request: ModelRequest) {
        match request {
            ModelRequest::Say { chat, text, last } => {
                if chat != self.chat || self.turn.is_some() {
                    return;
                }
                if self.incoming.len() + text.len() <= LONGEST_QUESTION {
                    self.incoming.push_str(&text);
                }
                if last {
                    self.ask();
                }
            }
            ModelRequest::View { chat } => {
                self.wants_view |= chat == self.chat && self.turn.is_none();
            }
            ModelRequest::Words { chat } => {
                self.wants_words |= chat == self.chat && self.turn.is_none();
            }
            ModelRequest::Facts { chat, text } => {
                let fits = self.facts.len() + text.len() <= LONGEST_QUESTION;
                if chat == self.chat && self.turn.is_none() && fits {
                    self.facts.push_str(&text);
                }
            }
            ModelRequest::Form { chat, text } => {
                let fits = self.form.len() + text.len() <= LONGEST_QUESTION;
                if chat == self.chat && self.turn.is_none() && fits {
                    self.form.push_str(&text);
                }
            }
            ModelRequest::Stop => match self.remote() {
                Some(_) => self.finish_remote(End::Stopped),
                // Its answer says when it is over.
                None if self.turn.is_some() => self.tell_local(ModelRequest::Stop),
                None => {}
            },
            ModelRequest::NewChat { chat } => {
                self.give_up();
                self.incoming.clear();
                self.facts.clear();
                self.form.clear();
                self.wants_view = false;
                self.wants_words = false;
                self.messages.clear();
                self.is_fresh = false;
                self.chat = chat;
                self.told_status = None;
                self.start_again_here();
            }
        }
    }

    // Who answers.

    fn choose(&mut self, mut models: Vec<RemoteModel>) {
        models.truncate(MAX_CHOSEN);
        self.pauses.clear();
        if let Some(turn) = &mut self.turn {
            turn.others.retain(|model| models.contains(model));
        }
        let is_refused = |remote: &Remote| !models.contains(&remote.model);
        let is_refused = self.remote().is_some_and(is_refused);
        self.chosen = models;
        if is_refused {
            self.finish_remote(End::Stopped);
        }
    }

    fn ask(&mut self) {
        self.is_fresh = false;
        let question = mem::take(&mut self.incoming);
        let is_view = mem::take(&mut self.wants_view);
        for (user, text, end, summary) in [
            (true, question, End::Finished, None),
            (
                false,
                String::new(),
                End::Stopped,
                is_view.then(String::new),
            ),
        ] {
            self.messages.push(Message {
                user,
                text,
                end,
                by: None,
                summary,
            });
        }
        self.turn = Some(Turn {
            facts: mem::take(&mut self.facts),
            is_view,
            in_words: mem::take(&mut self.wants_words),
            offers: Offers::read(&mem::take(&mut self.form)).filter(|_| is_view),
            others: self.chosen.iter().cloned().collect(),
            remote: None,
        });
        self.ask_next();
    }

    fn ask_next(&mut self) {
        let next = loop {
            let Some(turn) = &mut self.turn else {
                return;
            };
            turn.remote = None;
            match turn.others.pop_front() {
                Some(model) if self.is_usable(&model) => break Some(model),
                Some(_) => {}
                None => break None,
            }
        };
        if let Some(answer) = self.messages.last_mut() {
            answer.by.clone_from(&next);
        }
        self.tell_by(next.clone());
        if self.has_nothing_ready(next.as_ref()) {
            self.write(evolos_views::NOTHING);
            return self.finish(End::Finished, Speed::default());
        }
        match next {
            Some(model) => {
                let is_view = self.turn.as_ref().is_some_and(|turn| turn.is_view);
                let attempt = is_view.then_some(Attempt {
                    has_schema: true,
                    refused: None,
                });
                self.ask_remote(model, attempt);
            }
            None => self.ask_local(),
        }
    }

    /// Whether this model would have to choose, but there is nothing to choose
    /// from.
    fn has_nothing_ready(&self, model: Option<&RemoteModel>) -> bool {
        let Some(turn) = &self.turn else {
            return false;
        };
        let offers = match (model, &self.local) {
            (Some(model), _) => turn.offers_for(&model.name, false),
            (None, Local::Ready { name, .. }) => turn.offers_for(name, true),
            _ => None,
        };
        offers.is_some_and(|offers| offers.views.is_empty())
    }

    fn ask_remote(&mut self, model: RemoteModel, attempt: Option<Attempt>) {
        let Some(turn) = &mut self.turn else {
            return;
        };
        let offers = turn.offers_for(&model.name, false);
        // The offers say all that a choice needs.
        let facts = offers.map_or(&*turn.facts, |_| "");
        let json = question(&model.name, facts, &self.messages, attempt.as_ref(), offers);
        self.ids += 1;
        let id = self.ids;
        let (question, limit) = match model.server {
            Server::Computer(to) => {
                let open = ConnectionRequest::Open { id, to };
                self.outputs.push(Output::Network(open));
                (http::post(to, openai::CHAT, &json), CONNECT_LIMIT)
            }
            Server::Cloud(_) => {
                if json.len() > MAX_POST {
                    return self.ask_next();
                }
                let ask = CloudRequest::Ask {
                    id,
                    model: model.clone(),
                    size: json.len() as u32,
                };
                self.outputs.push(Output::Cloud(ask));
                for part in json.as_bytes().chunks(MAX_TEXT) {
                    let data = part.to_vec();
                    let data = CloudRequest::Data { id, data };
                    self.outputs.push(Output::Cloud(data));
                }
                // The fetcher gives up earlier if nobody connects.
                (Vec::new(), FIRST_WORD_LIMIT)
            }
        };
        turn.remote = Some(Remote {
            question,
            model,
            id,
            response: http::Response::default(),
            stream: openai::Stream::default(),
            until: self.now + limit,
            asked: self.now,
            began: None,
            pieces: 0,
            attempt,
            view: String::new(),
        });
    }

    fn ask_local(&mut self) {
        let name = match &self.local {
            Local::Ready { name, chat, .. } if *chat == self.chat => name.clone(),
            _ => return self.finish(End::Interrupted, Speed::default()),
        };
        let missed = self.missed();
        let Some(turn) = &mut self.turn else {
            return;
        };
        let (is_view, in_words) = (turn.is_view, turn.in_words);
        let form = turn.offers_for(&name, true).map(Offers::write);
        let facts = match form {
            Some(_) => String::new(),
            None => missed + &mem::take(&mut turn.facts),
        };
        let chat = self.chat;
        if is_view {
            // It forgets everything about it afterwards.
            self.tell_local(ModelRequest::View { chat });
            for part in form.iter().flat_map(|form| parts(form)) {
                let text = part.into();
                self.tell_local(ModelRequest::Form { chat, text });
            }
        } else {
            self.known_here = self.messages.len();
        }
        if in_words {
            self.tell_local(ModelRequest::Words { chat });
        }
        if !facts.is_empty() {
            for part in parts(&facts) {
                let text = part.into();
                self.outputs
                    .push(Output::Local(ModelRequest::Facts { chat, text }));
            }
        }
        let question = self.messages[self.messages.len() - 2].text.clone();
        let mut rest = parts(&question).peekable();
        while let Some(part) = rest.next() {
            self.outputs.push(Output::Local(ModelRequest::Say {
                chat,
                text: part.into(),
                last: rest.peek().is_none(),
            }));
        }
        self.local_owes += 1;
    }

    /// What the model on this PC did not hear, the newest of it.
    fn missed(&self) -> String {
        let mut lines = Vec::new();
        let mut room = LONGEST_RECAP;
        for message in self.messages[self.known_here..self.messages.len() - 2]
            .iter()
            .rev()
            .filter(|message| !message.for_models().is_empty())
        {
            let who = if message.user { "User" } else { "You" };
            let text = message.for_models();
            let end = text.floor_char_boundary(LONGEST_RECAP_MESSAGE);
            let line = format!("{who}: {}\n", &text[..end]);
            if line.len() > room {
                break;
            }
            room -= line.len();
            lines.push(line);
        }
        if lines.is_empty() {
            return String::new();
        }
        lines.reverse();
        format!("This was said before:\n{}\n", lines.concat())
    }

    /// Nobody waits for the answer any more.
    fn give_up(&mut self) {
        let Some(turn) = self.turn.take() else {
            return;
        };
        match turn.remote {
            Some(Remote { id, model, .. }) => self.disconnect(id, model.server),
            None => self.tell_local(ModelRequest::Stop),
        }
    }

    fn finish(&mut self, end: End, speed: Speed) {
        self.turn = None;
        if let Some(answer) = self.messages.last_mut() {
            answer.end = end;
            answer.summarize();
        }
        let forgotten = shorten(&mut self.messages);
        self.known_here = self.known_here.saturating_sub(forgotten);
        let status = self.status();
        let left = match &status {
            Some(ModelEvent::Ready { left, .. }) => {
                let left = *left;
                self.told_status = status;
                left
            }
            _ => 100,
        };
        self.tell(ModelEvent::Done {
            chat: self.chat,
            end,
            left,
            speed,
        });
    }

    // The model on this PC.

    fn tell_local(&mut self, request: ModelRequest) {
        self.outputs.push(Output::Local(request));
    }

    /// It forgets everything and joins the conversation of the chat.
    fn start_again_here(&mut self) {
        self.known_here = 0;
        self.local_owes = 0;
        if !self.is_local_new && matches!(self.local, Local::Ready { .. }) {
            // Not ready until it says so for this conversation.
            if let Local::Ready { chat, .. } = &mut self.local {
                *chat = self.chat.wrapping_add(1);
            }
            self.tell_local(ModelRequest::NewChat { chat: self.chat });
        }
    }

    fn local_lost(&mut self) {
        self.local = Local::Loading(0);
        self.is_local_new = true;
        self.local_owes = 0;
        self.known_here = 0;
        self.history.clear();
        self.is_history_open = false;
        if self.turn.as_ref().is_some_and(|turn| turn.remote.is_none()) {
            self.finish(End::Interrupted, Speed::default());
        }
    }

    fn local(&mut self, event: ModelEvent) {
        let is_awaited =
            self.local_owes == 1 && self.turn.as_ref().is_some_and(|turn| turn.remote.is_none());
        match event {
            ModelEvent::Loading(percent) => self.local = Local::Loading(percent),
            ModelEvent::Unavailable(reason) => self.local = Local::Unavailable(reason),
            ModelEvent::History {
                user,
                text,
                last,
                end,
                view,
            } => self.local_history(user, &text, last.then_some(end), view),
            ModelEvent::Ready { name, chat, left } => {
                self.local = Local::Ready { name, chat, left };
                if mem::take(&mut self.is_local_new) {
                    self.meet_local(chat);
                }
            }
            ModelEvent::Reading { chat, .. } => {
                if is_awaited && chat == self.chat {
                    self.tell(event);
                }
            }
            ModelEvent::Text { chat, text } => {
                if is_awaited && chat == self.chat {
                    self.write(&text);
                }
            }
            ModelEvent::Done {
                chat,
                end,
                left: room,
                speed,
            } => {
                if chat != self.chat || self.local_owes == 0 {
                    return;
                }
                self.local_owes -= 1;
                if let Local::Ready { left, .. } = &mut self.local {
                    *left = room;
                }
                if is_awaited {
                    self.finish(end, speed);
                }
            }
            ModelEvent::By(_) => {}
        }
    }

    fn local_history(&mut self, user: bool, text: &str, end: Option<End>, is_view: bool) {
        if !self.is_local_new || !self.is_fresh {
            return;
        }
        if !self.is_history_open {
            shorten(&mut self.history);
            self.history.push(Message {
                user,
                text: String::new(),
                end: End::Finished,
                by: None,
                summary: is_view.then(String::new),
            });
        }
        if let Some(message) = self.history.last_mut() {
            let room = LONGEST_QUESTION.saturating_sub(message.text.len());
            let fitting = &text[..text.floor_char_boundary(room)];
            message.text.push_str(fitting);
            if let Some(end) = end {
                message.end = end;
                message.summarize();
            }
        }
        self.is_history_open = end.is_none();
    }

    /// The first conversation is that of the model on this PC, every other one
    /// is that of the chat.
    fn meet_local(&mut self, chat: u32) {
        if !self.is_fresh {
            self.history.clear();
            return self.start_again_here();
        }
        self.is_fresh = false;
        self.chat = chat;
        self.messages = mem::take(&mut self.history);
        self.known_here = self.messages.len();
        if self.has_chat {
            self.tell_history();
        }
    }

    // Models on other computers.

    fn look_up(&mut self, server: SocketAddrV4) {
        self.lookups.add(server);
        if !self.has_network {
            self.lookups.network_lost(&mut self.outputs);
        }
    }

    fn disconnect(&mut self, id: u32, server: Server) {
        self.outputs.push(match server {
            Server::Computer(_) => Output::Network(ConnectionRequest::Close { id }),
            Server::Cloud(_) => Output::Cloud(CloudRequest::Stop),
        });
    }

    fn is_asking_cloud(&self) -> Option<bool> {
        let remote = self.remote()?;
        Some(matches!(remote.model.server, Server::Cloud(_)))
    }

    fn network_lost(&mut self) {
        self.has_network = false;
        self.lookups.network_lost(&mut self.outputs);
        if self.is_asking_cloud() == Some(false) {
            self.fail(false);
        }
    }

    fn cloud_lost(&mut self) {
        self.cloud.clear();
        if self.is_asking_cloud() == Some(true) {
            self.fail(false);
        }
    }

    fn cloud(&mut self, event: CloudEvent) {
        let event = match event {
            CloudEvent::Models(models) => {
                self.cloud = models;
                // Maybe with other keys.
                let is_computer = |pause: &Pause| matches!(pause.server, Server::Computer(_));
                return self.pauses.retain(is_computer);
            }
            CloudEvent::Answer(event) => event,
        };
        let (PostEvent::Answer { id, .. }
        | PostEvent::Data { id, .. }
        | PostEvent::Done { id }
        | PostEvent::Failed { id, .. }) = event;
        if self.is_asking_cloud() != Some(true) || self.remote().is_none_or(|it| it.id != id) {
            return;
        }
        match event {
            PostEvent::Answer { status, .. } => match status {
                200..=299 => {}
                // The provider works, but not for this model or question.
                400 | 404 | 413 | 422 => self.fail(true),
                _ => self.fail(false),
            },
            PostEvent::Data { data, .. } => self.read_content(&data),
            PostEvent::Done { .. } => self.answer_is_over(),
            PostEvent::Failed { .. } => self.fail(false),
        }
    }

    fn network(&mut self, event: ConnectionEvent) {
        let has_question = self.is_asking_cloud() == Some(false);
        let is_answer = |id| has_question && self.remote().is_some_and(|it| it.id == id);
        match event {
            ConnectionEvent::Found(server) => self.look_up(server),
            ConnectionEvent::Searched => self.lookups.search_is_over(),
            ConnectionEvent::Opened { id } if is_answer(id) => self.send_question(),
            ConnectionEvent::Opened { id } => self.lookups.opened(id, &mut self.outputs),
            ConnectionEvent::Data { id, data } if is_answer(id) => self.read_answer(&data),
            ConnectionEvent::Data { id, data } => {
                self.lookups.data(id, &data, &mut self.outputs);
            }
            ConnectionEvent::Closed { id } | ConnectionEvent::Offline { id } if is_answer(id) => {
                let end = self.remote().and_then(|remote| remote.stream.end());
                match end {
                    Some(piece) => self.piece(piece),
                    None => self.fail(self.was_connected()),
                }
            }
            ConnectionEvent::Closed { id } | ConnectionEvent::Offline { id } => {
                self.lookups.closed(id, &mut self.outputs);
            }
        }
    }

    fn remote_mut(&mut self) -> Option<&mut Remote> {
        self.turn.as_mut()?.remote.as_mut()
    }

    /// The question leaves only over an open connection.
    fn was_connected(&self) -> bool {
        self.remote()
            .is_some_and(|remote| remote.question.is_empty())
    }

    fn send_question(&mut self) {
        let until = self.now + FIRST_WORD_LIMIT;
        let Some(remote) = self.remote_mut() else {
            return;
        };
        remote.until = until;
        let id = remote.id;
        for part in mem::take(&mut remote.question).chunks(MAX_TEXT) {
            let data = part.to_vec();
            self.outputs
                .push(Output::Network(ConnectionRequest::Send { id, data }));
        }
    }

    fn read_answer(&mut self, data: &[u8]) {
        let Some(remote) = self.remote_mut() else {
            return;
        };
        let id = remote.id;
        let Ok(content) = remote.response.add(data) else {
            return self.fail(true);
        };
        self.read_content(&content);
        let is_over = |remote: &Remote| remote.id == id && remote.response.is_over();
        if self.remote().is_some_and(is_over) {
            self.answer_is_over();
        }
    }

    fn answer_is_over(&mut self) {
        match self.remote().and_then(|remote| remote.stream.end()) {
            Some(piece) => self.piece(piece),
            None => self.fail(true),
        }
    }

    fn read_content(&mut self, content: &[u8]) {
        let now = self.now;
        let Some(remote) = self.remote_mut() else {
            return;
        };
        // Also counts if the model only thinks so far.
        remote.until = match remote.began {
            Some(_) => now + NEXT_WORD_LIMIT,
            None => (now + FIRST_WORD_LIMIT).min(remote.asked + THINKING_LIMIT),
        };
        let id = remote.id;
        for piece in remote.stream.add(content) {
            self.piece(piece);
            // The next model may have its turn already.
            if self.remote().is_none_or(|remote| remote.id != id) {
                return;
            }
        }
    }

    fn piece(&mut self, piece: openai::Piece) {
        let now = self.now;
        match piece {
            openai::Piece::Text(text) => {
                if let Some(remote) = self.remote_mut() {
                    remote.began.get_or_insert(now);
                    remote.pieces += 1;
                    if remote.attempt.is_some() {
                        remote.view.push_str(&text);
                        if remote.view.len() > LONGEST_VIEW {
                            self.pass_on();
                        }
                        return;
                    }
                }
                if !self.write(&text) {
                    self.finish_remote(End::TooLong);
                }
            }
            openai::Piece::End(is_cut) => {
                let attempt = self.remote().map(|remote| &remote.attempt);
                if matches!(attempt, Some(Some(_))) {
                    self.finish_view(is_cut);
                } else if is_cut {
                    self.finish_remote(End::TooLong);
                } else {
                    self.finish_remote(End::Finished);
                }
            }
            openai::Piece::Failed => self.fail(true),
        }
    }

    /// A model that made a mistake gets one chance to correct it.
    fn finish_view(&mut self, is_cut: bool) {
        let Some(turn) = &self.turn else {
            return;
        };
        let Some(remote) = &turn.remote else {
            return;
        };
        let view = remote.view.clone();
        let result = match turn.offers_for(&remote.model.name, false) {
            Some(offers) => offers.check(&view),
            None => evolos_views::check(&view).map(|_| ()),
        };
        let Err(refused) = result else {
            self.write(&view);
            return self.finish_remote(End::Finished);
        };
        match &remote.attempt {
            Some(Attempt {
                has_schema,
                refused: None,
            }) if !is_cut => {
                let attempt = Attempt {
                    has_schema: *has_schema,
                    refused: Some((view, refused.model)),
                };
                self.ask_again(attempt);
            }
            _ => self.pass_on(),
        }
    }

    fn ask_again(&mut self, attempt: Attempt) {
        if let Some(Remote { id, model, .. }) = self.remote() {
            let (id, model) = (*id, model.clone());
            self.disconnect(id, model.server);
            self.ask_remote(model, Some(attempt));
        }
    }

    /// The next model answers, although nothing is wrong with the connection.
    fn pass_on(&mut self) {
        if let Some(Remote { id, model, .. }) = self.remote() {
            self.disconnect(*id, model.server);
            self.ask_next();
        }
    }

    /// Returns whether everything fitted into the answer.
    fn write(&mut self, text: &str) -> bool {
        let Some(answer) = self.messages.last_mut() else {
            return false;
        };
        let room = LONGEST_ANSWER.saturating_sub(answer.text.len());
        let fitting = &text[..text.floor_char_boundary(room)];
        answer.text.push_str(fitting);
        if !fitting.is_empty() {
            for part in parts(fitting) {
                self.tell(ModelEvent::Text {
                    chat: self.chat,
                    text: part.to_string(),
                });
            }
        }
        fitting.len() == text.len()
    }

    fn finish_remote(&mut self, end: End) {
        let now = self.now;
        let Some(remote) = self.remote() else {
            return;
        };
        let began = remote.began.unwrap_or(now);
        let speed = Speed {
            tokens: remote.pieces,
            milliseconds: (now - began).as_millis() as u32,
        };
        self.disconnect(remote.id, remote.model.server);
        self.finish(end, speed);
    }

    /// The next model answers, unless a part of the answer is already there.
    fn fail(&mut self, only_this_model: bool) {
        let Some(remote) = self.remote_mut() else {
            return;
        };
        let has_begun = remote.began.is_some();
        if only_this_model
            && !has_begun
            && let Some(attempt) = remote.attempt.take_if(|attempt| attempt.has_schema)
        {
            // Maybe the server only does not know schemas.
            return self.ask_again(Attempt {
                has_schema: false,
                ..attempt
            });
        }
        let has_told = has_begun && remote.attempt.is_none();
        let id = remote.id;
        let RemoteModel { server, name } = remote.model.clone();
        self.pauses.push(Pause {
            server,
            name: only_this_model.then_some(name),
            until: self.now + PAUSE,
        });
        if has_told {
            self.finish_remote(End::Interrupted);
        } else {
            self.disconnect(id, server);
            self.ask_next();
        }
    }
}

/// Forgets the oldest questions with their answers and returns how many
/// messages that were.
fn shorten(messages: &mut Vec<Message>) -> usize {
    let mut length: usize = messages.iter().map(|message| message.text.len()).sum();
    let mut forgotten = 0;
    while messages.len() - forgotten > 2
        && (messages.len() - forgotten > MOST_MESSAGES || length > LONGEST_CONVERSATION)
    {
        for message in &messages[forgotten..forgotten + 2] {
            length -= message.text.len();
        }
        forgotten += 2;
    }
    messages.drain(..forgotten);
    forgotten
}

/// The question with as much of the conversation as fits.
fn question(
    model: &str,
    facts: &str,
    messages: &[Message],
    view: Option<&Attempt>,
    offers: Option<&Offers>,
) -> String {
    let (before, now) = messages.split_at(messages.len() - 2);
    let question = format!("{facts}{}", now[0].text);
    let mut said = Vec::from([("user", question.as_str())]);
    let mut room = LONGEST_CONTEXT;
    for pair in before.rchunks_exact(2) {
        let [question, answer] = pair else {
            break;
        };
        let answer = answer.for_models();
        let length = question.text.len() + answer.len();
        if length > room {
            break;
        }
        // Some models insist on turns.
        if !question.text.is_empty() && !answer.is_empty() {
            room -= length;
            said.push(("assistant", answer));
            said.push(("user", &question.text));
        }
    }
    let Some(view) = view else {
        let about = about();
        said.push(("system", &about));
        said.reverse();
        return openai::question(model, &said, None);
    };
    let choose = offers.map(Offers::question);
    said.push(("system", choose.as_deref().unwrap_or(INSTRUCTIONS)));
    said.reverse();
    let correction;
    if let Some((answer, refused)) = &view.refused {
        correction =
            format!("This is wrong: {refused}\nCorrect it and write the whole JSON again.");
        said.push(("assistant", answer));
        said.push(("user", &correction));
    }
    let schema = || offers.map_or_else(evolos_views::schema, Offers::schema);
    let schema = view.has_schema.then(schema);
    openai::question(model, &said, schema.as_deref())
}
