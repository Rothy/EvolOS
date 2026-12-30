//! Keeps settings on the stick from which EvolOS started and looks what is on
//! all disks.
#![cfg_attr(not(test), no_std)]

extern crate alloc;

pub mod clusters;
mod content;
mod device_files;
pub mod fat;
mod file;
mod firmware;
mod kept;
mod keys;
mod model_reader;
mod models;
pub mod numbers;
mod other_keys;
mod own_files;
pub mod partitions;
mod photos;
mod report;
mod restart;
mod start_disk;
mod task_file;
mod versions;
mod views;

use alloc::{
    collections::{BTreeMap, BTreeSet},
    format,
    string::{String, ToString},
    vec::Vec,
};
use core::time::Duration;
use evolos_protocol::{
    BLOCK, BlockEvent, ChosenDisk, DeviceListEvent, DeviceListRequest, DiskContent, DiskInfo,
    InnerDisk, MAX_DEVICE_NAME, MAX_SETTING_NAME, MAX_SETTING_VALUE, ModelFileRequest,
    ModelFilesEvent, ModelFilesRequest, OpenFileRequest, OwnFilesEvent, OwnFilesRequest,
    PhotosEvent, PhotosRequest, RunningModel, SavedFiles, Saving, SettingsEvent, SettingsRequest,
    TaskFileEvent, TaskFileRequest, ToManager, ViewsEvent, ViewsRequest, is_offer_id,
};
use evolos_saved::{CHOICE, ModelFile, SETTINGS};

use device_files::DeviceFiles;
use fat::Disk;
use file::SavedFile;
use firmware::FirmwareFiles;
use keys::KeyFile;
pub use model_reader::Answer;
use model_reader::ModelReader;
/// The setting for a model that is not complete yet.
pub use models::NOTE as UNFINISHED_MODEL;
use models::new_keys::Asker;
use models::{Home, Models, NOTE, OLD_KEYS, Settings, is_own};
use other_keys::OtherKeys;
pub use own_files::Answer as OpenFileAnswer;
use own_files::OwnFiles;
use photos::{Photos, Place};
use restart::Restart;
use start_disk::StartDisk;
use task_file::TaskFile;
pub use versions::Job;
use versions::Versions;
use views::Views;

/// Together they always fit into the file.
const MAX_SETTINGS: usize = 64;
/// Several changes in a row are written once.
const DELAY: Duration = Duration::from_millis(300);
/// How long the stick may stay away before the user hears of it.
const PATIENCE: Duration = Duration::from_secs(20);
/// A stick that is busy or was just plugged in can fail for a moment.
const TRIES: u32 = 5;
const PAUSE: Duration = Duration::from_secs(1);
/// Between the tries after that, see [`Attempt::next_or_slow`].
const SLOW_PAUSE: Duration = Duration::from_secs(30);
/// A device that comes and goes must not wear out the stick.
const MAX_REPORTS: u32 = 50;
/// More than anybody plugs in.
const MAX_DISKS: usize = 32;

/// All disks, by their number.
pub trait Disks {
    type Disk<'a>: Disk
    where
        Self: 'a;

    fn disk(&mut self, number: u32, blocks: u64) -> Self::Disk<'_>;
}

#[derive(Clone, Copy, Default)]
pub(crate) struct Attempt {
    failures: u32,
    due: Duration,
}

impl Attempt {
    /// `None` if it is not worth another one.
    fn next(self, now: Duration) -> Option<Attempt> {
        let failures = self.failures + 1;
        (failures < TRIES).then_some(Attempt {
            failures,
            due: now + PAUSE,
        })
    }

    /// Goes on without an end, for what must get there some time.
    fn next_or_slow(self, now: Duration) -> Attempt {
        self.next(now).unwrap_or(Attempt {
            failures: TRIES,
            due: now + SLOW_PAUSE,
        })
    }

    /// Whether all quick ones have failed.
    fn is_slow(self) -> bool {
        self.failures >= TRIES
    }
}

#[derive(Clone, Copy)]
struct Waiting {
    disk: u32,
    blocks: u64,
    attempt: Attempt,
    read_only: bool,
    inside: Option<InnerDisk>,
}

struct OpenFile {
    disk: u32,
    blocks: u64,
    /// Whether the disk is in the PC, so that no person can change its files.
    is_inside: bool,
    file: SavedFile,
    attempt: Attempt,
}

/// Tells a disk that fails from one with other files.
struct Watched<D> {
    disk: D,
    has_failed: bool,
}

impl<D: Disk> Disk for Watched<D> {
    fn read(&mut self, block: u64) -> Option<Vec<u8>> {
        let data = self.disk.read(block);
        self.has_failed |= data.is_none();
        data
    }

    fn write(&mut self, block: u64, data: &[u8]) -> Option<()> {
        self.disk.write(block, data)
    }

    fn flush(&mut self) -> Option<()> {
        self.disk.flush()
    }
}

impl<D: Disk> Disk for &mut D {
    fn read(&mut self, block: u64) -> Option<Vec<u8>> {
        (**self).read(block)
    }

    fn write(&mut self, block: u64, data: &[u8]) -> Option<()> {
        (**self).write(block, data)
    }

    fn flush(&mut self) -> Option<()> {
        (**self).flush()
    }
}

#[derive(Default)]
pub struct Storage {
    /// `None` until the manager has spoken.
    files: Option<Option<SavedFiles>>,
    /// Not looked at yet.
    disks: Vec<Waiting>,
    /// Not described yet, with their names.
    unknown: Vec<(String, Waiting)>,
    known: BTreeMap<u32, DiskInfo>,
    /// The disk with the files of this start.
    start: Option<u32>,
    start_disk: StartDisk,
    /// For the manager.
    found: Vec<ToManager>,
    open: Option<OpenFile>,
    settings: Settings,
    /// Those of the storage itself. The stick decides what they are.
    own: Settings,
    models: Models,
    model_reader: ModelReader,
    key_file: KeyFile,
    changed_keys: keys::Changed,
    other_keys: OtherKeys,
    photos: Photos,
    own_files: OwnFiles,
    views: Views,
    versions: Versions,
    device_files: DeviceFiles,
    restart: Restart,
    /// What the user of this service heard last.
    told_keeps_wifi: bool,
    task_file: TaskFile,
    firmware: FirmwareFiles,
    /// Set before the stick was read, so they count more.
    early: BTreeSet<String>,
    was_read: bool,
    since: Option<Duration>,
    /// The user of this service knows that no saved setting follows.
    is_all_sent: bool,
    unsaved_since: Option<Duration>,
    /// What the user of this service heard last.
    saving: Option<Saving>,
    /// What the PC consists of.
    report: Option<String>,
    /// Set while it may not be on this stick.
    report_attempt: Option<Attempt>,
    is_report_saved: bool,
    /// What the user of this service heard last.
    told_report_saved: bool,
    reports: u32,
    events: Vec<SettingsEvent>,
    notes: Vec<String>,
}

impl Storage {
    pub fn take_events(&mut self) -> Vec<SettingsEvent> {
        let is_inside = self.is_inside();
        let news = self.other_keys.compare(self.key_file.content(), is_inside);
        if let Some(Some(_)) = news {
            self.note("a stick has other keys".into());
        }
        self.events.extend(news.map(SettingsEvent::OtherKeys));
        let keeps_wifi = self.open.is_some() && self.restart.can_keep();
        if core::mem::replace(&mut self.told_keeps_wifi, keeps_wifi) != keeps_wifi {
            self.events.push(SettingsEvent::KeepsWifi(keeps_wifi));
        }
        core::mem::take(&mut self.events)
    }

    /// Whether EvolOS runs from a disk in the PC.
    fn is_inside(&self) -> bool {
        self.open.as_ref().is_some_and(|open| open.is_inside)
    }

    /// What is on the disks.
    pub fn take_found(&mut self) -> Vec<ToManager> {
        let answer = self.versions.take_answer().map(ToManager::Stored);
        self.found.extend(answer);
        let is_kept = self.restart.take_answer();
        self.found.extend(is_kept.then_some(ToManager::WifiKept));
        // A disk that nobody looked at yet could be a copy.
        if let Some(Some(files)) = &self.files
            && self.unknown.is_empty()
        {
            let chosen = self.start_disk.next(files);
            self.found.extend(chosen.map(ToManager::OpenStart));
        }
        core::mem::take(&mut self.found)
    }

