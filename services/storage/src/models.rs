//! Files with language models in the folder SAVED.
//!
//! A new file gets its entry in the folder last, and one that goes away loses
//! it first. In between, a note in the settings says which clusters belong to
//! it. At the next start they are returned, but only if the rest of the table
//! is still the same.

pub mod new_keys;

use alloc::{
    collections::BTreeMap,
    format,
    string::{String, ToString},
    vec::Vec,
};
use core::time::Duration;
use evolos_protocol::{
    BLOCK, MAX_TEXT, ModelFilesEvent, ModelFilesRequest, RunningModel, StickModel, is_offer_id,
};
use evolos_saved::{CHOICE, FOLDER, MAX_MODELS, ModelFile, model_name};

use crate::{
    Attempt,
    clusters::{self, Change, Clusters, Cursor, Doubt, Scan, Table},
    fat::{Disk, Entry, MANY, Shape},
    file::SavedFile,
    partitions, write,
};
use new_keys::{Asker, NewKeys, Outcome, Wish};

/// Settings with these names belong to the storage.
const OWN: &str = "storage.";
pub const NOTE: &str = "storage.writing";
/// A note about the file that new keys replace.
pub const OLD_KEYS: &str = "storage.replacing";
pub const FOLDERS: &[&str] = &["EVOLOS", FOLDER];
const STEP: usize = MANY * BLOCK;
/// After so many bytes the library hears how far it is.
const NEWS: u32 = 1 << 20;

pub type Settings = BTreeMap<String, String>;

/// No program may set it.
pub fn is_own(name: &str) -> bool {
    name == CHOICE || name.starts_with(OWN)
}

/// The stick from which EvolOS started.
pub struct Home<'a, D> {
    pub disk: D,
    pub blocks: u64,
    /// First block of the volume.
    pub start: u64,
    pub file: &'a mut SavedFile,
    pub settings: &'a Settings,
    pub own: &'a mut Settings,
}

impl<D: Disk> Home<'_, D> {
    /// Changes the own settings, all at once or not at all.
    fn change(&mut self, change: impl FnOnce(&mut Settings)) -> Option<()> {
        let before = self.own.clone();
        change(self.own);
        let content = write(self.settings, self.own);
        if self.file.content() != content && self.file.save(&mut self.disk, content).is_none() {
            *self.own = before;
            return None;
        }
        Some(())
    }

    fn files(&self) -> Vec<ModelFile> {
        let files = self.own.iter();
        files
            .filter_map(|(name, value)| ModelFile::read(name, value))
            .collect()
    }

    pub fn file(&self, id: &str) -> Option<ModelFile> {
        self.files().into_iter().find(|file| file.id == id)
    }

    fn choice(&self) -> String {
        self.own.get(CHOICE).cloned().unwrap_or_default()
    }

    fn note(&self) -> Option<Note> {
        self.own.get(NOTE).and_then(|note| Note::read(note))
    }

    fn insert(&mut self, name: &str, note: Note) -> Option<()> {
        self.change(|own| _ = own.insert(name.into(), note.write()))
    }
}

/// Clusters that belong to no complete file.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Note {
    /// 0 for the file with the keys.
    slot: u8,
    first: u32,
    count: u32,
    /// Of the table without them.
    sum: u32,
}

impl Note {
    fn write(self) -> String {
        let Note {
            slot,
            first,
            count,
            sum,
        } = self;
        format!("{slot} {first} {count} {sum}")
    }

    fn read(text: &str) -> Option<Self> {
        let mut parts = text.split(' ').map(|part| part.parse::<u32>().ok());
        let mut next = || parts.next()?;
        Some(Note {
            slot: next()?.try_into().ok()?,
            first: next()?,
            count: next()?,
            sum: next()?,
        })
    }
}

struct Job {
    file: ModelFile,
    clusters: Clusters,
    cursor: Cursor,
    /// Bytes that are done.
    done: u32,
}

#[derive(Default)]
enum Stage {
    /// There is no stick.
    #[default]
    Closed,
    /// The stick has files, but it gets no new ones.
    Refused,
    Begin,
    Look(Scan),
    Idle(Table),
    Take(ModelFile, Change),
    Write(Job, Vec<u8>),
    ReadBack(Job),
    Leave(ModelFile, Entry, Scan),
    Reclaim(Note, Scan),
    Return(Change),
    Keys(NewKeys),
}

