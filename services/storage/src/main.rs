//! Holds no right to hardware. The drivers lend it the disks.
#![no_std]
#![no_main]

extern crate alloc;

mod lending;

use alloc::{collections::VecDeque, vec::Vec};
use core::time::Duration;
use evolos_cell::{
    Handle, Registers,
    api::{Error, Rights},
    log, now, wait,
};
use evolos_protocol::{
    BLOCK, BlockEvent, BlockRequest, DeviceListEvent, DeviceListRequest, FromManager, KeyFileEvent,
    KeyFileRequest, Link, MANAGER, MANY_BLOCKS, ModelFileEvent, ModelFileRequest, ModelFilesEvent,
    ModelFilesRequest, OpenFileEvent, OpenFileRequest, OwnFilesEvent, OwnFilesRequest, PIECE,
    PhotosEvent, PhotosRequest, ROUND, Service, SettingsEvent, SettingsRequest, StoreRequest,
    TaskFileEvent, TaskFileRequest, TextJoin, ToManager, VERSION, ViewsEvent, ViewsRequest,
};
use evolos_storage::{Answer, Disks, Job, OpenFileAnswer, Storage, fat::Disk, numbers::Numbers};

use lending::Lending;

evolos_cell::main!(main, heap: 32 << 20);

/// The driver gives up earlier than this.
const LONGEST: Duration = Duration::from_secs(60);
/// More only comes from a driver that has gone mad.
const MAX_NEWS: usize = 256;
const RETRY: Duration = Duration::from_millis(1);

struct Driver {
    id: usize,
    link: Link<BlockRequest, BlockEvent>,
    shared: Sharing,
}