    /// For another version of EvolOS.
    pub fn store(&mut self, job: Job) {
        self.versions.request(job);
    }

    /// Whether this version may still go back to the one before by itself.
    pub fn trial(&mut self, is_on_trial: bool) {
        self.restart.trial(is_on_trial);
    }

    /// Lines for the log.
    pub fn take_notes(&mut self) -> Vec<String> {
        let mut notes = core::mem::take(&mut self.notes);
        notes.extend(self.models.take_notes());
        notes
    }

    fn note(&mut self, line: String) {
        self.notes.push(line);
    }

    pub fn files(&mut self, files: Option<SavedFiles>) {
        self.files = Some(files);
    }

    pub fn report(&mut self, text: String) {
        self.report = Some(text);
        self.report_is_new();
    }

    fn report_is_new(&mut self) {
        self.report_attempt = Some(Attempt::default());
        self.is_report_saved = false;
    }

    pub fn disk(&mut self, event: BlockEvent) {
        match event {
            BlockEvent::Disk {
                disk,
                blocks,
                name,
                read_only,
                inside,
            } if self.unknown.len() + self.known.len() < MAX_DISKS => {
                let waiting = Waiting {
                    disk,
                    blocks,
                    attempt: Attempt::default(),
                    read_only,
                    inside,
                };
                let name = name.chars().take(MAX_DEVICE_NAME).collect();
                self.unknown.push((name, waiting));
                // It could be a copy of the stick.
                if !read_only {
                    self.disks.push(waiting);
                }
            }
            BlockEvent::Gone { disk } => {
                self.disks.retain(|waiting| waiting.disk != disk);
                self.unknown.retain(|(_, waiting)| waiting.disk != disk);
                if self.open.take_if(|open| open.disk == disk).is_some() {
                    self.device_files.stick_gone();
                    self.restart.stick_gone();
                    self.task_file.stick_gone();
                }
                self.start.take_if(|start| *start == disk);
                self.start_disk.remove(disk);
                self.other_keys.remove(disk);
                let is_inside = self.is_inside();
                self.photos.remove(disk, is_inside);
                self.own_files.remove(disk);
                if self.known.remove(&disk).is_some() {
                    self.events.push(SettingsEvent::DiskGone { number: disk });
                }
                self.found.push(ToManager::DiskGone { number: disk });
            }
            _ => {}
        }
    }

    pub fn user_connected(&mut self) {
        self.events.clear();
        self.saving = None;
        self.told_report_saved = false;
        self.told_keeps_wifi = false;
        self.is_all_sent = false;
        self.other_keys.forget();
        if self.was_read {
            self.tell_all();
        }
        let disks = self.known.values().cloned();
        self.events.extend(disks.map(SettingsEvent::Disk));
    }

    pub fn request(&mut self, request: SettingsRequest, now: Duration) {
        let (name, value) = match request {
            SettingsRequest::Set { name, value } => (name, value),
            SettingsRequest::CopyKeys { disk } => {
                match self.other_keys.content(disk) {
                    Some(content) => self.models.replace_keys(Asker::Person, content),
                    None => self.events.push(SettingsEvent::KeysCopied(false)),
                }
                return;
            }
        };
        let is_new = !self.settings.contains_key(&name);
        let is_good = is_setting(&name, &value) && !is_own(&name);
        if !is_good || is_new && self.settings.len() >= MAX_SETTINGS {
            self.note("refused a setting".into());
            return;
        }
        if value.is_empty() {
            self.settings.remove(&name);
        } else {
            self.settings.insert(name.clone(), value);
        }
        if !self.was_read {
            self.early.insert(name);
        }
        self.unsaved_since.get_or_insert(now);
        if self.saving == Some(Saving::Done) {
            self.saving = None;
        }
    }

    /// Does what is due.
    pub fn work(&mut self, disks: &mut impl Disks, now: Duration) {
        let limit = *self.since.get_or_insert(now) + PATIENCE;
        if let Some(Some(files)) = self.files {
            while self.open.is_none()
                && let Some(place) = self
                    .disks
                    .iter()
                    .rposition(|waiting| waiting.attempt.due <= now)
            {
                let waiting = self.disks.remove(place);
                self.open(disks, files, waiting, now);
            }
            self.save_report(disks, files, now);
            if let Some(open) = &self.open {
                let disk = disks.disk(open.disk, open.blocks);
                let line = self.key_file.work(disk, files.start, now);
                self.notes.extend(line);
                match self.photos.other(open.is_inside) {
                    Some(other) => {
                        let disk = disks.disk(other.disk, other.blocks);
                        self.photos.work(disk, other.start);
                    }
                    None => {
                        let disk = disks.disk(open.disk, open.blocks);
                        self.photos.work(disk, files.start);
                    }
                }
                let disk = disks.disk(open.disk, open.blocks);
                let line = self.views.work(disk, files, now);
                self.notes.extend(line);
                let disk = disks.disk(open.disk, open.blocks);
                let line = self.versions.work(disk, files.start, now);
                self.notes.extend(line.map(String::from));
                let disk = disks.disk(open.disk, open.blocks);
                let lines = self.device_files.work(disk, files.start, &files.id, now);
                self.notes.extend(lines.into_iter().map(String::from));
                let disk = disks.disk(open.disk, open.blocks);
                let line = self.restart.work(disk, files.start, &files.id, now);
                self.notes.extend(line.map(String::from));
                let disk = disks.disk(open.disk, open.blocks);
                let line = self.task_file.work(disk, files.start, &files.id, now);
                self.notes.extend(line.map(String::from));
                let disk = disks.disk(open.disk, open.blocks);
                self.firmware.work(disk, files.start, now);
            }
        }
        let no_more = self.was_read || self.files == Some(None) || now >= limit;
        if no_more && self.open.is_none() {
            self.key_file.no_stick();
            self.photos.no_stick();
            self.views.no_stick();
            self.versions.no_stick();
            self.device_files.no_stick();
            self.restart.no_stick();
            self.task_file.no_stick();
            self.firmware.no_stick();
        }
        if no_more && !self.is_all_sent {
            self.is_all_sent = true;
            self.events.push(SettingsEvent::AllSent);
        }
        if self.told_report_saved != self.is_report_saved {
            self.told_report_saved = self.is_report_saved;
            self.events
                .push(SettingsEvent::ReportSaved(self.is_report_saved));
        }
        let Some(since) = self.unsaved_since else {
            return;
        };
        if let Some(open) = &self.open {
            if now >= open.attempt.due.max(since + DELAY) {
                self.save(disks, now);
            }
        } else if self.files == Some(None) || now >= since + PATIENCE {
            self.tell(Saving::Fails);
        }
    }

    /// Looks what is on one new disk. Settings are more urgent and come between.
    pub fn look_around(&mut self, disks: &mut impl Disks, now: Duration) {
        let mut unknown = self.unknown.iter();
        let Some(due) = unknown.position(|(_, waiting)| waiting.attempt.due <= now) else {
            return;
        };
        let (name, waiting) = self.unknown.remove(due);
        let Waiting { disk, blocks, .. } = waiting;
        let mut device = disks.disk(disk, blocks);
        let layout = partitions::read(&mut device, blocks);
        let bytes = blocks.saturating_mul(BLOCK as u64);
        let content = layout
            .as_ref()
            .and_then(|layout| content::judge(&mut device, blocks, layout));
        let is_outside = waiting.inside.is_none() && content.is_some();
        let keys = layout.as_ref().filter(|_| is_outside);
        let keys = keys.and_then(|layout| other_keys::find(&mut device, &layout.partitions));
        let photos = layout.as_ref().filter(|_| is_outside);
        let photos = photos.and_then(|layout| photos::find(&mut device, &layout.partitions));
        if let Some(layout) = layout.as_ref().filter(|_| is_outside) {
            let starts = partitions::starts(&layout.partitions);
            self.own_files.found(disk, blocks, &mut device, starts);
        }
        drop(device);
        if content.is_none()
            && let Some(attempt) = waiting.attempt.next(now)
        {
            self.unknown.push((name, Waiting { attempt, ..waiting }));
            return;
        }
        if let Some(inside) = waiting.inside.filter(|_| waiting.read_only)
            && let Some(layout) = &layout
        {
            let chosen = ChosenDisk {
                number: inside.number,
                bytes,
                name: name.clone(),
            };
            self.start_disk.add(disk, chosen, &layout.partitions);
        }
        let about = match layout {
            Some(layout) => partitions::describe(&layout, blocks),
            None => format!("{}, cannot be read", partitions::size(blocks)),
        };
        self.note(format!("disk {disk}: {about}"));
        self.found.push(ToManager::Disk {
            number: disk,
            name: name.clone(),
            about: about.clone(),
        });
        let info = DiskInfo {
            number: disk,
            name,
            bytes,
            content: content.unwrap_or(DiskContent::Unknown),
            about,
            is_start: self.start == Some(disk),
            inside: waiting.inside,
        };
        self.events.push(SettingsEvent::Disk(info.clone()));
        self.known.insert(disk, info);
        self.other_keys.found(disk, keys);
        if let Some(start) = photos {
            let place = Place {
                disk,
                blocks,
                start,
            };
            let is_inside = self.is_inside();
            self.photos.found(place, is_inside);
        }
    }