/// Why a step did not work.
enum Trouble {
    /// Perhaps it works later.
    Disk,
    /// The stick gets no new files.
    Unfit(&'static str),
}

impl From<Doubt> for Trouble {
    fn from(doubt: Doubt) -> Self {
        match doubt {
            Doubt::Unreadable => Trouble::Disk,
            Doubt::Different | Doubt::Chain => Trouble::Unfit("it needs a repair"),
        }
    }
}

#[derive(Default)]
pub struct Models {
    stage: Stage,
    shape: Option<Shape>,
    attempt: Attempt,
    running: Option<RunningModel>,
    /// Should run instead.
    wanted: Option<String>,
    /// What the library heard last.
    files: Option<Vec<StickModel>>,
    choice: Option<String>,
    room: Option<u64>,
    /// They wait until there is time for them.
    new_keys: Vec<Wish>,
    keys_answers: Vec<(Asker, Outcome)>,
    events: Vec<ModelFilesEvent>,
    notes: Vec<String>,
}

impl Models {
    pub fn take_events(&mut self) -> Vec<ModelFilesEvent> {
        core::mem::take(&mut self.events)
    }

    pub fn take_notes(&mut self) -> Vec<String> {
        core::mem::take(&mut self.notes)
    }

    fn tell(&mut self, event: ModelFilesEvent) {
        self.events.push(event);
    }

    pub fn running(&mut self, running: RunningModel) {
        self.tell(ModelFilesEvent::Running(running.clone()));
        self.running = Some(running);
    }

    /// `None` if no model runs.
    pub fn running_id(&self) -> Option<&str> {
        self.running.as_ref()?.id.as_deref()
    }

    /// The model that was chosen and does not run yet.
    pub fn take_wanted(&mut self) -> Option<String> {
        self.wanted.take()
    }

    /// A new library knows nothing of the file that the old one was loading.
    pub fn library_connected(&mut self) {
        if self.has_job() {
            self.stage = Stage::Begin;
        }
        self.events.clear();
        let running = self.running.clone().map(ModelFilesEvent::Running);
        let files = self.files.clone().map(ModelFilesEvent::Files);
        let choice = self.choice.clone().map(ModelFilesEvent::Chosen);
        let room = self.room.map(ModelFilesEvent::Room);
        let known = [running, files, choice, room];
        self.events.extend(known.into_iter().flatten());
    }

    fn has_job(&self) -> bool {
        matches!(
            self.stage,
            Stage::Take(..) | Stage::Write(..) | Stage::ReadBack(_)
        )
    }

    pub fn open(&mut self) {
        self.close();
        self.attempt = Attempt::default();
        self.stage = Stage::Begin;
    }

    pub fn close(&mut self) {
        if self.is_closed() {
            return;
        }
        self.fail_job(false);
        self.fail_keys();
        self.stage = Stage::Closed;
        self.shape = None;
        self.tell_files(Vec::new());
        self.tell_room(0);
    }

    pub fn is_closed(&self) -> bool {
        matches!(self.stage, Stage::Closed)
    }

    /// Whether the next request can be taken. The others wait in the channel.
    pub fn is_ready(&self) -> bool {
        matches!(
            self.stage,
            Stage::Closed | Stage::Refused | Stage::Idle(_) | Stage::Write(..) | Stage::ReadBack(_)
        )
    }

    /// When to call [`Models::step`] next. `can_send` is false while the
    /// library does not keep up.
    pub fn due(&self, can_send: bool) -> Option<Duration> {
        match &self.stage {
            Stage::Idle(_) => self.new_keys.first().map(|_| Duration::ZERO),
            Stage::Closed | Stage::Refused | Stage::Write(..) => None,
            Stage::ReadBack(job) => {
                (can_send && job.done < job.file.bytes).then_some(Duration::ZERO)
            }
            Stage::Begin => Some(self.attempt.due),
            _ => Some(Duration::ZERO),
        }
    }

    fn tell_files(&mut self, files: Vec<StickModel>) {
        if self.files.as_ref() != Some(&files) {
            self.files = Some(files.clone());
            self.tell(ModelFilesEvent::Files(files));
        }
    }

