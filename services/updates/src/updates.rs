//! Looks for a new version and loads its files, one piece after the other. The
//! manager says which files, and it alone decides whether they are good.

use alloc::{format, string::String, vec::Vec};
use core::time::Duration;
use evolos_protocol::{
    FetchEvent, FetchProblem, FetchRequest, NewVersion, PIECE, RunningVersion, UpdateAnswer,
    UpdateMode, UpdateOrder, UpdateProblem, UpdateRequest, UpdateState,
};
use evolos_release::{LIST_FILE, MAX_LIST};

mod driver;

use driver::{Load, Wanted};

const RELEASES: &str = "https://github.com/Rothy/EvolOS/releases";
/// A build for our own test PCs follows this release, where all files of the newest
/// test version are. Builds for people have none, see docs/adr/0078-test-channel.md.
const CHANNEL: Option<&str> = option_env!("EVOLOS_TEST_CHANNEL");
/// The PC has enough to do right after the start.
const FIRST_LOOK: Duration = Duration::from_secs(60);
const DAY: Duration = Duration::from_secs(24 * 60 * 60);
/// After nobody could be reached.
const LOOK_AGAIN: Duration = Duration::from_secs(60 * 60);
/// So many in a row without a new piece.
const TRIES: u32 = 8;
/// Doubles with each failure.
const PAUSE: Duration = Duration::from_secs(5);
const LONGEST_PAUSE: Duration = Duration::from_secs(60);

fn list_address(channel: Option<&str>) -> String {
    match channel {
        Some(channel) => format!("{RELEASES}/download/{channel}/{LIST_FILE}"),
        None => format!("{RELEASES}/latest/download/{LIST_FILE}"),
    }
}

fn file_address(channel: Option<&str>, version: &str, name: &str) -> String {
    match channel {
        Some(channel) => format!("{RELEASES}/download/{channel}/{name}"),
        None => format!("{RELEASES}/download/v{version}/{name}"),
    }
}

