//! Holds no right to hardware. The drivers lend it the disks.
#![no_std]
#![no_main]

extern crate alloc;

use alloc::{collections::VecDeque, vec::Vec};
use core::time::Duration;
use evolos_cell::{Handle, api::Error, log, now, wait};
use evolos_protocol::{
    BlockEvent, BlockRequest, FromManager, Link, MANAGER, ModelFilesEvent, ModelFilesRequest,
    ROUND, Service, SettingsEvent, SettingsRequest, TextJoin, ToManager, VERSION,
};
use evolos_storage::{Disks, Storage, fat::Disk, numbers::Numbers};

evolos_cell::main!(main, heap: 16 << 20);

/// The driver gives up earlier than this.
const LONGEST: Duration = Duration::from_secs(60);
/// More only comes from a driver that has gone mad.
const MAX_NEWS: usize = 256;
const RETRY: Duration = Duration::from_millis(10);

#[derive(Default)]
struct Blocks {
    drivers: Vec<(usize, Link<BlockRequest, BlockEvent>)>,
    last_driver: usize,
    numbers: Numbers,
    /// Came while waiting for an answer.
    news: VecDeque<BlockEvent>,
}

type User = Option<Link<SettingsEvent, SettingsRequest>>;
type Library = Option<Link<ModelFilesEvent, ModelFilesRequest>>;

fn main() {
    let mut manager = Link::<ToManager, FromManager>::new(Handle::given(MANAGER));
    let mut user: User = None;
    let mut library: Library = None;
    let mut blocks = Blocks::default();
    let mut storage = Storage::default();
    let mut report = TextJoin::default();
    loop {
        for _ in 0..ROUND {
            let Some((message, handle)) = manager.receive().expect("the manager is gone") else {
                break;
            };
            match (message, handle) {
                (FromManager::SavedFiles(files), _) => storage.files(files),
                (FromManager::RunningModel(model), _) => storage.running_model(model),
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
                        user = Some(Link::new(channel));
                        storage.user_connected();
                    }
                    Service::ModelFiles => {
                        library = Some(Link::new(channel));
                        storage.library_connected();
                    }
                    Service::Blocks => blocks.add(Link::new(channel)),
                    _ => {}
                },
                _ => {}
            }
        }
        for _ in 0..ROUND {
            match user.as_mut().map(Link::receive) {
                Some(Ok(Some((request, _)))) => storage.request(request, now()),
                Some(Err(_)) => user = None,
                _ => break,
            }
        }
        blocks.receive();
        for event in blocks.news.drain(..) {
            storage.disk(event);
        }
        storage.work(&mut blocks, now());
        tell(&mut user, &mut storage);
        storage.look_around(&mut blocks, now());
        tell(&mut user, &mut storage);
        serve(&mut library, &mut storage, &mut blocks);
        for found in storage.take_found() {
            let _ = manager.send(&found);
        }
        let _ = manager.flush();
        for note in storage.take_notes() {
            log!("{note}");
        }
        sleep(&manager, &user, &library, &blocks, &storage);
    }
}

fn tell(user: &mut User, storage: &mut Storage) {
    for event in storage.take_events() {
        user.take_if(|user| user.send(&event).is_err());
    }
    user.take_if(|user| user.flush().is_err());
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
    user: &User,
    library: &Library,
    blocks: &Blocks,
    storage: &Storage,
) {
    let mut handles = Vec::from([manager.handle()]);
    handles.extend(user.as_ref().map(Link::handle));
    // Its requests wait in the channel until there is time for them.
    let listens = storage.takes_model_requests() && !is_behind(library);
    let library_handle = library.as_ref().filter(|_| listens).map(Link::handle);
    handles.extend(library_handle);
    handles.extend(blocks.drivers.iter().map(|(_, driver)| driver.handle()));
    let work = storage.model_deadline(!is_behind(library));
    let deadline = storage.deadline().into_iter().chain(work).min();
    let mut limit = deadline.map(|deadline| deadline.saturating_sub(now()));
    if !blocks.news.is_empty() {
        limit = Some(Duration::ZERO);
    } else if manager.is_behind()
        || user.as_ref().is_some_and(Link::is_behind)
        || is_behind(library)
    {
        limit = Some(limit.map_or(RETRY, |limit| limit.min(RETRY)));
    }
    match wait(&handles, limit) {
        Ok(_) | Err(Error::TimedOut) => {}
        Err(error) => panic!("cannot wait: {error:?}"),
    }
}

impl Blocks {
    fn add(&mut self, driver: Link<BlockRequest, BlockEvent>) {
        self.last_driver += 1;
        self.drivers.push((self.last_driver, driver));
    }

    fn lose(&mut self, driver: usize) {
        self.drivers.retain(|(id, _)| *id != driver);
        self.news.extend(self.numbers.lose(driver));
    }

    fn receive(&mut self) {
        let drivers: Vec<_> = self.drivers.iter().map(|(id, _)| *id).collect();
        for (index, id) in drivers.into_iter().enumerate().rev() {
            for _ in 0..ROUND {
                match self.drivers[index].1.receive() {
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
        let answer = self.try_ask(id, &request(disk));
        if answer.is_none() {
            log!("a driver of disks does not answer");
            self.lose(id);
        }
        answer.filter(|answer| *answer != BlockEvent::Failed)
    }

    fn try_ask(&mut self, id: usize, request: &BlockRequest) -> Option<BlockEvent> {
        let mut drivers = self.drivers.iter_mut();
        let (_, driver) = drivers.find(|(driver, _)| *driver == id)?;
        driver.send(request).ok()?;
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

impl Disk for Lent<'_> {
    fn read(&mut self, block: u64) -> Option<Vec<u8>> {
        if block >= self.size {
            return None;
        }
        let request = |disk| BlockRequest::Read { disk, block };
        match self.blocks.ask(self.disk, request)? {
            BlockEvent::Data(data) if data.len() == evolos_protocol::BLOCK => Some(data),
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
}