    fn tell_room(&mut self, room: u64) {
        if self.room.replace(room) != Some(room) {
            self.tell(ModelFilesEvent::Room(room));
        }
    }

    fn tell_choice(&mut self, choice: String) {
        self.choice = Some(choice.clone());
        self.tell(ModelFilesEvent::Chosen(choice));
    }

    fn fail(&mut self, id: String, no_room: bool) {
        self.tell(ModelFilesEvent::Failed { id, no_room });
    }

    /// Its clusters are returned next.
    fn fail_job(&mut self, no_room: bool) {
        if !self.has_job() {
            return;
        }
        if let Stage::Take(file, _)
        | Stage::Write(Job { file, .. }, _)
        | Stage::ReadBack(Job { file, .. }) = core::mem::replace(&mut self.stage, Stage::Begin)
        {
            self.attempt = Attempt::default();
            self.fail(file.id, no_room);
        }
    }

    /// `home` is there unless this is closed.
    pub fn request<D: Disk>(&mut self, request: ModelFilesRequest, home: Option<Home<'_, D>>) {
        let Some(mut home) = home else {
            match request {
                ModelFilesRequest::Create { id, .. }
                | ModelFilesRequest::Use { id }
                | ModelFilesRequest::Remove { id } => self.fail(id, false),
                ModelFilesRequest::Drop => self.tell(ModelFilesEvent::Dropped),
                _ => {}
            }
            return;
        };
        match request {
            ModelFilesRequest::Create {
                id,
                bytes,
                memory_mib,
            } => {
                if let Err(no_room) = self.create(&mut home, &id, bytes, memory_mib) {
                    self.fail(id, no_room);
                }
            }
            ModelFilesRequest::Write(data) => {
                if self.write(&mut home, &data).is_none() {
                    self.fail_job(false);
                }
            }
            ModelFilesRequest::ReadBack => match core::mem::take(&mut self.stage) {
                Stage::Write(mut job, _) if job.done == job.file.bytes => {
                    job.cursor = Cursor::new(&job.clusters);
                    job.done = 0;
                    self.stage = Stage::ReadBack(job);
                }
                stage => self.refuse(stage),
            },
            ModelFilesRequest::Keep => match core::mem::take(&mut self.stage) {
                Stage::ReadBack(job) if job.done == job.file.bytes => {
                    let is_kept = self.keep(&mut home, &job).is_some();
                    self.stage = Stage::ReadBack(job);
                    if is_kept {
                        self.stage = Stage::Begin;
                        self.tell(ModelFilesEvent::Kept);
                    } else {
                        self.fail_job(false);
                    }
                }
                stage => self.refuse(stage),
            },
            ModelFilesRequest::Drop => {
                if self.has_job() {
                    self.stage = Stage::Begin;
                }
                self.tell(ModelFilesEvent::Dropped);
            }
            ModelFilesRequest::Use { id } => {
                let is_there = id.is_empty() || home.file(&id).is_some();
                let is_done = is_there
                    && home
                        .change(|own| {
                            own.remove(CHOICE);
                            if !id.is_empty() {
                                own.insert(CHOICE.into(), id.clone());
                            }
                        })
                        .is_some();
                if is_done {
                    let is_running = self.running_id() == Some(&id);
                    self.wanted = (!is_running).then(|| id.clone());
                    self.tell_choice(id);
                } else {
                    self.fail(id, false);
                }
            }
            ModelFilesRequest::Remove { id } => {
                if self.leave(&mut home, &id).is_none() {
                    self.fail(id, false);
                }
            }
        }
    }

    /// The library asks for something out of order.
    fn refuse(&mut self, stage: Stage) {
        self.stage = stage;
        self.fail_job(false);
    }