pub enum Input {
    ChatConnected,
    Chat(UpdateRequest),
    FetcherConnected,
    Fetcher(FetchEvent),
    FetcherLost,
    Manager(UpdateOrder),
    /// Only the time has passed.
    Nothing,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Output {
    Chat(UpdateState),
    Fetcher(FetchRequest),
    /// Goes into the memory that the manager reads.
    Put {
        start: usize,
        data: Vec<u8>,
    },
    Manager(UpdateAnswer),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Stage {
    Fetch {
        id: u32,
    },
    /// Goes on with the rest of the file then.
    Pause {
        until: Duration,
    },
    /// The manager reads the memory.
    Full,
}

struct File {
    address: String,
    bytes: usize,
    /// So many are in the memory or were there.
    done: usize,
    /// So many are in the memory now.
    filled: usize,
    /// Did not fit into the memory any more.
    rest: Vec<u8>,
    stage: Stage,
    /// The way to the server broke while the memory was full.
    is_cut_off: bool,
    failures: u32,
}

enum Job {
    /// The list, until it is complete.
    List {
        id: u32,
        bytes: usize,
    },
    /// The manager looks at it.
    Check,
    /// The manager decides what comes next.
    Install,
    File(File),
    Driver(Load),
}

#[derive(Default)]
pub struct Updates {
    /// Nothing happens before somebody said what they want.
    mode: Option<UpdateMode>,
    running: Option<RunningVersion>,
    state: UpdateState,
    told: Option<UpdateState>,
    /// The last one that was checked.
    new: Option<NewVersion>,
    /// Bytes of its files that the manager has.
    loaded: u64,
    job: Option<Job>,
    /// For a driver, as soon as nothing else is loaded.
    wanted: Option<Wanted>,
    /// A person waits for the answer.
    is_by_hand: bool,
    has_fetcher: bool,
    next_look: Option<Duration>,
    last_id: u32,
    outputs: Vec<Output>,
}

impl Updates {
    pub fn handle(&mut self, input: Input, now: Duration) -> Vec<Output> {
        match input {
            Input::ChatConnected => self.told = None,
            Input::Chat(request) => self.request(request, now),
            Input::FetcherConnected => self.has_fetcher = true,
            Input::Fetcher(event) => self.fetched(event, now),
            Input::FetcherLost => {
                self.has_fetcher = false;
                self.not_fetched(FetchProblem::Unreachable, now);
            }
            Input::Manager(order) => self.ordered(order, now),
            Input::Nothing => {}
        }
        if let Some(Job::File(File { stage, .. })) = &self.job
            && let Stage::Pause { until } = *stage
            && until <= now
        {
            self.fetch(now);
        }
        self.begin_with_driver();
        if self.next_look.is_some_and(|look| look <= now) {
            self.next_look = Some(now + LOOK_AGAIN);
            self.look(false, now);
        }
        if self.running.is_some() && self.told.as_ref() != Some(&self.state) {
            self.told = Some(self.state.clone());
            self.outputs.push(Output::Chat(self.state.clone()));
        }
        core::mem::take(&mut self.outputs)
    }

    /// When to call [`Updates::handle`] without an input.
    pub fn deadline(&self) -> Option<Duration> {
        let pause = match &self.job {
            Some(Job::File(File {
                stage: Stage::Pause { until },
                ..
            })) => Some(*until),
            _ => None,
        };
        pause.into_iter().chain(self.next_look).min()
    }

    /// The fetcher has to wait with the rest until the manager took a piece.
    pub fn is_full(&self) -> bool {
        matches!(
            self.job,
            Some(Job::File(File {
                stage: Stage::Full,
                ..
            }))
        )
    }

    fn request(&mut self, request: UpdateRequest, now: Duration) {
        match request {
            UpdateRequest::Mode(mode) => self.set_mode(mode, now),
            UpdateRequest::Check => self.look(true, now),
            UpdateRequest::Install => {
                if self.job.is_none() && matches!(self.state, UpdateState::Available { .. }) {
                    self.is_by_hand = true;
                    self.install();
                }
            }
            UpdateRequest::Stop => self.stop(),
        }
    }

    fn set_mode(&mut self, mode: UpdateMode, now: Duration) {
        if self.mode.replace(mode) == Some(mode) {
            return;
        }
        let is_automatic = mode == UpdateMode::Automatic;
        self.next_look = is_automatic.then_some(now + FIRST_LOOK);
        if mode == UpdateMode::Off || !is_automatic && !self.is_by_hand {
            self.stop();
        }
    }

    /// Only then something newer could be used.
    fn can_look(&self) -> bool {
        self.job.is_none()
            && self.running.is_some()
            && matches!(
                self.state,
                UpdateState::Unknown
                    | UpdateState::Newest
                    | UpdateState::Available { .. }
                    | UpdateState::Failed(_)
            )
    }

    fn look(&mut self, is_by_hand: bool, now: Duration) {
        let may_look = !matches!(self.mode, None | Some(UpdateMode::Off));
        if !may_look || !self.can_look() {
            return;
        }
        self.is_by_hand = is_by_hand;
        let id = self.next_id();
        self.job = Some(Job::List { id, bytes: 0 });
        if is_by_hand {
            self.state = UpdateState::Checking;
        }
        let address = list_address(CHANNEL);
        if self.has_fetcher {
            self.ask(FetchRequest::Get { id, address });
        } else {
            self.not_fetched(FetchProblem::Unreachable, now);
        }
    }

    fn install(&mut self) {
        if self.new.is_none() {
            return;
        }
        self.loaded = 0;
        self.job = Some(Job::Install);
        self.outputs.push(Output::Manager(UpdateAnswer::Install));
        self.show_progress();
    }

    /// Nothing of it stays, but what is ready stays ready.
    fn stop(&mut self) {
        let Some(job) = self.take_version_job() else {
            return;
        };
        if matches!(job, Job::List { .. } | Job::File(_)) {
            self.ask(FetchRequest::Stop);
        }
        if matches!(job, Job::Install | Job::File(_)) {
            self.outputs.push(Output::Manager(UpdateAnswer::Stop));
        }
        self.state = UpdateState::Unknown;
    }

    fn take_version_job(&mut self) -> Option<Job> {
        self.job.take_if(|job| !matches!(job, Job::Driver(_)))
    }

    fn ask(&mut self, request: FetchRequest) {
        if self.has_fetcher {
            self.outputs.push(Output::Fetcher(request));
        }
    }

    fn next_id(&mut self) -> u32 {
        self.last_id = self.last_id.wrapping_add(1);
        self.last_id
    }

    fn ordered(&mut self, order: UpdateOrder, now: Duration) {
        match order {
            UpdateOrder::Running(running) => {
                self.state = running.state.clone();
                self.running = Some(running);
            }
            UpdateOrder::Checked(new) => {
                if matches!(self.job, Some(Job::Check)) {
                    self.job = None;
                    self.checked(new, now);
                }
            }
            UpdateOrder::Load { name, bytes } => {
                let is_wanted = matches!(self.job, Some(Job::Install | Job::File(_)));
                if let Some(new) = self.new.as_ref().filter(|_| is_wanted) {
                    let version = &new.version;
                    self.job = Some(Job::File(File {
                        address: file_address(CHANNEL, version, &name),
                        bytes: bytes as usize,
                        done: 0,
                        filled: 0,
                        rest: Vec::new(),
                        stage: Stage::Full,
                        is_cut_off: false,
                        failures: 0,
                    }));
                    self.fetch(now);
                }
            }
            UpdateOrder::Next => {
                if let Some(Job::File(file)) = &mut self.job
                    && file.stage == Stage::Full
                {
                    file.filled = 0;
                    let id = self.last_id;
                    file.stage = Stage::Fetch { id };
                    let is_cut_off = core::mem::take(&mut file.is_cut_off);
                    let rest = core::mem::take(&mut file.rest);
                    self.arrived(rest);
                    if is_cut_off && !self.is_full() {
                        self.fetch(now);
                    }
                }
            }
            UpdateOrder::Stored { takes_over } => {
                if let Some(version) = self.end_job() {
                    self.state = if takes_over {
                        UpdateState::TakesOver { version }
                    } else {
                        UpdateState::NextStart { version }
                    };
                }
            }
            UpdateOrder::Runs { version } => {
                self.state = UpdateState::OnTrial { version };
            }
            UpdateOrder::Works => {
                self.state = match self.new.take() {
                    Some(_) => UpdateState::Newest,
                    None => UpdateState::Unknown,
                };
                self.look_later(DAY, now);
            }
            UpdateOrder::Failed(problem) => {
                if matches!(self.job, Some(Job::File(_))) {
                    self.ask(FetchRequest::Stop);
                }
                self.failed(problem, now);
            }
            UpdateOrder::Drivers => self.want_driver(Wanted::List),
            UpdateOrder::Driver { file, bytes } => {
                self.want_driver(Wanted::Program { file, bytes });
            }
            UpdateOrder::DriverTaken => self.driver_taken(),
        }
    }

    /// Returns the name of the version.
    fn end_job(&mut self) -> Option<String> {
        self.take_version_job();
        self.new.as_ref().map(|new| new.version.clone())
    }

    fn checked(&mut self, new: Option<NewVersion>, now: Duration) {
        self.look_later(DAY, now);
        let Some(new) = new else {
            self.state = UpdateState::Newest;
            return;
        };
        let failed = self.running.as_ref().and_then(|running| running.failed);
        let has_failed = failed == Some(new.number);
        self.new = Some(new.clone());
        if self.mode == Some(UpdateMode::Automatic) && !has_failed {
            self.install();
        } else if self.is_by_hand || !has_failed {
            self.state = UpdateState::Available {
                version: new.version,
                bytes: new.bytes,
            };
        }
    }

    fn look_later(&mut self, pause: Duration, now: Duration) {
        if self.mode == Some(UpdateMode::Automatic) {
            self.next_look = Some(now + pause);
        }
    }

    fn failed(&mut self, problem: UpdateProblem, now: Duration) {
        self.take_version_job();
        let is_about_the_way = matches!(
            problem,
            UpdateProblem::Offline | UpdateProblem::Unreachable | UpdateProblem::Clock
        );
        if let UpdateProblem::DidNotWork { .. } = problem
            && let Some(running) = &mut self.running
        {
            running.failed = self.new.as_ref().map(|new| new.number).or(running.failed);
        }
        self.look_later(if is_about_the_way { LOOK_AGAIN } else { DAY }, now);
        // Nobody waits for it, and it tries again.
        if is_about_the_way && !self.is_by_hand {
            if matches!(self.state, UpdateState::Loading { .. }) {
                self.state = UpdateState::Unknown;
            }
            return;
        }
        self.state = UpdateState::Failed(problem);
    }

    /// Loads what is left of the file.
    fn fetch(&mut self, now: Duration) {
        let id = self.next_id();
        let Some(Job::File(file)) = &mut self.job else {
            return;
        };
        file.stage = Stage::Fetch { id };
        let address = file.address.clone();
        let request = match file.done {
            0 => FetchRequest::Get { id, address },
            done => FetchRequest::GetRest {
                id,
                address,
                start: done as u64,
            },
        };
        if self.has_fetcher {
            self.ask(request);
        } else {
            self.not_fetched(FetchProblem::Unreachable, now);
        }
    }

    fn fetched(&mut self, event: FetchEvent, now: Duration) {
        let (FetchEvent::Found { id: from, .. }
        | FetchEvent::Data { id: from, .. }
        | FetchEvent::Done { id: from }
        | FetchEvent::Failed { id: from, .. }) = event;
        match &mut self.job {
            Some(Job::Driver(_)) => self.driver_fetched(event),
            Some(Job::List { id, bytes }) if *id == from => match event {
                FetchEvent::Data { data, .. } if *bytes + data.len() <= MAX_LIST => {
                    let start = *bytes;
                    *bytes += data.len();
                    self.outputs.push(Output::Put { start, data });
                }
                FetchEvent::Found { size, .. } if size <= MAX_LIST as u64 => {}
                FetchEvent::Done { .. } => {
                    let bytes = *bytes as u32;
                    self.job = Some(Job::Check);
                    let answer = UpdateAnswer::List { bytes };
                    self.outputs.push(Output::Manager(answer));
                }
                FetchEvent::Failed { problem, .. } => self.not_fetched(problem, now),
                FetchEvent::Found { .. } | FetchEvent::Data { .. } => {
                    self.ask(FetchRequest::Stop);
                    self.failed(UpdateProblem::Signature, now);
                }
            },
            Some(Job::File(file)) if file.stage == (Stage::Fetch { id: from }) => {
                let left = file.bytes - file.done;
                match event {
                    FetchEvent::Found { size, .. } if size == left as u64 => {
                        self.show_progress();
                    }
                    FetchEvent::Data { data, .. } if data.len() <= left => {
                        self.arrived(data);
                    }
                    FetchEvent::Found { .. } | FetchEvent::Data { .. } => {
                        self.stop();
                        self.failed(UpdateProblem::WrongFile, now);
                    }
                    FetchEvent::Done { .. } => self.not_fetched(FetchProblem::Broken, now),
                    FetchEvent::Failed { problem, .. } => self.not_fetched(problem, now),
                }
            }
            _ => {}
        }
    }

    fn arrived(&mut self, mut data: Vec<u8>) {
        let Some(Job::File(file)) = &mut self.job else {
            return;
        };
        let room = PIECE - file.filled;
        if data.len() > room {
            file.rest = data.split_off(room);
        }
        let start = file.filled;
        file.filled += data.len();
        file.done += data.len();
        if !data.is_empty() {
            self.outputs.push(Output::Put { start, data });
        }
        if file.filled == PIECE || file.done == file.bytes {
            file.stage = Stage::Full;
            file.failures = 0;
            let bytes = file.filled as u32;
            self.loaded += u64::from(bytes);
            let answer = UpdateAnswer::Piece { bytes };
            self.outputs.push(Output::Manager(answer));
            self.show_progress();
        }
    }

    fn not_fetched(&mut self, problem: FetchProblem, now: Duration) {
        let end = match problem {
            FetchProblem::Offline => UpdateProblem::Offline,
            FetchProblem::Date => UpdateProblem::Clock,
            _ => UpdateProblem::Unreachable,
        };
        match &mut self.job {
            // No version with a list was published yet.
            Some(Job::List { .. }) if problem == FetchProblem::Refused(404) => {
                self.job = None;
                self.checked(None, now);
            }
            Some(Job::List { .. }) => self.failed(end, now),
            Some(Job::File(file)) => {
                file.failures += 1;
                if file.failures >= TRIES || !can_pass(problem) {
                    self.stop();
                    return self.failed(end, now);
                }
                // What the manager reads just now comes first.
                if file.stage == Stage::Full {
                    file.is_cut_off = true;
                } else {
                    let pause = LONGEST_PAUSE.min(PAUSE * (1 << (file.failures - 1).min(4)));
                    file.stage = Stage::Pause { until: now + pause };
                    self.show_progress();
                }
            }
            Some(Job::Driver(_)) => self.driver_not_fetched(problem),
            Some(Job::Check | Job::Install) | None => {}
        }
    }

    fn show_progress(&mut self) {
        let Some(new) = &self.new else {
            return;
        };
        let is_waiting = match &self.job {
            Some(Job::File(file)) => matches!(file.stage, Stage::Pause { .. }),
            _ => false,
        };
        self.state = UpdateState::Loading {
            version: new.version.clone(),
            done: self.loaded.min(new.bytes),
            bytes: new.bytes,
            is_waiting,
        };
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
mod tests;