    pub fn photos_request(&mut self, request: PhotosRequest) {
        self.photos.request(request);
    }

    /// For the analysis, one after the other.
    pub fn next_photos_event(&mut self) -> Option<PhotosEvent> {
        self.photos.next_event()
    }

    pub fn own_files_connected(&mut self) {
        self.own_files.user_connected();
    }

    pub fn own_files_request(&mut self, request: OwnFilesRequest) {
        self.own_files.request(request);
    }

    /// For the program, one after the other.
    pub fn next_own_files_event(&mut self) -> Option<OwnFilesEvent> {
        self.own_files.next_event()
    }

    pub fn player_connected(&mut self) {
        self.own_files.player_connected();
    }

    pub fn open_file_request(&mut self, request: OpenFileRequest) {
        self.own_files.player_request(request);
    }

    /// For the player, one after the other.
    pub fn next_open_file_answer(
        &mut self,
        disks: &mut impl Disks,
        now: Duration,
    ) -> Option<OpenFileAnswer> {
        self.own_files.read(disks, now);
        self.own_files.next_answer()
    }

    /// Does a small part of the search. A disk that is new comes first.
    pub fn search_own_files(&mut self, disks: &mut impl Disks, now: Duration) {
        self.own_files.search(disks, now);
    }

    pub fn views_connected(&mut self) {
        self.views.connected();
    }

    pub fn views_request(&mut self, request: ViewsRequest) {
        self.views.request(request);
    }

    /// No more follow while the user of this service cannot take them.
    pub fn take_views_events(&mut self, can_send: bool) -> Vec<ViewsEvent> {
        self.views.take_events(can_send)
    }

    pub fn devices_connected(&mut self) {
        self.device_files.user_connected();
        self.firmware.forget();
    }

    pub fn device_list_request(&mut self, request: DeviceListRequest) {
        match request {
            DeviceListRequest::Save { data, last } => self.device_files.save_list(data, last),
            DeviceListRequest::Firmware { chip, start } => self.firmware.request(chip, start),
            DeviceListRequest::SaveAutomation { data, last } => {
                self.device_files.save_automation(data, last);
            }
            DeviceListRequest::ConfirmAutomation(number) => {
                self.device_files.confirm_automation(number);
            }
            DeviceListRequest::SaveUnit { data, last } => self.device_files.save_unit(data, last),
        }
    }

    /// For the cell `devices`, one after the other.
    pub fn next_device_list_event(&mut self) -> Option<DeviceListEvent> {
        let event = self.device_files.next_event();
        event.or_else(|| self.firmware.take_event())
    }

    pub fn tasks_connected(&mut self) {
        self.task_file.user_connected();
    }

    pub fn task_file_request(&mut self, request: TaskFileRequest) {
        self.task_file.request(request);
    }

    /// For the cell `tasks`, one after the other.
    pub fn next_task_file_event(&mut self) -> Option<TaskFileEvent> {
        self.task_file.next_event()
    }

    /// Its number and its blocks, `None` until its files are open.
    pub fn start_disk(&self) -> Option<(u32, u64)> {
        self.open.as_ref().map(|open| (open.disk, open.blocks))
    }

    pub fn library_connected(&mut self) {
        self.models.library_connected();
    }

    pub fn running_model(&mut self, model: RunningModel) {
        self.models.running(model);
    }

    /// For the library.
    pub fn take_model_events(&mut self) -> Vec<ModelFilesEvent> {
        self.models.take_events()
    }

    /// Whether [`Storage::model_request`] can take the next one now.
    pub fn takes_model_requests(&self) -> bool {
        self.models.is_ready() && (!self.models.is_closed() || self.is_all_sent)
    }

    pub fn model_request(&mut self, request: ModelFilesRequest, disks: &mut impl Disks) {
        let (models, home) = self.home(disks);
        models.request(request, home);
        let wanted = self.models.take_wanted();
        let wanted = wanted.map(|id| ToManager::RunModel { id });
        self.found.extend(wanted);
    }

    /// The cell that runs the model is there, perhaps again.
    pub fn model_connected(&mut self) {
        self.model_reader = ModelReader::default();
    }

    pub fn model_file_request(&mut self, request: ModelFileRequest) {
        self.model_reader.request(request);
    }

    /// Reads a part of the model that runs. Without the stick it waits.
    pub fn read_model(&mut self, disks: &mut impl Disks, now: Duration) -> Option<Answer> {
        let mut reader = core::mem::take(&mut self.model_reader);
        let (models, home) = self.home(disks);
        let answer = home.and_then(|mut home| reader.work(&mut home, models.running_id(), now));
        self.model_reader = reader;
        answer
    }

    /// Does a small part of the work on the files with models.
    pub fn work_on_models(&mut self, disks: &mut impl Disks, now: Duration, can_send: bool) {
        let is_due = self.model_deadline(can_send).is_some_and(|due| due <= now);
        match self.home(disks) {
            (models, Some(mut home)) if is_due => models.step(&mut home, now),
            (models, None) => models.close(),
            _ => {}
        }
        self.tell_of_keys();
    }

    pub fn model_deadline(&self, can_send: bool) -> Option<Duration> {
        self.models.due(can_send)
    }

