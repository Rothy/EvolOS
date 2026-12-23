//! Holds no right to hardware. The USB driver lends it the disks.
#![no_std]
#![no_main]

extern crate alloc;

use alloc::{collections::VecDeque, vec::Vec};
use core::time::Duration;
use evolos_cell::{Handle, api::Error, log, now, wait};
use evolos_protocol::{
    BlockEvent, BlockRequest, FromManager, Link, MANAGER, ROUND, Service, SettingsEvent,
    SettingsRequest, TextJoin, ToManager, VERSION,
};
use evolos_storage::{Disks, Storage, fat::Disk};

evolos_cell::main!(main, heap: 4 << 20);

/// The driver gives up earlier than this.
const LONGEST: Duration = Duration::from_secs(60);
const RETRY: Duration = Duration::from_millis(10);

#[derive(Default)]
struct Blocks {
    driver: Option<Link<BlockRequest, BlockEvent>>,
    /// Came while waiting for an answer.
    news: VecDeque<BlockEvent>,
}

fn main() {
    let mut manager = Link::<ToManager, FromManager>::new(Handle::given(MANAGER));
    let mut user: Option<Link<SettingsEvent, SettingsRequest>> = None;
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
                    Service::Blocks => {
                        blocks = Blocks::default();
                        storage.disks_lost();
                        blocks.driver = Some(Link::new(channel));
                    }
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
        while let Some(event) = blocks.next() {
            storage.disk(event);
        }
        if blocks.driver.is_none() {
            storage.disks_lost();
        }
        storage.work(&mut blocks, now());
        for note in storage.take_notes() {
            log!("{note}");
        }
        for event in storage.take_events() {
            user.take_if(|user| user.send(&event).is_err());
        }
        user.take_if(|user| user.flush().is_err());
        sleep(&manager, &user, &blocks, storage.deadline());
    }
}

fn sleep(
    manager: &Link<ToManager, FromManager>,
    user: &Option<Link<SettingsEvent, SettingsRequest>>,
    blocks: &Blocks,
    deadline: Option<Duration>,
) {
    let mut handles = Vec::from([manager.handle()]);
    handles.extend(user.as_ref().map(Link::handle));
    handles.extend(blocks.driver.as_ref().map(Link::handle));
    let mut limit = deadline.map(|deadline| deadline.saturating_sub(now()));
    if !blocks.news.is_empty() {
        limit = Some(Duration::ZERO);
    } else if user.as_ref().is_some_and(Link::is_behind) {
        limit = Some(limit.map_or(RETRY, |limit| limit.min(RETRY)));
    }
    match wait(&handles, limit) {
        Ok(_) | Err(Error::TimedOut) => {}
        Err(error) => panic!("cannot wait: {error:?}"),
    }
}

impl Blocks {
    fn next(&mut self) -> Option<BlockEvent> {
        if let Some(event) = self.news.pop_front() {
            return Some(event);
        }
        match self.driver.as_mut()?.receive() {
            Ok(message) => message.map(|(event, _)| event),
            Err(_) => {
                self.driver = None;
                None
            }
        }
    }

    fn ask(&mut self, request: &BlockRequest) -> Option<BlockEvent> {
        let answer = self.try_ask(request);
        if answer.is_none() && self.driver.take().is_some() {
            log!("the disks do not answer");
        }
        answer.filter(|answer| *answer != BlockEvent::Failed)
    }

    fn try_ask(&mut self, request: &BlockRequest) -> Option<BlockEvent> {
        let driver = self.driver.as_mut()?;
        driver.send(request).ok()?;
        let deadline = now() + LONGEST;
        loop {
            driver.flush().ok()?;
            match driver.receive().ok()? {
                Some((event @ (BlockEvent::Disk { .. } | BlockEvent::Gone { .. }), _)) => {
                    self.news.push_back(event);
                }
                Some((answer, _)) => return Some(answer),
                None => {
                    let left = deadline.checked_sub(now())?;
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
        let disk = self.disk;
        if block >= self.size {
            return None;
        }
        match self.blocks.ask(&BlockRequest::Read { disk, block })? {
            BlockEvent::Data(data) if data.len() == evolos_protocol::BLOCK => Some(data),
            _ => None,
        }
    }

    fn write(&mut self, block: u64, data: &[u8]) -> Option<()> {
        if block >= self.size {
            return None;
        }
        let request = BlockRequest::Write {
            disk: self.disk,
            block,
            data: data.into(),
        };
        (self.blocks.ask(&request)? == BlockEvent::Done).then_some(())
    }

    fn flush(&mut self) -> Option<()> {
        let request = BlockRequest::Flush { disk: self.disk };
        (self.blocks.ask(&request)? == BlockEvent::Done).then_some(())
    }
}