/// The memory for requests with many blocks.
#[derive(Clone, Copy)]
enum Sharing {
    Untried,
    Refused,
    Works(Registers<'static>),
}

#[derive(Default)]
struct Blocks {
    drivers: Vec<Driver>,
    last_driver: usize,
    numbers: Numbers,
    /// Came while waiting for an answer.
    news: VecDeque<BlockEvent>,
}

type User = Option<Link<SettingsEvent, SettingsRequest>>;
type Library = Option<Link<ModelFilesEvent, ModelFilesRequest>>;
type Keys = Option<Link<KeyFileEvent, KeyFileRequest>>;
type Photos = Option<Link<PhotosEvent, PhotosRequest>>;
type Views = Option<Link<ViewsEvent, ViewsRequest>>;
type Devices = Option<Link<DeviceListEvent, DeviceListRequest>>;
type Tasks = Option<Link<TaskFileEvent, TaskFileRequest>>;
type Model = Option<Link<ModelFileEvent, ModelFileRequest>>;
type OwnFiles = Option<Link<OwnFilesEvent, OwnFilesRequest>>;
/// It can only read the file that a person opened.
type Player = Option<Link<OpenFileEvent, OpenFileRequest>>;

/// The cells that this one serves.
#[derive(Default)]
struct Served {
    user: User,
    library: Library,
    keys: Keys,
    photos: Photos,
    views: Views,
    devices: Devices,
    tasks: Tasks,
    model: Model,
    installer: Option<Lending>,
    own_files: OwnFiles,
    player: Player,
}

/// Carries the parts of a file to another cell, which can only read.
struct Window {
    memory: Handle,
    place: Registers<'static>,
}

fn main() {
    let mut manager = Link::<ToManager, FromManager>::new(Handle::given(MANAGER));
    let mut served = Served::default();
    // Stays for the next model, because a cell cannot give memory back.
    let mut window: Option<Window> = None;
    let mut player_window: Option<Window> = None;
    let mut blocks = Blocks::default();
    let mut storage = Storage::default();
    let mut report = TextJoin::default();
    let mut version_window = None;
    loop {
        for _ in 0..ROUND {
            let Some((message, handle)) = manager.receive().expect("the manager is gone") else {
                break;
            };
            match (message, handle) {
                (FromManager::SavedFiles(files), _) => storage.files(files),
                (FromManager::RunningModel(model), _) => storage.running_model(model),
                (FromManager::Trial(is_on_trial), _) => storage.trial(is_on_trial),
                (FromManager::Store(StoreRequest::Window), Some(memory)) => {
                    version_window = Registers::map_to_read(&memory).ok();
                }
                (FromManager::Store(request), _) => {
                    match version_window.and_then(|window| job(request, window)) {
                        Some(job) => storage.store(job),
                        None => drop(manager.send(&ToManager::Stored(false))),
                    }
                }
                (FromManager::Hardware { text, last }, _) => {
                    if let Some(text) = report.add(&text, last) {
                        storage.report(text);
                    }
                }
                (
                    FromManager::Connect {
                        service,
                        version: VERSION,
                    },
                    Some(channel),
                ) => match service {
                    Service::Settings => {
                        served.user = Some(Link::new(channel));
                        storage.user_connected();
                    }
                    Service::ModelFiles => {
                        served.library = Some(Link::new(channel));
                        storage.library_connected();
                    }
                    Service::KeyFile => {
                        served.keys = Some(Link::new(channel));
                        storage.keys_connected();
                    }
                    Service::Photos => served.photos = Some(Link::new(channel)),
                    Service::Views => {
                        served.views = Some(Link::new(channel));
                        storage.views_connected();
                    }
                    Service::ModelFile => {
                        served.model = Some(Link::new(channel));
                        storage.model_connected();
                    }
                    Service::DeviceList => {
                        served.devices = Some(Link::new(channel));
                        storage.devices_connected();
                    }
                    Service::TaskFile => {
                        served.tasks = Some(Link::new(channel));
                        storage.tasks_connected();
                    }
                    Service::StartDisk => {
                        served.installer = Lending::new(channel, storage.start_disk()).ok();
                    }
                    Service::Blocks => blocks.add(Link::new(channel)),
                    Service::OwnFiles => {
                        served.own_files = Some(Link::new(channel));
                        storage.own_files_connected();
                    }
                    Service::OpenFile => {
                        served.player = Some(Link::new(channel));
                        storage.player_connected();
                    }
                    _ => {}
                },
                _ => {}
            }
        }
        for _ in 0..ROUND {
            match served.user.as_mut().map(Link::receive) {
                Some(Ok(Some((request, _)))) => storage.request(request, now()),
                Some(Err(_)) => served.user = None,
                _ => break,
            }
        }
        for _ in 0..ROUND {
            match served.devices.as_mut().map(Link::receive) {
                Some(Ok(Some((request, _)))) => storage.device_list_request(request),
                Some(Err(_)) => served.devices = None,
                _ => break,
            }
        }
        for _ in 0..ROUND {
            match served.tasks.as_mut().map(Link::receive) {
                Some(Ok(Some((request, _)))) => storage.task_file_request(request),
                Some(Err(_)) => served.tasks = None,
                _ => break,
            }
        }
        match served.photos.as_mut().map(Link::receive) {
            Some(Ok(Some((request, _)))) => storage.photos_request(request),
            Some(Err(_)) => served.photos = None,
            _ => {}
        }
        blocks.receive();
        for event in blocks.news.drain(..) {
            storage.disk(event);
        }
        storage.work(&mut blocks, now());
        tell(&mut served.user, &mut storage);
        storage.look_around(&mut blocks, now());
        tell(&mut served.user, &mut storage);
        hand_on(&mut served.keys, &mut storage);
        tell_photos(&mut served.photos, &mut storage);
        serve_views(&mut served.views, &mut storage);
        tell_devices(&mut served.devices, &mut storage);
        tell_tasks(&mut served.tasks, &mut storage);
        serve(&mut served.library, &mut storage, &mut blocks);
        let result = hand_out(&mut served.model, &mut window, &mut storage, &mut blocks);
        if let Err(error) = result {
            served.model = None;
            if error != Error::Closed {
                log!("the model does not get its file: {error:?}");
            }
        }
        // Each one hands on what the one before it found, or this would sleep.
        storage.search_own_files(&mut blocks, now());
        serve_own_files(&mut served.own_files, &mut storage);
        let player = &mut served.player;
        if serve_player(player, &mut player_window, &mut storage, &mut blocks).is_err() {
            served.player = None;
            storage.player_connected();
        }
        let installer = &mut served.installer;
        installer.take_if(|installer| installer.serve(&mut blocks).is_err());
        for found in storage.take_found() {
            let _ = manager.send(&found);
        }
        let _ = manager.flush();
        for note in storage.take_notes() {
            log!("{note}");
        }
        sleep(&manager, &served, &blocks, &storage);
    }
}

fn job(request: StoreRequest, window: Registers) -> Option<Job> {
    match request {
        StoreRequest::Window => None,
        StoreRequest::Part {
            place,
            start,
            bytes,
        } => {
            let bytes = usize::try_from(bytes)
                .ok()
                .filter(|bytes| *bytes <= PIECE)?;
            let words = (0..bytes).step_by(8);
            let mut data: Vec<u8> = words
                .flat_map(|place| window.read::<u64>(place).to_le_bytes())
                .collect();
            data.truncate(bytes);
            Some(Job::Part {
                place: place.into(),
                start: usize::try_from(start).ok()?,
                data,
            })
        }
        StoreRequest::Choose { base, choice } => Some(Job::Choose { base, choice }),
    }
}

fn tell(user: &mut User, storage: &mut Storage) {
    for event in storage.take_events() {
        user.take_if(|user| user.send(&event).is_err());
    }
    user.take_if(|user| user.flush().is_err());
}

fn hand_on(keys: &mut Keys, storage: &mut Storage) {
    for _ in 0..ROUND {
        match keys.as_mut().map(Link::receive) {
            Some(Ok(Some((request, _)))) => storage.key_request(request),
            Some(Err(_)) => *keys = None,
            _ => break,
        }
    }
    keys.take_if(|keys| keys.flush().is_err());
    if keys.as_ref().is_some_and(Link::is_behind) {
        return;
    }
    for event in storage.take_key_events() {
        keys.take_if(|keys| keys.send(&event).is_err());
    }
}

fn serve_views(views: &mut Views, storage: &mut Storage) {
    for _ in 0..ROUND {
        match views.as_mut().map(Link::receive) {
            Some(Ok(Some((request, _)))) => storage.views_request(request),
            Some(Err(_)) => *views = None,
            _ => break,
        }
    }
    views.take_if(|views| views.flush().is_err());
    let can_send = views.as_ref().is_some_and(|views| !views.is_behind());
    for event in storage.take_views_events(can_send) {
        views.take_if(|views| views.send(&event).is_err());
    }
}

/// As with the list of devices, a photo is much longer than the channel.
fn tell_photos(photos: &mut Photos, storage: &mut Storage) {
    photos.take_if(|photos| photos.flush().is_err());
    while let Some(link) = photos.as_mut().filter(|link| !link.is_behind())
        && let Some(event) = storage.next_photos_event()
    {
        if link.send(&event).is_err() {
            *photos = None;
        }
    }
}

/// The list can be long, so no more leaves than the channel takes.
fn tell_devices(devices: &mut Devices, storage: &mut Storage) {
    devices.take_if(|devices| devices.flush().is_err());
    while let Some(link) = devices.as_mut().filter(|link| !link.is_behind())
        && let Some(event) = storage.next_device_list_event()
    {
        if link.send(&event).is_err() {
            *devices = None;
        }
    }
}

/// As with the list of devices, no more leaves than the channel takes.
fn tell_tasks(tasks: &mut Tasks, storage: &mut Storage) {
    tasks.take_if(|tasks| tasks.flush().is_err());
    while let Some(link) = tasks.as_mut().filter(|link| !link.is_behind())
        && let Some(event) = storage.next_task_file_event()
    {
        if link.send(&event).is_err() {
            *tasks = None;
        }
    }
}

fn serve_own_files(program: &mut OwnFiles, storage: &mut Storage) {
    match program.as_mut().map(Link::receive) {
        Some(Ok(Some((request, _)))) => storage.own_files_request(request),
        Some(Err(_)) => *program = None,
        _ => {}
    }
    program.take_if(|program| program.flush().is_err());
    while let Some(link) = program.as_mut().filter(|link| !link.is_behind())
        && let Some(event) = storage.next_own_files_event()
    {
        if link.send(&event).is_err() {
            *program = None;
        }
    }
}

fn serve_player(
    player: &mut Player,
    window: &mut Option<Window>,
    storage: &mut Storage,
    blocks: &mut Blocks,
) -> Result<(), Error> {
    let Some(link) = player else {
        return Ok(());
    };
    link.flush()?;
    if let Some((request, _)) = link.receive()? {
        storage.open_file_request(request);
    }
    while !link.is_behind()
        && let Some(answer) = storage.next_open_file_answer(blocks, now())
    {
        let window = match window {
            Some(window) => &*window,
            None => window.insert(Window::new()?),
        };
        match answer {
            OpenFileAnswer::Event(event @ OpenFileEvent::Opened { .. }) => {
                let memory = window.memory.duplicate(Rights::ALL)?;
                link.give(&event, memory, Rights::READ)?;
            }
            OpenFileAnswer::Event(event) => link.send(&event)?,
            OpenFileAnswer::Part { file, at, data } => {
                fill(&window.place, &data);
                let bytes = data.len() as u32;
                link.send(&OpenFileEvent::Part { file, at, bytes })?;
            }
        }
    }
    Ok(())
}

/// Works on the files with models. Settings come first, so it does little.
fn serve(library: &mut Library, storage: &mut Storage, blocks: &mut Blocks) {
    for _ in 0..ROUND {
        if is_behind(library) || !storage.takes_model_requests() {
            break;
        }
        match library.as_mut().map(Link::receive) {
            Some(Ok(Some((request, _)))) => storage.model_request(request, blocks),
            Some(Err(_)) => *library = None,
            _ => break,
        }
    }
    storage.work_on_models(blocks, now(), !is_behind(library));
    for event in storage.take_model_events() {
        library.take_if(|library| library.send(&event).is_err());
    }
    library.take_if(|library| library.flush().is_err());
}

fn is_behind(library: &Library) -> bool {
    library.as_ref().is_some_and(Link::is_behind)
}

fn sleep(
    manager: &Link<ToManager, FromManager>,
    served: &Served,
    blocks: &Blocks,
    storage: &Storage,
) {
    let Served {
        user,
        library,
        keys,
        photos,
        views,
        devices,
        tasks,
        model,
        installer,
        own_files,
        player,
    } = served;
    let mut handles = Vec::from([manager.handle()]);
    handles.extend(user.as_ref().map(Link::handle));
    handles.extend(keys.as_ref().map(Link::handle));
    handles.extend(photos.as_ref().map(Link::handle));
    handles.extend(views.as_ref().map(Link::handle));
    handles.extend(devices.as_ref().map(Link::handle));
    handles.extend(tasks.as_ref().map(Link::handle));
    handles.extend(model.as_ref().map(Link::handle));
    handles.extend(installer.as_ref().map(Lending::handle));
    handles.extend(own_files.as_ref().map(Link::handle));
    handles.extend(player.as_ref().map(Link::handle));
    // Its requests wait in the channel until there is time for them.
    let listens = storage.takes_model_requests() && !is_behind(library);
    let library_handle = library.as_ref().filter(|_| listens).map(Link::handle);
    handles.extend(library_handle);
    handles.extend(blocks.drivers.iter().map(|driver| driver.link.handle()));
    let work = storage.model_deadline(!is_behind(library));
    let deadline = storage.deadline().into_iter().chain(work).min();
    let mut limit = deadline.map(|deadline| deadline.saturating_sub(now()));
    if !blocks.news.is_empty() {
        limit = Some(Duration::ZERO);
    } else if manager.is_behind()
        || user.as_ref().is_some_and(Link::is_behind)
        || is_behind(library)
        || keys.as_ref().is_some_and(Link::is_behind)
        || photos.as_ref().is_some_and(Link::is_behind)
        || views.as_ref().is_some_and(Link::is_behind)
        || devices.as_ref().is_some_and(Link::is_behind)
        || tasks.as_ref().is_some_and(Link::is_behind)
        || model.as_ref().is_some_and(Link::is_behind)
        || installer.as_ref().is_some_and(Lending::is_behind)
        || own_files.as_ref().is_some_and(Link::is_behind)
        || player.as_ref().is_some_and(Link::is_behind)
    {
        limit = Some(limit.map_or(RETRY, |limit| limit.min(RETRY)));
    }
    match wait(&handles, limit) {
        Ok(_) | Err(Error::TimedOut) => {}
        Err(error) => panic!("cannot wait: {error:?}"),
    }
}

/// Answers one request of the cell that runs the model.
fn hand_out(
    model: &mut Model,
    window: &mut Option<Window>,
    storage: &mut Storage,
    blocks: &mut Blocks,
) -> Result<(), Error> {
    let Some(link) = model else {
        return Ok(());
    };
    link.flush()?;
    if let Some((request, _)) = link.receive()? {
        storage.model_file_request(request);
    }
    let Some(answer) = storage.read_model(blocks, now()) else {
        return Ok(());
    };
    let window = match window {
        Some(window) => window,
        None => window.insert(Window::new()?),
    };
    match answer {
        Answer::File { bytes } => {
            let memory = window.memory.duplicate(Rights::ALL)?;
            link.give(&ModelFileEvent::File { bytes }, memory, Rights::READ)
        }
        Answer::Part(data) => {
            fill(&window.place, &data);
            link.send(&ModelFileEvent::Part(data.len() as u32))
        }
        Answer::Failed(problem) => link.send(&ModelFileEvent::Failed(problem)),
    }
}

impl Window {
    fn new() -> Result<Window, Error> {
        let memory = Handle::memory((MANY_BLOCKS * BLOCK) as u64)?;
        let place = Registers::map(&memory)?;
        Ok(Window { memory, place })
    }
}

fn fill(place: &Registers, data: &[u8]) {
    let (words, rest) = data.as_chunks();
    for (index, word) in words.iter().enumerate() {
        place.write(index * 8, u64::from_le_bytes(*word));
    }
    for (index, byte) in rest.iter().enumerate() {
        place.write(words.len() * 8 + index, *byte);
    }
}

impl Blocks {
    fn add(&mut self, link: Link<BlockRequest, BlockEvent>) {
        self.last_driver += 1;
        self.drivers.push(Driver {
            id: self.last_driver,
            link,
            shared: Sharing::Untried,
        });
    }

