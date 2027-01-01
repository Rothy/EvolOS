#[cfg(test)]
pub mod tests;

use alloc::{string::String, vec::Vec};
use evolos_protocol::{
    Cloud, CloudEvent, CloudPlace, CloudRequest, DeviceWifiEvent, DeviceWifiRequest, FetchProblem,
    KeyFileEvent, KeyFileFault, KeyFileRequest, KeysEvent, KeysRequest, KeysState, ListProblem,
    MAX_KEY_FILE, ModelList, PostEvent, PostRequest, RemoteModel, Server, WifiKeysEvent,
    WifiKeysRequest, WifiLogin,
};
use zeroize::Zeroizing;

use crate::{
    entries::{Joins, Key, Network, Project, add, networks, usable},
    handing::Handing,
    kdbx::{Derived, Entry, Locked, Memory, Refusal, write::Random},
    list::{self, MAX_LIST},
    saving::Saving,
};

pub enum Input {
    ChatConnected,
    Chat(KeysRequest),
    StorageConnected,
    File(KeyFileEvent),
    PickerConnected,
    Picker(CloudRequest),
    PickerLost,
    FetcherConnected,
    Fetcher(PostEvent),
    FetcherLost,
    WifiConnected,
    Wifi(WifiKeysRequest),
    /// What the cell `devices` was given before does not count any more.
    DevicesConnected,
    Devices(DeviceWifiRequest),
}

#[derive(Debug, PartialEq, Eq)]
pub enum Output {
    Chat(KeysEvent),
    Picker(CloudEvent),
    Fetcher(PostRequest<CloudPlace>),
    Wifi(WifiKeysEvent),
    Storage(KeyFileRequest),
    Devices(DeviceWifiEvent),
}

/// What the fetcher works on. A question goes first.
enum Job {
    Question {
        /// The number the picker gave it.
        id: u32,
        cloud: Cloud,
    },
    /// The models of a project.
    List {
        project: usize,
        status: u16,
        data: Vec<u8>,
    },
}

pub struct Keys<M> {
    pub(crate) memory: M,
    pub(crate) random: Random,
    /// In seconds since 1970, if known.
    pub date: Option<u64>,
    has_fetcher: bool,
    pub(crate) state: KeysState,
    pub(crate) file: Vec<u8>,
    /// Opens the file again. There while it is open.
    pub(crate) derived: Option<Derived>,
    pub(crate) saving: Saving,
    /// What has come of a new file.
    parts: Vec<u8>,
    keys: Vec<Key>,
    projects: Vec<Project>,
    /// Those in the file that this PC joins.
    pub(crate) networks: Vec<Network>,
    /// Those in the file that only devices join.
    pub(crate) for_devices: Vec<Network>,
    pub(crate) handing: Handing,
    /// Lets this start back into its Wi-Fi without the file, after a restart from far
    /// away. The file counts more as soon as it is open.
    after_restart: Option<Network>,
    job: Option<Job>,
    /// For the fetcher, which wants each number only once.
    posts: u32,
    pub(crate) outputs: Vec<Output>,
}

impl<M: Memory> Keys<M> {
    pub fn new(memory: M, random: Random) -> Self {
        Keys {
            memory,
            random,
            date: None,
            has_fetcher: false,
            state: KeysState::Unknown,
            file: Vec::new(),
            derived: None,
            saving: Saving::default(),
            parts: Vec::new(),
            keys: Vec::new(),
            projects: Vec::new(),
            networks: Vec::new(),
            for_devices: Vec::new(),
            handing: Handing::default(),
            after_restart: None,
            job: None,
            posts: 0,
            outputs: Vec::new(),
        }
    }