    /// The error says whether there is no room.
    fn create<D: Disk>(
        &mut self,
        home: &mut Home<'_, D>,
        id: &str,
        bytes: u32,
        memory_mib: u32,
    ) -> Result<(), bool> {
        let (Stage::Idle(table), Some(shape)) = (&self.stage, self.shape) else {
            return Err(false);
        };
        if !is_offer_id(id) || bytes == 0 || home.file(id).is_some() {
            return Err(false);
        }
        let files = home.files();
        let mut free = None;
        for slot in (1..=MAX_MODELS).filter(|slot| files.iter().all(|file| file.slot != *slot)) {
            let entry = shape.look_up(&mut home.disk, FOLDERS, &model_name(slot));
            if entry.ok_or(false)?.is_none() {
                free = Some(slot);
                break;
            }
        }
        let slot = free.ok_or(true)?;
        let count = count(&shape, bytes);
        let clusters = table.free.choose(count).ok_or(true)?;
        let note = Note {
            slot,
            first: clusters.first().ok_or(true)?,
            count,
            sum: table.sum,
        };
        clusters::forget_count(&mut home.disk, home.start).ok_or(false)?;
        home.insert(NOTE, note).ok_or(false)?;
        let file = ModelFile {
            slot,
            id: id.to_string(),
            bytes,
            memory_mib,
        };
        self.stage = Stage::Take(file, Change::take(clusters));
        Ok(())
    }

    fn write<D: Disk>(&mut self, home: &mut Home<'_, D>, data: &[u8]) -> Option<()> {
        let (Stage::Write(job, waiting), Some(shape)) = (&mut self.stage, &self.shape) else {
            return Some(());
        };
        let left = (job.file.bytes - job.done) as usize - waiting.len();
        if data.len() > left {
            return None;
        }
        waiting.extend_from_slice(data);
        let is_last = data.len() == left;
        while waiting.len() >= STEP || is_last && !waiting.is_empty() {
            let blocks = waiting.len().min(STEP).div_ceil(BLOCK);
            let (block, blocks) = job.cursor.take(&job.clusters, shape, blocks)?;
            let mut part: Vec<u8> = waiting.drain(..waiting.len().min(blocks * BLOCK)).collect();
            let bytes = part.len() as u32;
            part.resize(blocks * BLOCK, 0);
            home.disk.write_many(block, &part)?;
            let before = job.done;
            job.done += bytes;
            let is_done = job.done == job.file.bytes;
            if is_done {
                home.disk.flush()?;
            }
            if is_done || before / NEWS != job.done / NEWS {
                self.events.push(ModelFilesEvent::Written(job.done));
            }
        }
        Some(())
    }

    fn keep<D: Disk>(&mut self, home: &mut Home<'_, D>, job: &Job) -> Option<()> {
        let shape = self.shape?;
        let ModelFile { slot, bytes, .. } = job.file;
        let content = (job.clusters.first()?, bytes);
        let name = model_name(slot);
        if let Err(reason) = shape.add_entry(&mut home.disk, FOLDERS, &name, content) {
            self.notes.push(format!("no new model: {reason}"));
            return None;
        }
        let (name, value) = job.file.setting();
        home.change(|own| {
            own.remove(NOTE);
            own.insert(name, value);
        })
    }

    fn leave<D: Disk>(&mut self, home: &mut Home<'_, D>, id: &str) -> Option<()> {
        if self.running_id() == Some(id) || !matches!(self.stage, Stage::Idle(_)) {
            return None;
        }
        let shape = self.shape?;
        let file = home.file(id)?;
        let entry = shape.look_up(&mut home.disk, FOLDERS, &model_name(file.slot))??;
        let scan = Scan::new(shape, Some(entry.cluster), false);
        self.stage = Stage::Leave(file, entry, scan);
        Some(())
    }

    /// Does a small part of the work, so that others get their turn.
    pub fn step<D: Disk>(&mut self, home: &mut Home<'_, D>, now: Duration) {
        let stage = core::mem::take(&mut self.stage);
        let trouble = match self.advance(stage, home, now) {
            Ok(stage) => {
                self.stage = stage;
                return;
            }
            Err(trouble) => trouble,
        };
        let reason = match trouble {
            Trouble::Disk => {
                if let Some(attempt) = self.attempt.next(now) {
                    self.attempt = attempt;
                    self.stage = Stage::Begin;
                    return;
                }
                "it fails too often"
            }
            Trouble::Unfit(reason) => reason,
        };
        self.notes
            .push(format!("the stick gets no new models: {reason}"));
        self.fail_keys();
        self.stage = Stage::Refused;
        self.tell_room(0);
    }