    fn lose(&mut self, id: usize) {
        self.drivers.retain(|driver| driver.id != id);
        self.news.extend(self.numbers.lose(id));
    }

    fn receive(&mut self) {
        let drivers: Vec<_> = self.drivers.iter().map(|driver| driver.id).collect();
        for (index, id) in drivers.into_iter().enumerate().rev() {
            for _ in 0..ROUND {
                match self.drivers[index].link.receive() {
                    Ok(Some((event, _))) => self.news.extend(self.numbers.translate(id, event)),
                    Ok(None) => break,
                    Err(_) => {
                        self.lose(id);
                        break;
                    }
                }
            }
        }
    }

    fn ask(&mut self, disk: u32, request: impl Fn(u32) -> BlockRequest) -> Option<BlockEvent> {
        let (id, disk) = self.numbers.find(disk)?;
        self.ask_driver(id, &request(disk), None)
    }

    fn ask_driver(
        &mut self,
        id: usize,
        request: &BlockRequest,
        handle: Option<Handle>,
    ) -> Option<BlockEvent> {
        let answer = self.try_ask(id, request, handle);
        if answer.is_none() {
            log!("a driver of disks does not answer");
            self.lose(id);
        }
        answer.filter(|answer| *answer != BlockEvent::Failed)
    }