    /// Opening the file takes some seconds.
    pub fn handle(&mut self, input: Input) -> Vec<Output> {
        match input {
            Input::ChatConnected => {
                self.tell_networks();
                self.tell_chat();
            }
            Input::Chat(KeysRequest::Open(passphrase)) => self.open(&Zeroizing::new(passphrase)),
            Input::Chat(KeysRequest::Look) => {
                for project in &mut self.projects {
                    project.list = ModelList::Looking;
                }
                self.tell_chat();
            }
            Input::Chat(KeysRequest::Create(passphrase)) => {
                self.create(&Zeroizing::new(passphrase));
            }
            Input::Chat(KeysRequest::LetDevices { id, name, password }) => {
                self.let_devices(id, name, password.map(Zeroizing::new));
            }
            Input::StorageConnected => {
                self.parts.clear();
                self.saving.storage_lost();
            }
            Input::File(event) => self.file(event),
            Input::PickerConnected => {
                self.stop_question();
                self.tell_picker();
            }
            Input::PickerLost => self.stop_question(),
            Input::Picker(request) => self.picker(request),
            Input::FetcherConnected => self.has_fetcher = true,
            Input::Fetcher(event) => self.fetcher(event),
            Input::FetcherLost => {
                self.has_fetcher = false;
                match self.job.take() {
                    Some(Job::Question { id, .. }) => self.fail(id, FetchProblem::Unreachable),
                    Some(Job::List { project, .. }) => {
                        self.listed(project, Err(ListProblem::Unreachable));
                    }
                    None => {}
                }
            }
            Input::WifiConnected => self.tell_wifi(),
            Input::Wifi(WifiKeysRequest::Keep { name, password }) => {
                self.keep(Network {
                    joins: Joins::Pc,
                    name,
                    password: Zeroizing::new(password),
                });
            }
            // It does not wait for a passphrase, because nobody is there.
            Input::Wifi(WifiKeysRequest::ForRestart(login)) => {
                let login = login.filter(WifiLogin::is_possible);
                let request = KeyFileRequest::ForRestart(login);
                self.outputs.push(Output::Storage(request));
            }
            Input::DevicesConnected => self.handing.forget_given(),
            Input::Devices(DeviceWifiRequest::Give { number, name }) => self.give(number, &name),
            Input::Devices(DeviceWifiRequest::Works { number }) => self.works(number),
            Input::Devices(DeviceWifiRequest::Fails { number }) => self.fails(number),
        }
        self.look();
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
                    if self.saving.is_done(&file) {
                        return self.saved();
                    }
                    // The stick was only away for a while.
                    if file == self.file && self.state != KeysState::Unknown {
                        self.save();
                        if self.saving.is_running() {
                            self.tell_chat();
                        }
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
            KeyFileEvent::Saved(true) => self.saved(),
            KeyFileEvent::Saved(false) => self.not_saved(),
            KeyFileEvent::AfterRestart(WifiLogin { name, password }) => {
                let password = Zeroizing::new(password);
                let joins = Joins::Pc;
                self.after_restart = Some(Network {
                    joins,
                    name,
                    password,
                });
                self.tell_wifi();
            }
        }
    }

    /// Forgets all keys.
    fn lock(&mut self, file: Vec<u8>, state: KeysState) {
        if let Some(Job::List { .. }) = self.job {
            self.stop();
        }
        self.file = file;
        self.derived = None;
        self.saving.locked();
        self.keys.clear();
        self.projects.clear();
        self.for_devices.clear();
        if !core::mem::take(&mut self.networks).is_empty() {
            self.tell_wifi();
        }
        self.state = state;
        self.tell_chat();
        self.tell_picker();
    }

    fn open(&mut self, passphrase: &str) {
        if self.state == KeysState::Locked {
            match self.entries(passphrase) {
                Ok(entries) => {
                    self.networks = networks(&entries, Joins::Pc);
                    self.for_devices = networks(&entries, Joins::Devices);
                    if !self.networks.is_empty() {
                        self.tell_wifi();
                    }
                    (self.keys, self.projects) = usable(entries);
                    self.state = KeysState::Open;
                    self.outputs.push(Output::Chat(KeysEvent::Proven));
                    self.tell_picker();
                    self.save();
                }
                Err(Refusal::WrongPassphrase) => {
                    self.outputs.push(Output::Chat(KeysEvent::WrongPassphrase));
                }
                Err(Refusal::Fault(fault)) => self.state = KeysState::Unusable(fault),
            }
        } else if self.state == KeysState::Open {
            // Somebody has to prove that they know it. Nothing else changes.
            let said = match self.entries(passphrase) {
                Ok(_) => KeysEvent::Proven,
                Err(_) => KeysEvent::WrongPassphrase,
            };
            self.outputs.push(Output::Chat(said));
        }
        self.tell_chat();
    }

    fn entries(&mut self, passphrase: &str) -> Result<Vec<Entry>, Refusal> {
        let locked = Locked::read(&self.file)?;
        let derived = locked.derive(passphrase, &mut self.memory)?;
        let entries = locked.open(&derived)?;
        self.derived = Some(derived);
        Ok(entries)
    }

    fn models(&self) -> Vec<RemoteModel> {
        self.keys.iter().map(|key| key.model.clone()).collect()
    }

    pub(crate) fn tell_chat(&mut self) {
        self.tell_new_networks();
        let keeping = Output::Chat(KeysEvent::Keeping(self.saving.told()));
        let models = Output::Chat(KeysEvent::Models(self.models()));
        let list = Output::Chat(KeysEvent::List(self.list()));
        let state = Output::Chat(KeysEvent::State(self.state));
        self.outputs.extend([keeping, models, list, state]);
    }