    fn advance<D: Disk>(
        &mut self,
        stage: Stage,
        home: &mut Home<'_, D>,
        now: Duration,
    ) -> Result<Stage, Trouble> {
        if let Stage::Begin = stage {
            if now < self.attempt.due {
                return Ok(stage);
            }
            return self.begin(home);
        }
        let Some(shape) = self.shape else {
            return Ok(stage);
        };
        Ok(match stage {
            Stage::Idle(table) if self.new_keys.is_empty() => Stage::Idle(table),
            Stage::Idle(table) => {
                let wish = self.new_keys.remove(0);
                self.begin_keys(home, &shape, &table, wish)
            }
            Stage::Keys(keys) => self.work_on_keys(home, &shape, keys),
            Stage::Look(mut scan) => match scan.step(&mut home.disk)? {
                None => Stage::Look(scan),
                Some(table) => {
                    self.attempt = Attempt::default();
                    let bytes = shape.blocks_per_cluster * BLOCK as u64;
                    self.tell_room(u64::from(table.free.count()) * bytes);
                    Stage::Idle(table)
                }
            },
            Stage::Take(file, mut change) => match change.step(&mut home.disk, &shape) {
                Ok(None) => Stage::Take(file, change),
                Ok(Some(clusters)) => {
                    self.tell(ModelFilesEvent::Ready);
                    let job = Job {
                        cursor: Cursor::new(&clusters),
                        clusters,
                        file,
                        done: 0,
                    };
                    Stage::Write(job, Vec::with_capacity(STEP + MAX_TEXT))
                }
                Err(_) => {
                    self.fail(file.id, false);
                    Stage::Begin
                }
            },
            Stage::ReadBack(mut job) => match self.read_back(home, &shape, &mut job) {
                Some(()) => Stage::ReadBack(job),
                None => {
                    self.fail(job.file.id, false);
                    Stage::Begin
                }
            },
            Stage::Leave(file, entry, mut scan) => match scan.step(&mut home.disk) {
                Ok(None) => Stage::Leave(file, entry, scan),
                Ok(Some(table)) => match self.remove(home, &shape, &file, entry, table) {
                    Some(change) => Stage::Return(change),
                    None => {
                        self.fail(file.id, false);
                        Stage::Begin
                    }
                },
                Err(_) => {
                    self.fail(file.id, false);
                    Stage::Begin
                }
            },
            Stage::Reclaim(note, mut scan) => {
                let table = match scan.step(&mut home.disk) {
                    Ok(None) => return Ok(Stage::Reclaim(note, scan)),
                    Ok(Some(table)) => Some(table),
                    Err(Doubt::Unreadable) => return Err(Trouble::Disk),
                    Err(_) => None,
                };
                self.reclaim(home, &shape, note, table)
                    .ok_or(Trouble::Disk)?
            }
            Stage::Return(mut change) => match change.step(&mut home.disk, &shape)? {
                None => Stage::Return(change),
                Some(_) => {
                    home.change(|own| _ = own.remove(NOTE))
                        .ok_or(Trouble::Disk)?;
                    Stage::Begin
                }
            },
            other => other,
        })
    }

    fn begin<D: Disk>(&mut self, home: &mut Home<'_, D>) -> Result<Stage, Trouble> {
        let disk = &mut home.disk;
        let shape = Shape::read(disk, home.start).ok_or(Trouble::Disk)?;
        self.shape = Some(shape);
        let mut lost = Vec::new();
        for file in home.files() {
            let entry = shape.look_up(&mut home.disk, FOLDERS, &model_name(file.slot));
            let entry = entry.ok_or(Trouble::Disk)?;
            if entry.is_none_or(|entry| entry.bytes != file.bytes) {
                self.notes
                    .push(format!("{} is not there any more", file.id));
                lost.push(file.setting().0);
                if home.choice() == file.id {
                    lost.push(CHOICE.into());
                }
            }
        }
        if !lost.is_empty() {
            home.change(|own| own.retain(|name, _| !lost.contains(name)))
                .ok_or(Trouble::Disk)?;
        }
        self.tell_all_files(home);
        if self.choice.as_ref() != Some(&home.choice()) {
            self.tell_choice(home.choice());
        }

        let layout = partitions::read(&mut home.disk, home.blocks).ok_or(Trouble::Disk)?;
        let partition = layout.partitions.iter().find(|it| it.start == home.start);
        let blocks = match partition {
            Some(partition) => partition.blocks,
            None if home.start == 0 => home.blocks,
            None => return Err(Trouble::Unfit("it has an unusual form")),
        };
        clusters::check(&mut home.disk, home.start, &shape, blocks)
            .ok_or(Trouble::Disk)?
            .map_err(Trouble::Unfit)?;
        new_keys::settle(home, &shape).ok_or(Trouble::Disk)?;
        Ok(match home.note() {
            Some(note) => Stage::Reclaim(note, Scan::new(shape, Some(note.first), true)),
            None => Stage::Look(Scan::new(shape, None, false)),
        })
    }