    fn try_ask(
        &mut self,
        id: usize,
        request: &BlockRequest,
        handle: Option<Handle>,
    ) -> Option<BlockEvent> {
        let driver = &mut self.drivers.iter_mut().find(|it| it.id == id)?.link;
        match handle {
            Some(handle) => driver.give(request, handle, Rights::READ.union(Rights::WRITE)),
            None => driver.send(request),
        }
        .ok()?;
        let deadline = now() + LONGEST;
        loop {
            let left = deadline.checked_sub(now())?;
            if self.news.len() > MAX_NEWS {
                return None;
            }
            driver.flush().ok()?;
            match driver.receive().ok()? {
                Some((event @ (BlockEvent::Disk { .. } | BlockEvent::Gone { .. }), _)) => {
                    self.news.extend(self.numbers.translate(id, event));
                }
                Some((answer, _)) => return Some(answer),
                None => {
                    let limit = if driver.is_behind() { RETRY } else { left };
                    let _ = wait(&[driver.handle()], Some(limit));
                }
            }
        }
    }

    /// The memory shared with the driver of a disk, unless it wants none.
    fn shared(&mut self, disk: u32) -> Option<Registers<'static>> {
        let (id, _) = self.numbers.find(disk)?;
        let sharing = self.drivers.iter().find(|it| it.id == id)?.shared;
        match sharing {
            Sharing::Works(shared) => Some(shared),
            Sharing::Refused => None,
            Sharing::Untried => {
                let shared = self.share(id);
                let driver = self.drivers.iter_mut().find(|it| it.id == id)?;
                driver.shared = shared.map_or(Sharing::Refused, Sharing::Works);
                shared
            }
        }
    }