    /// Hears nothing of networks that only devices join.
    pub(crate) fn tell_wifi(&mut self) {
        self.outputs.push(Output::Wifi(WifiKeysEvent::Clear));
        let is_in_file = |name: &str| self.networks.iter().any(|one| one.name == name);
        let after_restart = self.after_restart.iter();
        let after_restart = after_restart.filter(|network| !is_in_file(&network.name));
        let networks = self.networks.iter().chain(after_restart).map(|network| {
            Output::Wifi(WifiKeysEvent::Network {
                name: network.name.clone(),
                password: network.password.as_str().into(),
            })
        });
        self.outputs.extend(networks);
    }

    /// Of all projects together.
    fn list(&self) -> ModelList {
        let lists = || self.projects.iter().map(|project| project.list);
        lists()
            .find(|list| *list == ModelList::Looking)
            .or_else(|| lists().find(|list| *list != ModelList::Ready))
            .or_else(|| lists().next())
            .unwrap_or_default()
    }

    /// Asks the next project, if the fetcher has nothing else to do.
    fn look(&mut self) {
        let is_waiting = |project: &Project| project.list == ModelList::Looking;
        let Some(place) = self.projects.iter().position(is_waiting) else {
            return;
        };
        if self.job.is_some() || !self.has_fetcher {
            return;
        }
        let project = &self.projects[place];
        let models = CloudPlace::Models {
            server: project.server.clone(),
            project: project.name.clone(),
        };
        self.post(models, project.key.as_str().into(), 0);
        self.job = Some(Job::List {
            project: place,
            status: 0,
            data: Vec::new(),
        });
    }

    /// What came of the question for the models of a project. Those from
    /// before stay if there is no answer.
    fn listed(&mut self, place: usize, answer: Result<Vec<(Cloud, String)>, ListProblem>) {
        self.projects[place].list = match answer {
            Ok(models) => {
                let before = self.models();
                self.keys.retain(|key| key.project != Some(place));
                let Project { server, key, .. } = &self.projects[place];
                for (cloud, name) in models {
                    add(&mut self.keys, cloud, &name, server, key, Some(place));
                }
                if self.models() != before {
                    self.tell_picker();
                }
                ModelList::Ready
            }
            Err(problem) => ModelList::Failed(problem),
        };
        self.tell_chat();
    }

    fn post(&mut self, place: CloudPlace, key: String, size: u32) {
        self.posts += 1;
        let id = self.posts;
        self.outputs.push(Output::Fetcher(PostRequest::Post {
            id,
            place,
            key,
            size,
        }));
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
                self.post(key.place.clone(), key.key.as_str().into(), size);
                self.job = Some(Job::Question { id, cloud });
            }
            CloudRequest::Data { id, data } => {
                if matches!(self.job, Some(Job::Question { id: of, .. }) if of == id) {
                    let id = self.posts;
                    let data = PostRequest::Data { id, data };
                    self.outputs.push(Output::Fetcher(data));
                }
            }
            CloudRequest::Stop => self.stop_question(),
        }
    }

    fn stop_question(&mut self) {
        if let Some(Job::Question { .. }) = self.job {
            self.stop();
        }
    }

    fn stop(&mut self) {
        if self.job.take().is_some() {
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
        if *id != self.posts {
            return;
        }
        let cloud = match &mut self.job {
            None => return,
            Some(Job::List { .. }) => return self.list_event(event),
            Some(Job::Question { id: of, cloud }) => {
                *id = *of;
                *cloud
            }
        };
        match event {
            PostEvent::Answer { status, .. } => {
                let answered = KeysEvent::Answered { cloud, status };
                self.outputs.push(Output::Chat(answered));
            }
            PostEvent::Data { .. } => {}
            PostEvent::Done { .. } | PostEvent::Failed { .. } => self.job = None,
        }
        self.outputs.push(Output::Picker(CloudEvent::Answer(event)));
    }

    fn list_event(&mut self, event: PostEvent) {
        let Some(Job::List {
            project,
            status,
            data,
        }) = &mut self.job
        else {
            return;
        };
        let answer = match event {
            PostEvent::Answer { status: new, .. } => {
                *status = new;
                return;
            }
            PostEvent::Data { data: more, .. } if data.len() + more.len() <= MAX_LIST => {
                data.extend(more);
                return;
            }
            PostEvent::Done { .. } => match *status {
                200 => list::models(data).ok_or(ListProblem::Unreachable),
                401 | 403 => Err(ListProblem::Refused),
                404 => Err(ListProblem::Missing),
                _ => Err(ListProblem::Unreachable),
            },
            PostEvent::Data { .. } | PostEvent::Failed { .. } => Err(ListProblem::Unreachable),
        };
        let project = *project;
        self.stop();
        self.listed(project, answer);
    }
}
