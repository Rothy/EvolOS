#[cfg(test)]
mod tests;

use alloc::{string::String, vec::Vec};
use evolos_protocol::{
    Cloud, CloudEvent, CloudPlace, CloudRequest, FetchProblem, KeyFileEvent, KeyFileFault,
    KeysEvent, KeysRequest, KeysState, MAX_CLOUD_MODELS, MAX_KEY_FILE, MAX_MODEL_NAME, MAX_TEXT,
    PostEvent, PostRequest, RemoteModel, Server,
};
use zeroize::Zeroizing;

use crate::kdbx::{Entry, Locked, Memory, Refusal};

pub enum Input {
    ChatConnected,
    Chat(KeysRequest),
    StorageConnected,
    File(KeyFileEvent),
    PickerConnected,
    Picker(CloudRequest),
    PickerLost,
    Fetcher(PostEvent),
    FetcherLost,
}

#[derive(Debug, PartialEq, Eq)]
pub enum Output {
    Chat(KeysEvent),
    Picker(CloudEvent),
    Fetcher(PostRequest<CloudPlace>),
}

struct Key {
    model: RemoteModel,
    place: CloudPlace,
    key: Zeroizing<String>,
}

/// One that the fetcher works on.
struct Question {
    /// The number the picker gave it.
    id: u32,
    cloud: Cloud,
}

pub struct Keys<M> {
    memory: M,
    has_fetcher: bool,
    state: KeysState,
    file: Vec<u8>,
    /// What has come of a new file.
    parts: Vec<u8>,
    keys: Vec<Key>,
    question: Option<Question>,
    /// For the fetcher, which wants each number only once.
    posts: u32,
    outputs: Vec<Output>,
}

impl<M: Memory> Keys<M> {
    pub fn new(memory: M) -> Self {
        Keys {
            memory,
            has_fetcher: false,
            state: KeysState::Unknown,
            file: Vec::new(),
            parts: Vec::new(),
            keys: Vec::new(),
            question: None,
            posts: 0,
            outputs: Vec::new(),
        }
    }

    pub fn fetcher_connected(&mut self) {
        self.has_fetcher = true;
    }

    /// Opening the file takes some seconds.
    pub fn handle(&mut self, input: Input) -> Vec<Output> {
        match input {
            Input::ChatConnected => self.tell_chat(),
            Input::Chat(KeysRequest::Open(passphrase)) => self.open(&Zeroizing::new(passphrase)),
            Input::StorageConnected => self.parts.clear(),
            Input::File(event) => self.file(event),
            Input::PickerConnected => {
                self.stop();
                self.tell_picker();
            }
            Input::PickerLost => self.stop(),
            Input::Picker(request) => self.picker(request),
            Input::Fetcher(event) => self.fetcher(event),
            Input::FetcherLost => {
                self.has_fetcher = false;
                if let Some(question) = self.question.take() {
                    self.fail(question.id, FetchProblem::Unreachable);
                }
            }
        }
        core::mem::take(&mut self.outputs)
    }

    fn file(&mut self, event: KeyFileEvent) {
        match event {
            KeyFileEvent::Content { data, last } => {
                if self.parts.len() + data.len() > MAX_KEY_FILE {
                    self.parts.clear();
                    return self.lock(Vec::new(), KeysState::Unusable(KeyFileFault::TooLarge));
                }
                self.parts.extend(data);
                if last {
                    let file = core::mem::take(&mut self.parts);
                    // The stick was only away for a while.
                    if file == self.file && self.state != KeysState::Unknown {
                        return;
                    }
                    let state = match Locked::read(&file) {
                        Ok(_) => KeysState::Locked,
                        Err(fault) => KeysState::Unusable(fault),
                    };
                    self.lock(file, state);
                }
            }
            KeyFileEvent::Missing => self.lock(Vec::new(), KeysState::NoFile),
            KeyFileEvent::TooLarge => {
                self.lock(Vec::new(), KeysState::Unusable(KeyFileFault::TooLarge));
            }
        }
    }

    /// Forgets all keys.
    fn lock(&mut self, file: Vec<u8>, state: KeysState) {
        self.file = file;
        self.keys.clear();
        self.state = state;
        self.tell_chat();
        self.tell_picker();
    }

    fn open(&mut self, passphrase: &str) {
        if self.state == KeysState::Locked {
            let locked = Locked::read(&self.file).map_err(Refusal::Fault);
            match locked.and_then(|file| file.open(passphrase, &mut self.memory)) {
                Ok(entries) => {
                    self.keys = usable(entries);
                    self.state = KeysState::Open;
                    self.tell_picker();
                }
                Err(Refusal::WrongPassphrase) => {
                    self.outputs.push(Output::Chat(KeysEvent::WrongPassphrase));
                }
                Err(Refusal::Fault(fault)) => self.state = KeysState::Unusable(fault),
            }
        }
        self.tell_chat();
    }