    fn home<'a, D: Disks>(
        &'a mut self,
        disks: &'a mut D,
    ) -> (&'a mut Models, Option<Home<'a, D::Disk<'a>>>) {
        let start = self.files.flatten().map(|files| files.start);
        let home = self.open.as_mut().zip(start).map(|(open, start)| Home {
            disk: disks.disk(open.disk, open.blocks),
            blocks: open.blocks,
            start,
            file: &mut open.file,
            settings: &self.settings,
            own: &mut self.own,
        });
        (&mut self.models, home)
    }

    pub fn deadline(&self) -> Option<Duration> {
        let since = self.unsaved_since;
        let (settings, other) = match &self.open {
            Some(open) => (
                since.map(|since| open.attempt.due.max(since + DELAY)),
                self.report.as_ref().and(self.report_attempt),
            ),
            None => (
                since
                    .filter(|_| self.saving != Some(Saving::Fails))
                    .map(|since| since + PATIENCE),
                self.disks
                    .iter()
                    .filter(|_| matches!(self.files, Some(Some(_))))
                    .map(|waiting| waiting.attempt)
                    .min_by_key(|attempt| attempt.due),
            ),
        };
        let other = other.map(|attempt| attempt.due);
        let limit = self.since.filter(|_| !self.is_all_sent);
        let limit = limit.map(|since| since + PATIENCE);
        let unknown = self.unknown.iter().map(|(_, waiting)| waiting.attempt.due);
        let files = [
            self.key_file.due(),
            self.photos.is_due().then_some(Duration::ZERO),
            self.views.due(),
            self.versions.due(),
            self.device_files.due(),
            self.restart.due(),
            self.task_file.due(),
            self.firmware.due(),
            self.model_reader.due(),
        ];
        let files = files.into_iter().flatten().filter(|_| self.open.is_some());
        let all = settings.into_iter().chain(other).chain(limit).chain(files);
        all.chain(unknown).chain(self.own_files.due()).min()
    }

    fn open(&mut self, disks: &mut impl Disks, files: SavedFiles, waiting: Waiting, now: Duration) {
        let Waiting {
            disk,
            blocks,
            attempt,
            inside,
            ..
        } = waiting;
        let mut watched = Watched {
            disk: disks.disk(disk, blocks),
            has_failed: false,
        };
        let file = SavedFile::open(&mut watched, files.start, &files.id, SETTINGS);
        // Without one half, the other could be the older one.
        if watched.has_failed
            && let Some(attempt) = attempt.next(now)
        {
            self.note(format!("disk {disk} cannot be read"));
            self.disks.push(Waiting { attempt, ..waiting });
            return;
        }
        let Some(file) = file else {
            self.note(format!("disk {disk} is another one"));
            return;
        };
        if !self.was_read {
            for (name, value) in read(file.content()) {
                if !self.early.contains(&name) {
                    self.settings.insert(name, value);
                }
            }
            self.was_read = true;
            self.early.clear();
            self.tell_all();
        }
        self.own = read_own(file.content());
        self.models.open();
        self.note(format!(
            "found {} settings on disk {disk}",
            self.settings.len()
        ));
        if file.content() != write(&self.settings, &self.own) {
            self.unsaved_since.get_or_insert(now);
        }
        self.start = Some(disk);
        if let Some(info) = self.known.get_mut(&disk).filter(|info| !info.is_start) {
            info.is_start = true;
            self.events.push(SettingsEvent::Disk(info.clone()));
        }
        self.open = Some(OpenFile {
            disk,
            blocks,
            is_inside: inside.is_some(),
            file,
            attempt: Attempt::default(),
        });
        self.key_file.read_again();
        self.views.stick_is_new();
        self.versions.stick_is_new();
        self.device_files.stick_opened();
        self.restart.stick_is_new();
        self.task_file.stick_opened();
        self.firmware.forget();
        self.report_is_new();
    }

    fn save_report(&mut self, disks: &mut impl Disks, files: SavedFiles, now: Duration) {
        let (Some(open), Some(text)) = (&self.open, &self.report) else {
            return;
        };
        let Some(attempt) = self.report_attempt.take_if(|attempt| attempt.due <= now) else {
            return;
        };
        if self.reports >= MAX_REPORTS {
            self.note("the hardware report changes too often".into());
            return;
        }
        let mut disk = disks.disk(open.disk, open.blocks);
        match report::save(&mut disk, files.start, text) {
            Ok(written) => {
                self.reports += u32::from(written > 0);
                self.is_report_saved = true;
                self.note("saved the hardware report".into());
            }
            Err(reason) => {
                self.report_attempt = attempt.next(now);
                self.note(format!("the hardware report {reason}"));
            }
        }
    }

    fn save(&mut self, disks: &mut impl Disks, now: Duration) {
        let Some(open) = &mut self.open else {
            return;
        };
        let content = write(&self.settings, &self.own);
        if !open.file.has(&content) {
            let mut disk = disks.disk(open.disk, open.blocks);
            if open.file.save(&mut disk, content).is_none() {
                let disk = open.disk;
                if let Some(attempt) = open.attempt.next(now) {
                    open.attempt = attempt;
                } else {
                    self.open = None;
                    self.tell(Saving::Fails);
                }
                self.note(format!("disk {disk} does not take the settings"));
                return;
            }
            open.attempt = Attempt::default();
            self.note(format!("saved {} settings", self.settings.len()));
        }
        self.unsaved_since = None;
        self.tell(Saving::Done);
    }

    fn tell(&mut self, saving: Saving) {
        if self.saving.replace(saving) != Some(saving) {
            self.events.push(SettingsEvent::Saving(saving));
        }
    }

    fn tell_all(&mut self) {
        let settings = self.settings.iter();
        self.events
            .extend(settings.map(|(name, value)| SettingsEvent::Value {
                name: name.clone(),
                value: value.clone(),
            }));
    }
}

/// A value can be empty.
fn is_setting(name: &str, value: &str) -> bool {
    let is_allowed = |byte: u8| matches!(byte, b'a'..=b'z' | b'0'..=b'9' | b'.');
    !name.is_empty()
        && name.len() <= MAX_SETTING_NAME
        && name.bytes().all(is_allowed)
        && value.len() <= MAX_SETTING_VALUE
        && !value.contains(char::is_control)
}

/// One line for each setting.
fn write(settings: &Settings, own: &Settings) -> Vec<u8> {
    let lines = settings.iter().chain(own);
    let lines = lines.flat_map(|(name, value)| [name, " ", value, "\n"]);
    lines.collect::<String>().into_bytes()
}

fn lines(content: &[u8]) -> impl Iterator<Item = (&str, &str)> {
    let text = core::str::from_utf8(content).unwrap_or_default();
    let settings = text.lines().filter_map(|line| line.split_once(' '));
    settings.filter(|(name, value)| is_setting(name, value) && !value.is_empty())
}

/// Those of the programs.
fn read(content: &[u8]) -> Settings {
    lines(content)
        .filter(|(name, _)| !is_own(name))
        .take(MAX_SETTINGS)
        .map(|(name, value)| (name.to_string(), value.to_string()))
        .collect()
}