    fn share(&mut self, id: usize) -> Option<Registers<'static>> {
        let memory = Handle::memory((MANY_BLOCKS * BLOCK) as u64).ok()?;
        let shared = Registers::map(&memory).ok()?;
        let answer = self.ask_driver(id, &BlockRequest::Share, Some(memory));
        (answer == Some(BlockEvent::Done)).then_some(shared)
    }
}

struct Lent<'a> {
    blocks: &'a mut Blocks,
    disk: u32,
    size: u64,
}

impl Disks for Blocks {
    type Disk<'a> = Lent<'a>;

    fn disk(&mut self, disk: u32, size: u64) -> Lent<'_> {
        Lent {
            blocks: self,
            disk,
            size,
        }
    }
}

impl Lent<'_> {
    /// Returns `None` if the blocks are not all on the disk.
    fn count(&self, block: u64, count: usize) -> Option<u32> {
        let end = block.checked_add(count as u64)?;
        (count <= MANY_BLOCKS && end <= self.size).then_some(count as u32)
    }
}

impl Disk for Lent<'_> {
    fn read(&mut self, block: u64) -> Option<Vec<u8>> {
        if block >= self.size {
            return None;
        }
        let request = |disk| BlockRequest::Read { disk, block };
        match self.blocks.ask(self.disk, request)? {
            BlockEvent::Data(data) if data.len() == BLOCK => Some(data),
            _ => None,
        }
    }

    fn write(&mut self, block: u64, data: &[u8]) -> Option<()> {
        if block >= self.size {
            return None;
        }
        let request = |disk| BlockRequest::Write {
            disk,
            block,
            data: data.into(),
        };
        (self.blocks.ask(self.disk, request)? == BlockEvent::Done).then_some(())
    }

    fn flush(&mut self) -> Option<()> {
        let request = |disk| BlockRequest::Flush { disk };
        (self.blocks.ask(self.disk, request)? == BlockEvent::Done).then_some(())
    }

    fn read_many(&mut self, block: u64, count: usize) -> Option<Vec<u8>> {
        let Some(shared) = self.blocks.shared(self.disk) else {
            return self.read_each(block, count);
        };
        let count = self.count(block, count)?;
        let request = |disk| BlockRequest::ReadMany { disk, block, count };
        if self.blocks.ask(self.disk, request)? != BlockEvent::Done {
            return None;
        }
        let words = (0..count as usize * BLOCK).step_by(8);
        Some(
            words
                .flat_map(|place| shared.read::<u64>(place).to_le_bytes())
                .collect(),
        )
    }

    fn write_many(&mut self, block: u64, data: &[u8]) -> Option<()> {
        let Some(shared) = self.blocks.shared(self.disk) else {
            return self.write_each(block, data);
        };
        let (blocks, []) = data.as_chunks::<BLOCK>() else {
            return None;
        };
        let count = self.count(block, blocks.len())?;
        for (index, word) in data.as_chunks().0.iter().enumerate() {
            shared.write(index * 8, u64::from_le_bytes(*word));
        }
        let request = |disk| BlockRequest::WriteMany { disk, block, count };
        (self.blocks.ask(self.disk, request)? == BlockEvent::Done).then_some(())
    }
}