    fn tell_all_files<D: Disk>(&mut self, home: &Home<'_, D>) {
        let files = home.files().into_iter();
        let files = files.map(|file| StickModel {
            id: file.id,
            bytes: file.bytes,
            memory_mib: file.memory_mib,
        });
        self.tell_files(files.collect());
    }

    fn read_back<D: Disk>(
        &mut self,
        home: &mut Home<'_, D>,
        shape: &Shape,
        job: &mut Job,
    ) -> Option<()> {
        let left = (job.file.bytes - job.done) as usize;
        if left == 0 {
            return Some(());
        }
        let blocks = left.min(STEP).div_ceil(BLOCK);
        let (block, blocks) = job.cursor.take(&job.clusters, shape, blocks)?;
        let data = home.disk.read_many(block, blocks)?;
        let data = &data[..left.min(blocks * BLOCK)];
        job.done += data.len() as u32;
        let parts = data.chunks(MAX_TEXT);
        self.events
            .extend(parts.map(|part| ModelFilesEvent::Data(part.into())));
        Some(())
    }

    fn remove<D: Disk>(
        &mut self,
        home: &mut Home<'_, D>,
        shape: &Shape,
        file: &ModelFile,
        entry: Entry,
        table: Table,
    ) -> Option<Change> {
        let count = count(shape, file.bytes);
        if !table.is_complete || table.chain.count() != count {
            self.notes.push(format!("{} has an unusual form", file.id));
            return None;
        }
        let note = Note {
            slot: file.slot,
            first: entry.cluster,
            count,
            sum: table.sum,
        };
        clusters::forget_count(&mut home.disk, home.start)?;
        let is_chosen = home.choice() == file.id;
        home.change(|own| {
            own.remove(&file.setting().0);
            own.insert(NOTE.into(), note.write());
            if is_chosen {
                own.remove(CHOICE);
            }
        })?;
        self.tell_all_files(home);
        if is_chosen {
            self.tell_choice(String::new());
        }
        shape.remove_entry(&mut home.disk, &entry)?;
        Some(Change::give_back(table.chain, shape))
    }

    /// Returns the clusters if they are certainly those of the note.
    fn reclaim<D: Disk>(
        &mut self,
        home: &mut Home<'_, D>,
        shape: &Shape,
        note: Note,
        table: Option<Table>,
    ) -> Option<Stage> {
        let entry = shape.look_up(&mut home.disk, FOLDERS, &model_name(note.slot))?;
        let entry = entry.filter(|entry| entry.cluster == note.first);
        if let Some(table) = table.filter(|table| table.sum == note.sum) {
            // Another system writes the count when it makes a file.
            let is_ours = !table.is_complete
                || table.chain.count() == note.count
                    && (entry.is_some()
                        || clusters::is_count_forgotten(&mut home.disk, home.start)?);
            if is_ours {
                if let Some(entry) = entry {
                    shape.remove_entry(&mut home.disk, &entry)?;
                }
                return Some(Stage::Return(Change::give_back(table.chain, shape)));
            }
        }
        self.notes
            .push("another system changed the stick, so some room may be lost".into());
        home.change(|own| _ = own.remove(NOTE))?;
        Some(Stage::Begin)
    }
}

fn count(shape: &Shape, bytes: u32) -> u32 {
    let cluster = shape.blocks_per_cluster as u32 * BLOCK as u32;
    bytes.div_ceil(cluster)
}

#[cfg(test)]
pub mod tests;