fn read_own(content: &[u8]) -> Settings {
    let is_good = |name: &str, value: &str| {
        [NOTE, OLD_KEYS].contains(&name)
            || name == CHOICE && is_offer_id(value)
            || ModelFile::read(name, value).is_some_and(|file| is_offer_id(&file.id))
    };
    lines(content)
        .filter(|(name, value)| is_good(name, value))
        .map(|(name, value)| (name.to_string(), value.to_string()))
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        fat::tests::{KEYS, START, Stick, add_keys},
        file::tests::{ID, new_stick},
        partitions::tests::{EFI, with_gpt, with_mbr},
        report::tests::{add_file, content as report_on},
    };
    use alloc::vec;
    use evolos_protocol::{KeyFileEvent, KeyFileRequest, MAX_KEY_FILE, MAX_TEXT};
    use evolos_saved::{REPORT_HEADER, fill_report};

    const MAX_CONTENT: usize = SETTINGS.most;

    #[derive(Default)]
    struct Shelf(BTreeMap<u32, Stick>);

    impl Disks for Shelf {
        type Disk<'a> = &'a mut Stick;

        fn disk(&mut self, number: u32, _: u64) -> &mut Stick {
            self.0.get_mut(&number).unwrap()
        }
    }

    const FILES: SavedFiles = SavedFiles {
        id: ID,
        start: START,
        partition: None,
    };
    const LATER: Duration = Duration::from_secs(1);

    fn set(name: &str, value: &str) -> SettingsRequest {
        SettingsRequest::Set {
            name: name.into(),
            value: value.into(),
        }
    }

    fn value(name: &str, value: &str) -> SettingsEvent {
        SettingsEvent::Value {
            name: name.into(),
            value: value.into(),
        }
    }

    fn plugged(disk: u32) -> BlockEvent {
        BlockEvent::Disk {
            disk,
            blocks: 1 << 30,
            name: "stick".into(),
            read_only: false,
            inside: None,
        }
    }

    fn opened(shelf: &mut Shelf, disk: u32) -> Storage {
        let mut storage = Storage::default();
        storage.user_connected();
        storage.files(Some(FILES));
        storage.disk(plugged(disk));
        storage.work(shelf, Duration::ZERO);
        storage
    }

    fn started(shelf: &mut Shelf, disk: u32) -> Storage {
        let mut storage = opened(shelf, disk);
        storage.look_around(shelf, Duration::ZERO);
        storage
    }

    const ALL_SENT: SettingsEvent = SettingsEvent::AllSent;
    const DONE: SettingsEvent = SettingsEvent::Saving(Saving::Done);
    const FAILS: SettingsEvent = SettingsEvent::Saving(Saving::Fails);

    fn is_of_disk(event: &SettingsEvent) -> bool {
        matches!(
            event,
            SettingsEvent::Disk(_) | SettingsEvent::DiskGone { .. }
        )
    }

    /// Without what is said about disks.
    fn events(storage: &mut Storage) -> Vec<SettingsEvent> {
        let mut events = storage.take_events();
        events.retain(|event| !is_of_disk(event));
        events
    }

    fn disk_events(storage: &mut Storage) -> Vec<SettingsEvent> {
        let mut events = storage.take_events();
        events.retain(is_of_disk);
        events
    }

    /// Until nothing is left to do.
    fn work_on(storage: &mut Storage, shelf: &mut Shelf) -> Duration {
        let mut time = Duration::ZERO;
        for _ in 0..100 {
            storage.work(shelf, time);
            storage.look_around(shelf, time);
            let Some(due) = storage.deadline() else {
                return time;
            };
            let has_more = !storage.unknown.is_empty() || storage.views.due().is_some();
            assert!(due > time || has_more, "it never sleeps");
            time = time.max(due);
        }
        panic!("it never ends");
    }

    #[test]
    fn settings_are_there_after_a_restart() {
        let mut shelf = Shelf([(1, new_stick())].into());
        let mut storage = started(&mut shelf, 1);
        assert_eq!(events(&mut storage), [ALL_SENT]);
        storage.request(set("keyboard", "german"), Duration::ZERO);
        storage.request(set("model.1", "192.168.1.30:11434 a b"), Duration::ZERO);
        assert_eq!(storage.deadline(), Some(DELAY));
        storage.work(&mut shelf, Duration::ZERO);
        assert_eq!(shelf.0[&1].writes, 0, "more may come");
        storage.work(&mut shelf, LATER);
        assert_eq!((shelf.0[&1].writes, storage.deadline()), (1, None));
        assert_eq!(events(&mut storage), [DONE]);

        storage.request(set("keyboard", "german"), LATER);
        storage.work(&mut shelf, 2 * LATER);
        assert_eq!(shelf.0[&1].writes, 1, "nothing is new");
        assert_eq!(events(&mut storage), [DONE]);

        let mut storage = started(&mut shelf, 1);
        let saved = [
            value("keyboard", "german"),
            value("model.1", "192.168.1.30:11434 a b"),
            ALL_SENT,
        ];
        assert_eq!(events(&mut storage), saved);
        storage.user_connected();
        storage.work(&mut shelf, LATER);
        assert_eq!(events(&mut storage), saved);
        storage.request(set("keyboard", ""), Duration::ZERO);
        storage.work(&mut shelf, LATER);
        let mut storage = started(&mut shelf, 1);
        assert_eq!(events(&mut storage), saved[1..]);
    }

    #[test]
    fn early_changes_count_more_than_saved_ones() {
        let mut shelf = Shelf([(1, new_stick())].into());
        let mut storage = started(&mut shelf, 1);
        for name in ["a", "b", "c"] {
            storage.request(set(name, "old"), Duration::ZERO);
        }
        storage.work(&mut shelf, LATER);

        let mut storage = Storage::default();
        storage.request(set("a", "new"), Duration::ZERO);
        storage.request(set("b", ""), Duration::ZERO);
        storage.disk(plugged(1));
        storage.work(&mut shelf, LATER);
        assert_eq!(events(&mut storage), [], "the manager says which stick");
        storage.files(Some(FILES));
        storage.work(&mut shelf, LATER);
        let expected = [value("a", "new"), value("c", "old"), ALL_SENT, DONE];
        assert_eq!(events(&mut storage), expected);
        let mut storage = started(&mut shelf, 1);
        assert_eq!(events(&mut storage), expected[..3]);
    }

    #[test]
    fn a_stick_can_come_back() {
        let mut shelf = Shelf([(1, new_stick()), (2, Stick::default())].into());
        let mut storage = started(&mut shelf, 1);
        storage.disk(BlockEvent::Gone { disk: 1 });
        storage.disk(plugged(2));
        storage.request(set("a", "1"), Duration::ZERO);
        storage.work(&mut shelf, LATER);
        assert_eq!(events(&mut storage), [ALL_SENT]);
        storage.look_around(&mut shelf, LATER);
        assert_eq!(storage.deadline(), Some(PATIENCE));
        storage.work(&mut shelf, PATIENCE);
        assert_eq!(
            (events(&mut storage), storage.deadline()),
            ([FAILS].into(), None)
        );
        assert_eq!(shelf.0[&2].writes, 0);

        let stick = shelf.0.remove(&1).unwrap();
        shelf.0.insert(3, stick);
        storage.disk(plugged(3));
        storage.work(&mut shelf, PATIENCE);
        assert_eq!(events(&mut storage), [DONE]);
        assert_eq!(shelf.0[&3].writes, 1);
    }

    fn joined(events: Vec<KeyFileEvent>) -> Vec<u8> {
        let count = events.len();
        let parts = events.into_iter().enumerate();
        parts
            .flat_map(|(index, event)| match event {
                KeyFileEvent::Content { data, last } => {
                    assert!((1..=MAX_TEXT).contains(&data.len()));
                    assert_eq!(last, index + 1 == count);
                    data
                }
                _ => panic!("there is a file"),
            })
            .collect()
    }

    #[test]
    fn the_file_with_the_keys_is_handed_on() {
        for bytes in [1, 512, MAX_TEXT, 3000, MAX_KEY_FILE] {
            let keys: Vec<u8> = (0..bytes).map(|index| index as u8).collect();
            let mut stick = new_stick();
            add_keys(&mut stick, &keys);
            let mut shelf = Shelf([(1, stick)].into());
            let mut storage = started(&mut shelf, 1);
            assert_eq!(joined(storage.take_key_events()), keys);
            work_on(&mut storage, &mut shelf);
            assert!(storage.take_key_events().is_empty());
            storage.keys_connected();
            storage.work(&mut shelf, LATER);
            assert_eq!(joined(storage.take_key_events()), keys, "somebody new");
            assert_eq!(shelf.0[&1].writes, 0);
        }
    }

    #[test]
    fn there_may_be_no_file_with_keys() {
        let (mut empty, mut large) = (new_stick(), new_stick());
        add_keys(&mut empty, &[]);
        add_keys(&mut large, &vec![0; MAX_KEY_FILE + 1]);
        for (stick, event) in [
            (new_stick(), KeyFileEvent::Missing),
            (empty, KeyFileEvent::Missing),
            (large, KeyFileEvent::TooLarge),
        ] {
            let mut shelf = Shelf([(1, stick)].into());
            let mut storage = started(&mut shelf, 1);
            assert!(storage.take_key_events() == [event]);
        }
        let mut shelf = Shelf::default();
        let mut storage = Storage::default();
        storage.keys_connected();
        storage.work(&mut shelf, Duration::ZERO);
        assert!(storage.take_key_events().is_empty());
        assert_eq!(storage.deadline(), Some(PATIENCE));
        storage.work(&mut shelf, PATIENCE);
        assert!(storage.take_key_events() == [KeyFileEvent::Missing]);
        storage.work(&mut shelf, PATIENCE);
        assert!(storage.take_key_events().is_empty());
        storage.files(None);
        storage.keys_connected();
        storage.work(&mut shelf, PATIENCE);
        assert!(storage.take_key_events() == [KeyFileEvent::Missing]);
    }

    #[test]
    fn a_file_with_keys_that_cannot_be_read_is_tried_again() {
        let mut stick = new_stick();
        add_keys(&mut stick, KEYS);
        let mut shelf = Shelf([(1, stick)].into());
        let mut storage = started(&mut shelf, 1);
        storage.take_key_events();
        for fails_after in 0..6 {
            storage.keys_connected();
            shelf.0.get_mut(&1).unwrap().fails_after = Some(fails_after);
            storage.work(&mut shelf, LATER);
            shelf.0.get_mut(&1).unwrap().fails_after = None;
            assert!(storage.take_key_events().is_empty(), "{fails_after}");
            assert_eq!(storage.deadline(), Some(LATER + PAUSE));
            storage.work(&mut shelf, LATER + PAUSE);
            assert_eq!(joined(storage.take_key_events()), KEYS);
        }
        storage.keys_connected();
        for index in 1..=TRIES {
            assert!(storage.take_key_events().is_empty());
            shelf.0.get_mut(&1).unwrap().fails_after = Some(0);
            storage.work(&mut shelf, index * 2 * LATER);
        }
        assert!(storage.take_key_events() == [KeyFileEvent::Missing]);
        assert_eq!(storage.deadline(), None);
    }

    #[test]
    fn the_keys_stay_when_the_stick_is_pulled_out() {
        let mut stick = new_stick();
        add_keys(&mut stick, KEYS);
        let mut shelf = Shelf([(1, stick)].into());
        let mut storage = started(&mut shelf, 1);
        storage.take_key_events();
        storage.disk(BlockEvent::Gone { disk: 1 });
        storage.work(&mut shelf, LATER);
        assert!(storage.take_key_events().is_empty());
        storage.disk(plugged(1));
        storage.work(&mut shelf, LATER);
        assert_eq!(joined(storage.take_key_events()), KEYS);
    }

    #[test]
    fn views_come_back_with_the_stick() {
        let save = |storage: &mut Storage, view: &[u8]| {
            storage.views_request(ViewsRequest::Save {
                place: 2,
                data: view.into(),
                last: true,
            });
        };
        let mut stick = new_stick();
        stick.add_file(b"VIEWS   DAT", 200, &vec![0; evolos_saved::VIEWS_BYTES]);
        let mut shelf = Shelf([(1, stick)].into());
        let mut storage = started(&mut shelf, 1);
        storage.views_connected();
        work_on(&mut storage, &mut shelf);
        assert_eq!(storage.take_views_events(true), [ViewsEvent::AllSent]);
        storage.disk(BlockEvent::Gone { disk: 1 });
        save(&mut storage, b"a view");
        storage.work(&mut shelf, LATER);
        assert_eq!(storage.deadline(), None, "it waits for the stick");
        let fails = ViewsEvent::Saving(Saving::Fails);
        assert_eq!(storage.take_views_events(true), [fails]);
        storage.disk(plugged(1));
        work_on(&mut storage, &mut shelf);
        let done = ViewsEvent::Saving(Saving::Done);
        assert_eq!(storage.take_views_events(true), [done]);

        let mut storage = started(&mut shelf, 1);
        storage.views_connected();
        work_on(&mut storage, &mut shelf);
        let content = ViewsEvent::Content {
            place: 2,
            data: b"a view".into(),
            last: true,
        };
        let events = storage.take_views_events(true);
        assert_eq!(events, [content, ViewsEvent::AllSent]);
    }

    #[test]
    fn a_copy_of_the_stick_that_cannot_be_written_is_only_described() {
        let mut shelf = Shelf([(1, new_stick())].into());
        let mut storage = started(&mut shelf, 1);
        storage.request(set("a", "old"), Duration::ZERO);
        storage.work(&mut shelf, LATER);
        let copy = shelf.0[&1].clone();
        shelf.0.insert(2, copy);
        storage.request(set("a", "new"), LATER);
        storage.work(&mut shelf, 2 * LATER);

        let mut storage = Storage::default();
        storage.files(Some(FILES));
        storage.disk(BlockEvent::Disk {
            disk: 2,
            blocks: 1 << 30,
            name: "copy".into(),
            read_only: true,
            inside: None,
        });
        work_on(&mut storage, &mut shelf);
        assert_eq!(events(&mut storage), [ALL_SENT]);
        assert_eq!(storage.take_found().len(), 1);
        storage.disk(plugged(1));
        work_on(&mut storage, &mut shelf);
        assert_eq!(events(&mut storage), [value("a", "new")]);
    }

    #[test]
    fn a_stick_that_cannot_be_written_is_reported_once() {
        let mut shelf = Shelf([(1, new_stick())].into());
        let mut storage = started(&mut shelf, 1);
        shelf.0.get_mut(&1).unwrap().writes_left = Some(0);
        for name in ["a", "b"] {
            storage.request(set(name, "1"), Duration::ZERO);
            assert!(work_on(&mut storage, &mut shelf) < PATIENCE);
        }
        assert_eq!(
            (events(&mut storage), storage.deadline()),
            ([ALL_SENT, FAILS].into(), None)
        );

        let mut storage = Storage::default();
        storage.files(None);
        storage.work(&mut shelf, LATER);
        assert_eq!(events(&mut storage), [ALL_SENT], "nobody asked for it");
        storage.request(set("a", "1"), LATER);
        storage.work(&mut shelf, LATER);
        assert_eq!(events(&mut storage), [FAILS]);
    }

    #[test]
    fn a_fault_that_passes_is_forgotten() {
        let mut shelf = Shelf([(1, new_stick())].into());
        let mut storage = started(&mut shelf, 1);
        for (time, content) in [(LATER, "old"), (2 * LATER, "new")] {
            storage.request(set("a", content), Duration::ZERO);
            storage.work(&mut shelf, time);
        }
        let (mut reads, mut of_keys, mut of_devices, mut of_others) = (0, 0, 0, 0);
        loop {
            shelf.0.get_mut(&1).unwrap().fails_after = Some(reads);
            let mut storage = opened(&mut shelf, 1);
            if shelf.0.get_mut(&1).unwrap().fails_after.take().is_some() {
                break;
            }
            let all = [value("a", "new"), ALL_SENT];
            let known = events(&mut storage);
            // The file with the keys comes after the settings, then the list of
            // devices, then what a restart left, then the tasks. Only what could not
            // be read has to wait.
            let keys = storage.take_key_events();
            let no_devices = Some(DeviceListEvent::Saving(Saving::Fails));
            let devices = storage.next_device_list_event();
            if known != all {
                assert_eq!((known, of_keys), (vec![], 0), "read {reads}");
            } else if keys.is_empty() {
                // One file does not wait for the other.
                assert_eq!((&devices, of_devices), (&no_devices, 0), "read {reads}");
                of_keys += 1;
            } else if devices.is_none() {
                assert!(keys == [KeyFileEvent::Missing] && of_others == 0);
                of_devices += 1;
            } else {
                assert!(keys == [KeyFileEvent::Missing] && devices == no_devices);
                of_others += 1;
            }
            assert_eq!(work_on(&mut storage, &mut shelf), PAUSE);
            let is_first = of_keys + of_devices + of_others == 0;
            let expected = if is_first { &all[..] } else { &[] };
            assert_eq!(events(&mut storage), expected);
            let keys = storage.take_key_events();
            assert_eq!(keys.is_empty(), of_devices > 0);
            assert_eq!(devices.or(storage.next_device_list_event()), no_devices);
            reads += 1;
        }
        assert!(reads - of_keys - of_devices - of_others > 5);
        // What a restart left and the tasks, with at least two for each.
        assert!(of_keys > 1 && of_devices > 1 && of_others > 3);

        events(&mut storage);
        storage.request(set("a", "newer"), 3 * LATER);
        shelf.0.get_mut(&1).unwrap().writes_left = Some(0);
        storage.work(&mut shelf, 4 * LATER);
        assert_eq!(events(&mut storage), []);
        shelf.0.get_mut(&1).unwrap().writes_left = None;
        storage.work(&mut shelf, 4 * LATER);
        assert_eq!(events(&mut storage), [], "too early");
        storage.work(&mut shelf, 5 * LATER);
        assert_eq!(events(&mut storage), [DONE]);
    }

    #[test]
    fn the_cell_devices_has_three_files() {
        let mut shelf = Shelf([(1, device_files::tests::new_stick())].into());
        for (state, before) in [(&b"on"[..], &b""[..]), (b"off", b"on")] {
            let mut storage = Storage::default();
            storage.devices_connected();
            storage.files(Some(FILES));
            storage.disk(plugged(1));
            storage.work(&mut shelf, Duration::ZERO);
            let heard = core::iter::from_fn(|| storage.next_device_list_event());
            let expected = [
                DeviceListEvent::Content {
                    data: vec![],
                    last: true,
                },
                DeviceListEvent::Automation {
                    data: before.into(),
                    last: true,
                },
                DeviceListEvent::Unit {
                    data: before.into(),
                    last: true,
                },
            ];
            assert_eq!(heard.collect::<Vec<_>>(), expected);
            let notes = storage.take_notes();
            assert!(
                notes
                    .iter()
                    .any(|note| note == "read the state of automation")
            );
            let (data, last) = (Vec::from(state), true);
            let request = DeviceListRequest::SaveUnit {
                data: data.clone(),
                last,
            };
            storage.device_list_request(request);
            storage.device_list_request(DeviceListRequest::SaveAutomation { data, last });
            storage.device_list_request(DeviceListRequest::ConfirmAutomation(7));
            work_on(&mut storage, &mut shelf);
            let done = DeviceListEvent::SavingAutomation(Saving::Done);
            assert_eq!(storage.next_device_list_event(), Some(done));
            let confirmed = DeviceListEvent::AutomationConfirmed(7);
            assert_eq!(storage.next_device_list_event(), Some(confirmed));
            let done = DeviceListEvent::SavingUnit(Saving::Done);
            assert_eq!(storage.next_device_list_event(), Some(done));
            let notes = storage.take_notes();
            assert!(
                notes
                    .iter()
                    .any(|note| note == "saved the state of automation")
            );
        }
    }

    /// The cell `keys` brings it and gets it back, and the chat can say before that
    /// whether this works.
    #[test]
    fn the_wifi_for_the_next_start_comes_from_the_keys_and_goes_back_to_them() {
        use restart::tests::{home, is_on, with_file};
        let mut shelf = Shelf([(1, with_file(new_stick()))].into());
        for before in [None, Some(home())] {
            let mut storage = started(&mut shelf, 1);
            assert!(!is_on(&shelf.0[&1]), "it is used up");
            let keeps = SettingsEvent::KeepsWifi(true);
            assert_eq!(events(&mut storage), [ALL_SENT, keeps.clone()]);
            storage.user_connected();
            assert_eq!(events(&mut storage), [keeps]);
            // Nobody listens yet.
            storage.take_key_events();
            storage.keys_connected();
            storage.work(&mut shelf, LATER);
            let expected = before.map(KeyFileEvent::AfterRestart);
            let mut heard = storage.take_key_events();
            heard.retain(|event| *event != KeyFileEvent::Missing);
            assert!(heard == Vec::from_iter(expected));

            storage.take_found();
            storage.key_request(KeyFileRequest::ForRestart(Some(home())));
            assert_eq!(storage.take_found(), []);
            storage.work(&mut shelf, LATER);
            assert_eq!(storage.take_found(), [ToManager::WifiKept]);
            assert!(is_on(&shelf.0[&1]));
            let notes = storage.take_notes().concat();
            assert!(!notes.contains("Home") && !notes.contains("password"));

            assert_eq!(events(&mut storage), [ALL_SENT]);
            storage.disk(BlockEvent::Gone { disk: 1 });
            let gone = SettingsEvent::KeepsWifi(false);
            assert_eq!(events(&mut storage), [gone]);
        }
    }

    #[test]
    fn a_stick_from_before_can_keep_no_wifi() {
        let mut shelf = Shelf([(1, new_stick())].into());
        let mut storage = started(&mut shelf, 1);
        assert_eq!(events(&mut storage), [ALL_SENT]);
        let home = restart::tests::home();
        for files in [Some(FILES), None] {
            storage.files(files);
            storage.key_request(KeyFileRequest::ForRestart(Some(home.clone())));
            storage.work(&mut shelf, LATER);
            assert!(storage.take_found().contains(&ToManager::WifiKept));
            storage = Storage::default();
        }
        assert_eq!(shelf.0[&1].writes, 0);
    }

    #[test]
    fn the_report_gets_another_try() {
        let mut stick = new_stick();
        add_file(&mut stick);
        stick.writes_left = Some(0);
        let mut shelf = Shelf([(1, stick)].into());
        let mut storage = started(&mut shelf, 1);
        storage.report(format!("{REPORT_HEADER}one\n"));
        storage.work(&mut shelf, Duration::ZERO);
        assert_eq!(events(&mut storage), [ALL_SENT]);
        shelf.0.get_mut(&1).unwrap().writes_left = None;
        assert_eq!(work_on(&mut storage, &mut shelf), PAUSE);
        assert_eq!(events(&mut storage), [SettingsEvent::ReportSaved(true)]);

        shelf.0.get_mut(&1).unwrap().writes_left = Some(0);
        storage.report(format!("{REPORT_HEADER}two\n"));
        assert_eq!(work_on(&mut storage, &mut shelf), (TRIES - 1) * PAUSE);
        assert_eq!(events(&mut storage), [SettingsEvent::ReportSaved(false)]);
    }

    #[test]
    fn the_hardware_report_is_saved() {
        let report = |number: u32| format!("{REPORT_HEADER}device {number}\n");
        let mut stick = new_stick();
        add_file(&mut stick);
        let other = stick.clone();
        let mut shelf = Shelf([(1, stick), (2, new_stick()), (3, other)].into());
        let mut storage = Storage::default();
        storage.files(Some(FILES));
        storage.report(report(1));
        storage.work(&mut shelf, Duration::ZERO);
        storage.disk(plugged(1));
        for _ in 0..3 {
            storage.work(&mut shelf, Duration::ZERO);
        }
        storage.look_around(&mut shelf, Duration::ZERO);
        assert_eq!(report_on(&shelf.0[&1]), fill_report(&report(1)).unwrap());
        assert_eq!((shelf.0[&1].writes, storage.deadline()), (1, None));
        let is_saved = |is_saved| [SettingsEvent::ReportSaved(is_saved)];
        assert_eq!(events(&mut storage)[1..], is_saved(true));
        storage.user_connected();
        storage.work(&mut shelf, Duration::ZERO);
        assert_eq!(events(&mut storage)[1..], is_saved(true));

        for (disk, expected) in [(2, false), (3, true)] {
            storage.disk(BlockEvent::Gone { disk: 1 });
            storage.disk(BlockEvent::Gone { disk: 2 });
            storage.disk(plugged(disk));
            work_on(&mut storage, &mut shelf);
            assert_eq!(events(&mut storage), is_saved(expected));
        }
        assert_eq!(shelf.0[&2].writes, 0, "from an older version");
        assert_eq!(report_on(&shelf.0[&3]), fill_report(&report(1)).unwrap());

        for number in 0..2 * MAX_REPORTS {
            storage.report(report(number));
            storage.work(&mut shelf, Duration::ZERO);
        }
        assert_eq!(shelf.0[&3].writes, MAX_REPORTS as usize - 1);
        assert_eq!(events(&mut storage), is_saved(false));
        storage.request(set("a", "1"), Duration::ZERO);
        storage.work(&mut shelf, LATER);
        assert_eq!(events(&mut storage), [DONE], "settings still work");
    }

    #[test]
    fn only_the_disk_inside_that_evolos_started_from_is_opened() {
        let entries = [(EFI, START, START + 9)];
        let inner = |disk, read_only| BlockEvent::Disk {
            disk,
            blocks: 1 << 30,
            name: "inner".into(),
            read_only,
            inside: Some(InnerDisk {
                number: disk + 10,
                block: 512,
            }),
        };
        let wants_to_open = |partition, disks: &[u32]| {
            let copies = disks.iter().map(|&disk| (disk, with_gpt(1, 128, &entries)));
            let mut shelf = Shelf(copies.collect());
            let mut storage = Storage::default();
            storage.files(Some(SavedFiles { partition, ..FILES }));
            disks
                .iter()
                .for_each(|&disk| storage.disk(inner(disk, true)));
            assert!(storage.take_found().is_empty());
            work_on(&mut storage, &mut shelf);
            let mut found = storage.take_found();
            found.retain(|message| matches!(message, ToManager::OpenStart(_)));
            assert!(shelf.0.values().all(|disk| disk.writes == 0));
            found
        };
        let expected = ToManager::OpenStart(ChosenDisk {
            number: 11,
            bytes: 512 << 30,
            name: "inner".into(),
        });
        assert_eq!(wants_to_open(Some([0xAB; 16]), &[1]), [expected]);
        assert_eq!(wants_to_open(Some([0xAB; 16]), &[1, 2]), [], "a copy");
        assert_eq!(wants_to_open(Some([0xAC; 16]), &[1]), []);
        assert_eq!(wants_to_open(None, &[1]), [], "started from a stick");

        // After the manager opened it, it is like a stick.
        let mut shelf = Shelf([(3, new_stick())].into());
        let mut storage = opened(&mut shelf, 3);
        storage.disk(BlockEvent::Gone { disk: 3 });
        shelf.0.insert(4, new_stick());
        storage.disk(inner(4, false));
        storage.request(set("a", "1"), Duration::ZERO);
        work_on(&mut storage, &mut shelf);
        assert_eq!(shelf.0[&4].writes, 1);
    }

    #[test]
    fn a_new_version_goes_only_to_the_disk_that_evolos_started_from() {
        use crate::versions::tests::{part, with_places};
        let foreign = with_places(fat::tests::stick(SETTINGS.bytes() as u32));
        let started = with_places(new_stick());
        let mut shelf = Shelf([(1, foreign.clone()), (2, started), (3, foreign)].into());
        let mut storage = Storage::default();
        storage.files(Some(SavedFiles {
            partition: Some([0xAB; 16]),
            ..FILES
        }));
        storage.disk(plugged(1));
        storage.disk(BlockEvent::Disk {
            disk: 2,
            blocks: 1 << 30,
            name: "inner".into(),
            read_only: false,
            inside: Some(InnerDisk {
                number: 12,
                block: 512,
            }),
        });
        storage.disk(plugged(3));
        work_on(&mut storage, &mut shelf);
        storage.store(part(0, &[1; 5000]));
        work_on(&mut storage, &mut shelf);
        let writes = [1, 2, 3].map(|disk| shelf.0[&disk].writes);
        assert!(writes[1] > 0 && writes[0] + writes[2] == 0, "{writes:?}");
    }

    #[test]
    fn the_manager_hears_what_is_on_the_disks() {
        let mut shelf = Shelf([(1, new_stick()), (2, with_mbr(&[(0x83, 1, 9)]))].into());
        let mut storage = started(&mut shelf, 1);
        let found = |number, about: &str| ToManager::Disk {
            number,
            name: "stick".into(),
            about: about.into(),
        };
        let first = found(1, "550 GB, no partition table");
        assert_eq!(storage.take_found(), [first]);
        shelf.0.get_mut(&2).unwrap().fails_after = Some(2);
        storage.disk(plugged(2));
        assert_eq!(work_on(&mut storage, &mut shelf), PAUSE);
        let second = found(2, "550 GB, MBR, Linux 1 MB");
        assert_eq!(storage.take_found(), [second]);

        for number in [3, 4] {
            shelf.0.insert(number, Stick::default());
            storage.disk(plugged(number));
        }
        storage.disk(BlockEvent::Gone { disk: 3 });
        for _ in 0..TRIES {
            shelf.0.get_mut(&4).unwrap().fails_after = Some(0);
            let due = storage.deadline().unwrap();
            storage.look_around(&mut shelf, due);
        }
        let gone = ToManager::DiskGone { number: 3 };
        let broken = found(4, "550 GB, cannot be read");
        assert_eq!(storage.take_found(), [gone, broken]);
    }

    #[test]
    fn the_user_hears_what_is_on_the_disks() {
        let info = |number, content, about: &str, is_start| {
            SettingsEvent::Disk(DiskInfo {
                number,
                name: "stick".into(),
                bytes: 512 << 30,
                content,
                about: about.into(),
                is_start,
                inside: None,
            })
        };
        let linux = info(2, DiskContent::Linux, "550 GB, MBR, Linux 1 MB", false);
        let empty = info(3, DiskContent::Empty, "550 GB, no partition table", false);
        let unknown = info(4, DiskContent::Unknown, "550 GB, cannot be read", false);
        let start = info(1, DiskContent::Data, "550 GB, no partition table", true);
        let other = with_mbr(&[(0x83, 1, 9)]);
        let mut shelf = Shelf([(1, new_stick()), (2, other), (3, Stick::default())].into());
        let mut storage = started(&mut shelf, 1);
        assert!(disk_events(&mut storage).contains(&start));
        storage.disk(plugged(2));
        storage.disk(plugged(3));
        work_on(&mut storage, &mut shelf);
        let events = disk_events(&mut storage);
        assert_eq!(events, [linux.clone(), empty.clone()]);
        storage.disk(BlockEvent::Gone { disk: 2 });
        storage.disk(BlockEvent::Gone { disk: 9 });
        let gone = |number| SettingsEvent::DiskGone { number };
        assert_eq!(disk_events(&mut storage), [gone(2)]);

        shelf.0.insert(4, Stick::default());
        storage.disk(plugged(4));
        for _ in 0..TRIES {
            assert_eq!(disk_events(&mut storage), []);
            shelf.0.get_mut(&4).unwrap().fails_after = Some(0);
            let due = storage.deadline().unwrap();
            storage.look_around(&mut shelf, due);
        }
        assert!(disk_events(&mut storage).contains(&unknown));
        storage.user_connected();
        assert_eq!(disk_events(&mut storage), [start.clone(), empty, unknown]);

        // It was looked at before the manager said which one it is.
        let mut storage = Storage::default();
        storage.disk(plugged(1));
        storage.look_around(&mut shelf, Duration::ZERO);
        let not_yet = info(1, DiskContent::Data, "550 GB, no partition table", false);
        assert_eq!(disk_events(&mut storage), [not_yet]);
        storage.files(Some(FILES));
        storage.work(&mut shelf, Duration::ZERO);
        assert_eq!(disk_events(&mut storage), [start]);

        for number in 5..5 + 2 * MAX_DISKS as u32 {
            shelf.0.insert(number, with_mbr(&[(0x83, 1, 9)]));
            storage.disk(plugged(number));
            storage.look_around(&mut shelf, Duration::ZERO);
        }
        assert_eq!(disk_events(&mut storage).len(), MAX_DISKS - 1);
    }

    #[test]
    fn the_user_always_hears_that_all_is_sent() {
        let mut shelf = Shelf([(1, new_stick()), (2, Stick::default())].into());
        // The manager is silent, there is no stick, and only another one.
        for (files, disk) in [(None, 1), (Some(FILES), 0), (Some(FILES), 2)] {
            let mut storage = Storage::default();
            storage.user_connected();
            if files.is_some() {
                storage.files(files);
            }
            if disk != 0 {
                storage.disk(plugged(disk));
            }
            storage.work(&mut shelf, LATER);
            storage.look_around(&mut shelf, LATER);
            assert_eq!(events(&mut storage), []);
            assert_eq!(storage.deadline(), Some(LATER + PATIENCE));
            storage.work(&mut shelf, LATER + PATIENCE);
            assert_eq!(events(&mut storage), [ALL_SENT]);
            assert_eq!(storage.deadline(), None);
            storage.work(&mut shelf, 2 * PATIENCE);
            assert_eq!(events(&mut storage), []);
            storage.user_connected();
            storage.work(&mut shelf, 2 * PATIENCE);
            assert_eq!(events(&mut storage), [ALL_SENT]);
        }
        let mut storage = Storage::default();
        storage.files(None);
        storage.work(&mut shelf, Duration::ZERO);
        assert_eq!(events(&mut storage), [ALL_SENT], "there is no file");
    }

    #[test]
    fn nonsense_is_refused() {
        let mut storage = Storage::default();
        let long = "a".repeat(MAX_SETTING_VALUE + 1);
        for (name, value) in [
            ("", "1"),
            ("A", "1"),
            ("a b", "1"),
            ("a\nb", "1"),
            ("a", "1\nb 2"),
            ("a", &long),
            (&long[..MAX_SETTING_NAME + 1], "1"),
        ] {
            storage.request(set(name, value), Duration::ZERO);
        }
        assert_eq!((storage.settings.len(), storage.deadline()), (0, None));
        for number in 0..1000 {
            let name = alloc::format!("{number:032}");
            let value = &long[1..];
            storage.request(set(&name, value), Duration::ZERO);
        }
        let content = write(&storage.settings, &storage.own);
        assert!(storage.settings.len() == MAX_SETTINGS && content.len() <= MAX_CONTENT);
        assert_eq!(read(&content), storage.settings);

        assert_eq!(read(b"\xFF\xFE"), BTreeMap::new());
        let read = read(b"a\nB 1\n 2\nc \nd 4\n");
        assert_eq!(read, [("d".into(), "4".into())].into());
    }
}
