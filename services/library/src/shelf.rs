//! Loads one model at a time from the internet onto the stick, and knows the
//! state of every model.

use alloc::{
    collections::{BTreeMap, VecDeque},
    string::{String, ToString},
    vec::Vec,
};
use core::time::Duration;
use evolos_protocol::{
    FetchEvent, FetchProblem, FetchRequest, LibraryEvent, LibraryProblem, LibraryRequest,
    MAX_OFFERS, MAX_TEXT, ModelFilesEvent, ModelFilesRequest, ModelOffer, ModelState, RunningModel,
    StartProblem, StickModel, is_offer_id,
};
use sha2::{Digest, Sha256};

use crate::list::{MAX_LIST, Model, SOURCE, built_in, parse};

/// The newest list.
pub const LIST: &str =
    "https://raw.githubusercontent.com/Rothy/EvolOS/main/services/library/models.json";
/// So many tries without a single byte. What has begun goes on until the user
/// ends it, because it can be gigabytes.
const TRIES: u32 = 4;
/// Doubles with each failure.
const PAUSE: Duration = Duration::from_secs(5);
const LONGEST_PAUSE: Duration = Duration::from_secs(60);
/// With so many new bytes, the tries begin again.
const PROGRESS: u32 = 1 << 20;
const RUNS_OLD: &str = "There is a newer file of this model. To load it, use another model \
    first and restart, because this file is in use.";