    fn models(&self) -> Vec<RemoteModel> {
        self.keys.iter().map(|key| key.model.clone()).collect()
    }

    fn tell_chat(&mut self) {
        let models = Output::Chat(KeysEvent::Models(self.models()));
        let state = Output::Chat(KeysEvent::State(self.state));
        self.outputs.extend([models, state]);
    }

    fn tell_picker(&mut self) {
        let models = CloudEvent::Models(self.models());
        self.outputs.push(Output::Picker(models));
    }

    fn picker(&mut self, request: CloudRequest) {
        match request {
            CloudRequest::Ask { id, model, size } => {
                self.stop();
                let Some(key) = self.keys.iter().find(|key| key.model == model) else {
                    return self.fail(id, FetchProblem::Address);
                };
                let Server::Cloud(cloud) = model.server else {
                    return self.fail(id, FetchProblem::Address);
                };
                if !self.has_fetcher {
                    return self.fail(id, FetchProblem::Unreachable);
                }
                self.posts += 1;
                let post = PostRequest::Post {
                    id: self.posts,
                    place: key.place.clone(),
                    key: key.key.as_str().into(),
                    size,
                };
                self.outputs.push(Output::Fetcher(post));
                self.question = Some(Question { id, cloud });
            }
            CloudRequest::Data { id, data } => {
                if self.question.as_ref().is_some_and(|it| it.id == id) {
                    let id = self.posts;
                    let data = PostRequest::Data { id, data };
                    self.outputs.push(Output::Fetcher(data));
                }
            }
            CloudRequest::Stop => self.stop(),
        }
    }

    fn stop(&mut self) {
        if self.question.take().is_some() {
            self.outputs.push(Output::Fetcher(PostRequest::Stop));
        }
    }

    fn fail(&mut self, id: u32, problem: FetchProblem) {
        let event = PostEvent::Failed { id, problem };
        self.outputs.push(Output::Picker(CloudEvent::Answer(event)));
    }

    fn fetcher(&mut self, mut event: PostEvent) {
        let (PostEvent::Answer { id, .. }
        | PostEvent::Data { id, .. }
        | PostEvent::Done { id }
        | PostEvent::Failed { id, .. }) = &mut event;
        let Some(question) = self.question.as_ref().filter(|_| *id == self.posts) else {
            return;
        };
        *id = question.id;
        match event {
            PostEvent::Answer { status, .. } => {
                let cloud = question.cloud;
                let answered = KeysEvent::Answered { cloud, status };
                self.outputs.push(Output::Chat(answered));
            }
            PostEvent::Data { .. } => {}
            PostEvent::Done { .. } | PostEvent::Failed { .. } => self.question = None,
        }
        self.outputs.push(Output::Picker(CloudEvent::Answer(event)));
    }
}

/// The address says whose key it is, and the user name says for which models.
fn usable(entries: Vec<Entry>) -> Vec<Key> {
    let mut keys: Vec<Key> = Vec::new();
    for entry in entries {
        let Some((cloud, place)) = place(&entry.url) else {
            continue;
        };
        let key = Zeroizing::new(String::from(entry.password.trim()));
        if !is_visible(&key, MAX_TEXT) {
            continue;
        }
        let names = entry.user.split([',', ' ']);
        for name in names.filter(|name| is_visible(name, MAX_MODEL_NAME)) {
            let model = RemoteModel {
                server: Server::Cloud(cloud),
                name: name.into(),
            };
            let is_new = keys.iter().all(|key| key.model != model);
            if is_new && keys.len() < MAX_CLOUD_MODELS {
                keys.push(Key {
                    model,
                    place: place.clone(),
                    key: key.clone(),
                });
            }
        }
    }
    keys
}

fn is_visible(text: &str, most: usize) -> bool {
    (1..=most).contains(&text.len()) && text.bytes().all(|byte| byte.is_ascii_graphic())
}

/// Everything behind the server is the same for everybody.
fn place(url: &str) -> Option<(Cloud, CloudPlace)> {
    let url = url.trim().to_ascii_lowercase();
    let address = url.strip_prefix("https://").unwrap_or(&url);
    let server = address.split(['/', '?', '#']).next()?;
    let place = if Cloud::Mistral.has_server(server) {
        (Cloud::Mistral, CloudPlace::Mistral)
    } else if Cloud::Foundry.has_server(server) {
        let server = server.into();
        (Cloud::Foundry, CloudPlace::Foundry { server })
    } else {
        return None;
    };
    Some(place)
}