pub enum Input {
    ChatConnected,
    Chat(LibraryRequest),
    FetcherConnected,
    Fetcher(FetchEvent),
    FetcherLost,
    StorageConnected,
    Storage(ModelFilesEvent),
    StorageLost,
    /// Only the time has passed.
    Nothing,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Output {
    Chat(LibraryEvent),
    Fetcher(FetchRequest),
    Storage(ModelFilesRequest),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Stage {
    /// The storage makes room.
    Room,
    Fetch {
        id: u32,
    },
    /// Goes on with the rest of the file then.
    Pause {
        until: Duration,
    },
    ReadBack,
    Keep,
    /// The storage forgets the file.
    Drop,
}

struct Job {
    model: Model,
    bytes: u32,
    stage: Stage,
    sum: Sha256,
    /// So many bytes were added to the sum.
    done: u32,
    /// So many are on the stick.
    written: u32,
    failures: u32,
    /// Where the last try began.
    begin: u32,
    /// Since the last failure, no server had the file.
    is_waiting: bool,
}

/// The newest list is on its way.
struct Refresh {
    id: u32,
    list: Vec<u8>,
}

pub struct Library {
    models: Vec<Model>,
    /// The model that comes with EvolOS, whatever a newer list says. A small
    /// stick can be without it.
    included: Model,
    is_new: bool,
    refresh: Option<Refresh>,
    job: Option<Job>,
    has_storage: bool,
    has_fetcher: bool,
    /// Complete files. `None` until the storage has looked.
    files: Option<Vec<StickModel>>,
    room: Option<u64>,
    /// Empty for the included one.
    choice: Option<String>,
    running: Option<RunningModel>,
    /// Why the last try did not work.
    failures: BTreeMap<String, LibraryProblem>,
    /// Goes away when the storage has time.
    unwanted: VecDeque<String>,
    /// What the chat heard last. Nothing if it waits for an answer.
    told: BTreeMap<String, Option<ModelState>>,
    last_id: u32,
    outputs: Vec<Output>,
}

impl Default for Library {
    fn default() -> Self {
        let models = built_in();
        let included = models.iter().find(|model| model.is_included);
        let included = included.expect("a test finds it").clone();
        Library {
            included,
            models,
            is_new: false,
            refresh: None,
            job: None,
            has_storage: false,
            has_fetcher: false,
            files: None,
            room: None,
            choice: None,
            running: None,
            failures: BTreeMap::new(),
            unwanted: VecDeque::new(),
            told: BTreeMap::new(),
            last_id: 0,
            outputs: Vec::new(),
        }
    }
}

impl Library {
    pub fn handle(&mut self, input: Input, now: Duration) -> Vec<Output> {
        let stage = self.stage();
        let is_part = matches!(
            input,
            Input::Fetcher(FetchEvent::Data { .. }) | Input::Storage(ModelFilesEvent::Data(_))
        );
        match input {
            Input::ChatConnected => self.tell_all(),
            Input::Chat(request) => self.request(request),
            Input::FetcherConnected => self.has_fetcher = true,
            Input::Fetcher(event) => self.fetched(event, now),
            Input::FetcherLost => {
                self.has_fetcher = false;
                self.end_refresh(None);
                self.try_later(FetchProblem::Unreachable, now);
            }
            Input::StorageConnected => {
                self.lose_storage();
                self.has_storage = true;
            }
            Input::Storage(event) => self.stored(event, now),
            Input::StorageLost => self.lose_storage(),
            Input::Nothing => {}
        }
        if let Some(Stage::Pause { until }) = self.stage()
            && until <= now
        {
            self.fetch(now);
        }
        if self.job.is_none()
            && let Some(id) = self.unwanted.pop_front()
        {
            self.store(ModelFilesRequest::Remove { id });
        }
        // There are millions of parts, and they change nothing for the user.
        if !is_part || self.stage() != stage {
            self.tell_changes();
        }
        core::mem::take(&mut self.outputs)
    }

    /// When to call [`Library::handle`] without an input.
    pub fn deadline(&self) -> Option<Duration> {
        match self.stage() {
            Some(Stage::Pause { until }) => Some(until),
            _ => None,
        }
    }

    fn stage(&self) -> Option<Stage> {
        self.job.as_ref().map(|job| job.stage)
    }

    fn tell(&mut self, event: LibraryEvent) {
        self.outputs.push(Output::Chat(event));
    }

    fn store(&mut self, request: ModelFilesRequest) {
        self.outputs.push(Output::Storage(request));
    }

    fn request(&mut self, request: LibraryRequest) {
        match request {
            LibraryRequest::Refresh => self.refresh(),
            LibraryRequest::Get { id } => {
                self.answer(&id);
                self.get(&id);
            }
            LibraryRequest::Stop => self.stop(None),
            LibraryRequest::Use { id } => {
                self.answer(&id);
                if self.is_there(&id) {
                    let is_included = self.is_included(&id);
                    let id = if is_included { String::new() } else { id };
                    self.store(ModelFilesRequest::Use { id });
                }
            }
            LibraryRequest::Remove { id } => {
                self.answer(&id);
                let is_running = self.running_id() == Some(&*id);
                if self.file(&id).is_some() && !is_running && !self.unwanted.contains(&id) {
                    self.unwanted.push_back(id);
                }
            }
        }
    }

    /// The state is told in any case.
    fn answer(&mut self, id: &str) {
        if let Some(state) = self.told.get_mut(id) {
            *state = None;
        }
    }

    fn refresh(&mut self) {
        // One file at a time.
        let is_busy = matches!(
            self.stage(),
            Some(Stage::Fetch { .. } | Stage::Pause { .. })
        );
        if self.refresh.is_some() {
            return;
        }
        if is_busy || !self.has_fetcher {
            self.tell_all();
            return;
        }
        let id = self.next_id();
        self.refresh = Some(Refresh {
            id,
            list: Vec::new(),
        });
        let address = LIST.to_string();
        self.outputs
            .push(Output::Fetcher(FetchRequest::Get { id, address }));
    }

    /// Without a new list, the one before stays.
    fn end_refresh(&mut self, models: Option<Vec<Model>>) {
        if self.refresh.take().is_some() {
            self.is_new = models.is_some();
            self.models = models.unwrap_or(core::mem::take(&mut self.models));
            self.tell_all();
        }
    }

    fn next_id(&mut self) -> u32 {
        self.last_id = self.last_id.wrapping_add(1);
        self.last_id
    }

    fn get(&mut self, id: &str) {
        let model = self.models.iter().find(|model| model.id == id);
        let is_old = self.old_file(id).is_some() && self.running_id() != Some(id);
        let is_wanted = self.job.is_none() && (is_old || !self.is_there(id));
        let Some(model) = model.filter(|_| is_wanted) else {
            return;
        };
        let Ok(bytes) = model.bytes.try_into() else {
            return;
        };
        let job = Job {
            model: model.clone(),
            bytes,
            stage: Stage::Room,
            sum: Sha256::new(),
            done: 0,
            written: 0,
            failures: 0,
            begin: 0,
            is_waiting: false,
        };
        if !self.has_storage {
            self.failures.insert(id.into(), LibraryProblem::Stick);
            return;
        }
        self.failures.remove(id);
        self.unwanted.retain(|unwanted| unwanted != id);
        if is_old {
            self.store(ModelFilesRequest::Remove { id: id.into() });
        }
        self.store(ModelFilesRequest::Create {
            id: id.into(),
            bytes,
            memory_mib: job.model.memory_mib,
        });
        self.job = Some(job);
    }

    /// Loads the rest of the file.
    fn fetch(&mut self, now: Duration) {
        self.end_refresh(None);
        let id = self.next_id();
        let Some(job) = &mut self.job else {
            return;
        };
        job.stage = Stage::Fetch { id };
        job.begin = job.done;
        let address = job.model.address.clone();
        let request = match job.done {
            0 => FetchRequest::Get { id, address },
            start => FetchRequest::GetRest {
                id,
                address,
                start: start.into(),
            },
        };
        if self.has_fetcher {
            self.outputs.push(Output::Fetcher(request));
        } else {
            self.try_later(FetchProblem::Unreachable, now);
        }
    }

    fn try_later(&mut self, problem: FetchProblem, now: Duration) {
        let Some(job) = &mut self.job else {
            return;
        };
        if !matches!(job.stage, Stage::Fetch { .. }) {
            return;
        }
        if job.done - job.begin >= PROGRESS {
            job.failures = 0;
        }
        let mut pause = PAUSE;
        // Without an address, nobody was asked.
        if problem != FetchProblem::Offline {
            pause = LONGEST_PAUSE.min(PAUSE * (1 << job.failures.min(4)));
            job.failures += 1;
        }
        let is_gone = matches!(problem, FetchProblem::Refused(404 | 410));
        if is_gone || job.done == 0 && (job.failures >= TRIES || !can_pass(problem)) {
            return self.stop(Some(match problem {
                _ if is_gone => LibraryProblem::Gone,
                FetchProblem::Date => LibraryProblem::Clock,
                _ => LibraryProblem::Unreachable,
            }));
        }
        job.is_waiting = true;
        job.stage = Stage::Pause { until: now + pause };
    }

    /// Forgets the file, and says why if the user did not want it.
    fn stop(&mut self, problem: Option<LibraryProblem>) {
        let Some(job) = &mut self.job else {
            return;
        };
        if job.stage == Stage::Drop {
            return;
        }
        let is_loading = matches!(job.stage, Stage::Fetch { .. });
        job.stage = Stage::Drop;
        if let Some(problem) = problem {
            self.failures.insert(job.model.id.clone(), problem);
        }
        if is_loading {
            self.outputs.push(Output::Fetcher(FetchRequest::Stop));
        }
        self.store(ModelFilesRequest::Drop);
    }

    fn fetched(&mut self, event: FetchEvent, now: Duration) {
        let (FetchEvent::Found { id: from, .. }
        | FetchEvent::Data { id: from, .. }
        | FetchEvent::Done { id: from }
        | FetchEvent::Failed { id: from, .. }) = event;
        if self.refresh.as_ref().is_some_and(|it| it.id == from) {
            return self.list_fetched(event);
        }
        let Some(job) = &mut self.job else {
            return;
        };
        if job.stage != (Stage::Fetch { id: from }) {
            return;
        }
        let left = job.bytes - job.done;
        match event {
            FetchEvent::Found { size, .. } if size == u64::from(left) => job.is_waiting = false,
            FetchEvent::Data { data, .. } if data.len() <= left as usize => {
                job.sum.update(&data);
                job.done += data.len() as u32;
                for part in data.chunks(MAX_TEXT) {
                    self.store(ModelFilesRequest::Write(part.into()));
                }
            }
            FetchEvent::Done { .. } if left == 0 => {
                if job.sum.finalize_reset()[..] == job.model.sha256 {
                    job.stage = Stage::ReadBack;
                    job.done = 0;
                    self.store(ModelFilesRequest::ReadBack);
                } else {
                    self.stop(Some(LibraryProblem::WrongFile));
                }
            }
            FetchEvent::Found { .. } | FetchEvent::Data { .. } => {
                self.stop(Some(LibraryProblem::WrongFile));
            }
            FetchEvent::Done { .. } => self.try_later(FetchProblem::Broken, now),
            FetchEvent::Failed { problem, .. } => self.try_later(problem, now),
        }
    }

    fn list_fetched(&mut self, event: FetchEvent) {
        let Some(refresh) = &mut self.refresh else {
            return;
        };
        match event {
            FetchEvent::Found { size, .. } if size <= MAX_LIST as u64 => {}
            FetchEvent::Data { data, .. } if refresh.list.len() + data.len() <= MAX_LIST => {
                refresh.list.extend(data);
            }
            FetchEvent::Done { .. } => {
                let models = parse(&refresh.list).ok();
                self.end_refresh(models);
            }
            FetchEvent::Failed { .. } => self.end_refresh(None),
            FetchEvent::Found { .. } | FetchEvent::Data { .. } => {
                self.outputs.push(Output::Fetcher(FetchRequest::Stop));
                self.end_refresh(None);
            }
        }
    }

    fn stored(&mut self, event: ModelFilesEvent, now: Duration) {
        let stage = self.stage();
        match event {
            ModelFilesEvent::Files(mut files) => {
                files.retain(|file| is_offer_id(&file.id));
                self.files = Some(files);
            }
            ModelFilesEvent::Room(room) => {
                if self.room.replace(room) != Some(room) {
                    self.tell(LibraryEvent::Room(room));
                }
            }
            ModelFilesEvent::Chosen(id) => self.choice = Some(id),
            ModelFilesEvent::Running(model) => {
                let had_included = self.has_included();
                self.running = Some(model);
                if self.has_included() != had_included {
                    self.tell_all();
                }
            }
            ModelFilesEvent::Ready if stage == Some(Stage::Room) => self.fetch(now),
            ModelFilesEvent::Written(bytes) => {
                if let Some(job) = &mut self.job {
                    job.written = bytes.min(job.bytes);
                }
            }
            ModelFilesEvent::Data(data) if stage == Some(Stage::ReadBack) => self.read(&data),
            ModelFilesEvent::Kept => {
                // The new list of files follows a little later.
                if let Some(job) = self.job.take_if(|job| job.stage == Stage::Keep) {
                    self.files.get_or_insert_default().push(StickModel {
                        id: job.model.id,
                        bytes: job.bytes,
                        memory_mib: job.model.memory_mib,
                    });
                }
            }
            ModelFilesEvent::Dropped => {
                self.job.take_if(|job| job.stage == Stage::Drop);
            }
            ModelFilesEvent::Failed { id, no_room } => self.not_stored(id, no_room),
            ModelFilesEvent::Ready | ModelFilesEvent::Data(_) => {}
        }
    }

    /// Compares what is on the stick with the list.
    fn read(&mut self, data: &[u8]) {
        let Some(job) = &mut self.job else {
            return;
        };
        job.sum.update(data);
        job.done = job.done.saturating_add(data.len() as u32);
        if job.done < job.bytes {
            return;
        }
        if job.done == job.bytes && job.sum.finalize_reset()[..] == job.model.sha256 {
            job.stage = Stage::Keep;
            self.store(ModelFilesRequest::Keep);
        } else {
            self.stop(Some(LibraryProblem::Stick));
        }
    }

    fn not_stored(&mut self, id: String, no_room: bool) {
        let problem = match no_room {
            true => LibraryProblem::NoRoom,
            false => LibraryProblem::Stick,
        };
        let job = self
            .job
            .take_if(|job| job.model.id == id && job.stage != Stage::Drop);
        if let Some(job) = job {
            if matches!(job.stage, Stage::Fetch { .. }) {
                self.outputs.push(Output::Fetcher(FetchRequest::Stop));
            }
            self.failures.insert(id, problem);
            return;
        }
        if self.stage() == Some(Stage::Drop) {
            return;
        }
        // The model stays what it was, but the user should hear of it.
        if let Some(id) = self.whole(&id).map(String::from) {
            let state = ModelState::Failed(problem);
            self.tell(LibraryEvent::State { id, state });
        }
    }

    fn lose_storage(&mut self) {
        if let Some(job) = self.job.take() {
            if matches!(job.stage, Stage::Fetch { .. }) {
                self.outputs.push(Output::Fetcher(FetchRequest::Stop));
            }
            if job.stage != Stage::Drop {
                self.failures.insert(job.model.id, LibraryProblem::Stick);
            }
        }
        self.has_storage = false;
        self.unwanted.clear();
        self.files = None;
        self.choice = None;
        if self.room.take().is_some() {
            self.tell(LibraryEvent::Room(0));
        }
    }

    fn file(&self, id: &str) -> Option<&StickModel> {
        self.files.iter().flatten().find(|file| file.id == id)
    }

    /// Its file, if the list names one of another size.
    fn old_file(&self, id: &str) -> Option<&StickModel> {
        let model = self.models.iter().find(|model| model.id == id)?;
        let file = self.file(id).filter(|_| !self.is_included(id));
        file.filter(|file| u64::from(file.bytes) != model.bytes)
    }

    fn is_there(&self, id: &str) -> bool {
        self.is_included(id) || self.file(id).is_some()
    }

    fn is_included(&self, id: &str) -> bool {
        id == self.included.id && self.has_included()
    }

    fn has_included(&self) -> bool {
        self.running.as_ref().is_none_or(|it| it.has_included)
    }

    fn running_id(&self) -> Option<&str> {
        self.whole(self.running.as_ref()?.id.as_deref()?)
    }

    /// The storage does not know the name of the included model.
    fn whole<'a>(&'a self, id: &'a str) -> Option<&'a str> {
        match id {
            "" => self.has_included().then_some(&*self.included.id),
            id => Some(id),
        }
    }

    fn state(&self, id: &str) -> ModelState {
        if let Some(job) = &self.job
            && job.model.id == id
            && job.stage != Stage::Drop
        {
            return match job.stage {
                Stage::ReadBack | Stage::Keep => ModelState::Checking,
                _ if job.is_waiting => ModelState::Waiting {
                    done: job.written.into(),
                },
                _ => ModelState::Loading {
                    done: job.written.into(),
                },
            };
        }
        if !self.is_there(id) {
            let failure = self.failures.get(id);
            return failure.map_or(ModelState::Offered, |problem| ModelState::Failed(*problem));
        }
        if self.running_id() == Some(id) {
            return ModelState::Running;
        }
        if self.choice.as_ref().and_then(|choice| self.whole(choice)) != Some(id) {
            return self
                .old_file(id)
                .map_or(ModelState::OnStick, |file| ModelState::Outdated {
                    bytes: file.bytes.into(),
                });
        }
        let problem = self.running.as_ref().and_then(|it| it.problem.as_ref());
        match problem.filter(|(chosen, _)| self.whole(chosen) == Some(id)) {
            Some((_, StartProblem::Memory)) => ModelState::Failed(LibraryProblem::Memory),
            Some(_) => ModelState::Failed(LibraryProblem::Damaged),
            None => ModelState::Next,
        }
    }

    /// The list, and what is on the stick without being in the list.
    fn offers(&self) -> Vec<ModelOffer> {
        let is_listed = |id: &str| self.models.iter().any(|model| model.id == id);
        let included = Some(&self.included)
            .filter(|model| self.is_included(&model.id) && !is_listed(&model.id));
        let mut offers: Vec<_> = included
            .map(|model| self.offer(model))
            .into_iter()
            .collect();
        for file in self.files.iter().flatten() {
            if !is_listed(&file.id) && !self.is_included(&file.id) {
                offers.push(ModelOffer {
                    id: file.id.clone(),
                    name: file.id.clone(),
                    about: "The list does not name this model any more.".into(),
                    license: "unknown".into(),
                    source: SOURCE.into(),
                    bytes: file.bytes.into(),
                    memory_mib: file.memory_mib,
                    state: self.state(&file.id),
                    is_included: false,
                });
            }
        }
        let (there, others): (Vec<_>, Vec<_>) = self
            .models
            .iter()
            .partition(|model| self.is_there(&model.id));
        let models = there.into_iter().chain(others);
        offers.extend(models.map(|model| self.offer(model)));
        offers.truncate(MAX_OFFERS);
        offers.sort_by_key(|offer| offer.bytes);
        offers
    }

    fn offer(&self, model: &Model) -> ModelOffer {
        let state = self.state(&model.id);
        let runs_old = state == ModelState::Running && self.old_file(&model.id).is_some();
        ModelOffer {
            id: model.id.clone(),
            name: model.name.clone(),
            about: if runs_old { RUNS_OLD } else { &model.about }.into(),
            license: model.license.clone(),
            source: SOURCE.into(),
            bytes: model.bytes,
            memory_mib: model.memory_mib,
            state,
            is_included: self.is_included(&model.id),
        }
    }

    fn tell_all(&mut self) {
        let offers = self.offers();
        self.told = offers
            .iter()
            .map(|it| (it.id.clone(), Some(it.state)))
            .collect();
        self.tell(LibraryEvent::List {
            count: offers.len() as u8,
            is_new: self.is_new,
        });
        for offer in offers {
            self.tell(LibraryEvent::Offer(offer));
        }
        self.tell(LibraryEvent::Room(self.room.unwrap_or(0)));
    }

    fn tell_changes(&mut self) {
        let offers = self.offers();
        let is_told = |offer: &ModelOffer| self.told.contains_key(&offer.id);
        if offers.len() != self.told.len() || !offers.iter().all(is_told) {
            return self.tell_all();
        }
        for ModelOffer { id, state, .. } in offers {
            if self.told.insert(id.clone(), Some(state)) != Some(Some(state)) {
                self.tell(LibraryEvent::State { id, state });
            }
        }
    }
}

/// Whether the same wish can work later.
fn can_pass(problem: FetchProblem) -> bool {
    match problem {
        FetchProblem::Unreachable | FetchProblem::Broken | FetchProblem::Offline => true,
        FetchProblem::Refused(status) => status == 429 || status >= 500,
        FetchProblem::Address
        | FetchProblem::Random
        | FetchProblem::Date
        | FetchProblem::Identity => false,
    }
}

#[cfg(test)]
mod chain;
#[cfg(test)]
mod tests;
