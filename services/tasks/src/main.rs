//! Tasks for every part of EvolOS. It holds no right to anything but its channels.
#![no_std]
#![no_main]

extern crate alloc;

use alloc::{collections::BTreeMap, vec::Vec};
use core::time::Duration;
use evolos_cell::{Handle, api::Error, log, now, wait};
use evolos_protocol::{
    FromManager, Link, MANAGER, ROUND, Service, TaskEvent, TaskFileEvent, TaskFileRequest,
    TaskPart, TaskRequest, TasksEvent, TasksRequest, TimeEvent, TimeRequest, ToManager, VERSION,
};
use evolos_tasks::Tasks;

evolos_cell::main!(main, heap: 8 << 20);

const RETRY: Duration = Duration::from_millis(1);
/// For a cell that has not read for [`PATIENCE`], so that it keeps no processor awake.
const LATER: Duration = Duration::from_millis(100);
const PATIENCE: Duration = Duration::from_secs(1);

struct Cell {
    tasks: Tasks,
    manager: Link<ToManager, FromManager>,
    storage: Option<Link<TaskFileRequest, TaskFileEvent>>,
    clock: Option<Link<TimeRequest, TimeEvent>>,
    chat: Option<Link<TasksEvent, TasksRequest>>,
    parts: BTreeMap<TaskPart, Link<TaskEvent, TaskRequest>>,
    /// Since when somebody has read nothing of what waits for them.
    behind_since: Option<Duration>,
}

fn main() {
    let mut cell = Cell {
        tasks: Tasks::new(now()),
        manager: Link::new(Handle::given(MANAGER)),
        storage: None,
        clock: None,
        chat: None,
        parts: BTreeMap::new(),
        behind_since: None,
    };
    loop {
        cell.serve_manager();
        cell.serve_storage();
        cell.serve_clock();
        cell.serve_chat();
        cell.serve_parts();
        cell.tasks.tick(now());
        cell.tell_storage();
        cell.tell_chat();
        for note in cell.tasks.take_notes() {
            log!("{note}");
        }
        cell.sleep();
    }
}

impl Cell {
    fn serve_manager(&mut self) {
        for _ in 0..ROUND {
            let message = self.manager.receive().expect("the manager is gone");
            let Some((message, handle)) = message else {
                break;
            };
            let (
                FromManager::Connect {
                    service,
                    version: VERSION,
                },
                Some(channel),
            ) = (message, handle)
            else {
                continue;
            };
            match service {
                Service::TaskFile => {
                    self.storage = Some(Link::new(channel));
                    self.tasks.storage_connected();
                }
                Service::Time => self.clock = Some(Link::new(channel)),
                Service::Tasks => {
                    self.chat = Some(Link::new(channel));
                    self.tasks.chat_connected();
                }
                Service::TasksOf(part) => {
                    if self.tasks.part_connected(part, now()) {
                        self.parts.insert(part, Link::new(channel));
                    } else {
                        log!("there is no room for part {}", part.0);
                    }
                }
                _ => {}
            }
        }
    }

    fn serve_storage(&mut self) {
        for _ in 0..ROUND {
            match self.storage.as_mut().map(Link::receive) {
                Some(Ok(Some((event, _)))) => self.tasks.storage(event, now()),
                Some(Err(_)) => self.lose_storage(),
                _ => break,
            }
        }
    }

    fn lose_storage(&mut self) {
        self.storage = None;
        self.tasks.storage_connected();
    }

    fn serve_clock(&mut self) {
        for _ in 0..ROUND {
            match self.clock.as_mut().map(Link::receive) {
                Some(Ok(Some((event, _)))) => self.tasks.time(event, now()),
                Some(Err(_)) => self.clock = None,
                _ => break,
            }
        }
    }

    fn serve_chat(&mut self) {
        for _ in 0..ROUND {
            match self.chat.as_mut().map(Link::receive) {
                Some(Ok(Some((request, _)))) => self.tasks.person(request, now()),
                Some(Err(_)) => self.chat = None,
                _ => break,
            }
        }
    }

    /// The next request of a part waits until that part has all answers.
    fn serve_parts(&mut self) {
        let tasks = &mut self.tasks;
        self.parts.retain(|&part, link| {
            for _ in 0..ROUND {
                if tell_part(part, link, tasks).is_err() {
                    return false;
                }
                if link.is_behind() || !tasks.takes_from(part, now()) {
                    break;
                }
                match link.receive() {
                    Ok(Some((request, _))) => tasks.ask(part, request, now()),
                    Ok(None) => break,
                    Err(_) => return false,
                }
            }
            tell_part(part, link, tasks).is_ok()
        });
    }

    fn tell_storage(&mut self) {
        let Some(storage) = &mut self.storage else {
            return;
        };
        let mut result = storage.flush();
        while result.is_ok()
            && !storage.is_behind()
            && let Some(request) = self.tasks.next_for_storage(now())
        {
            result = storage.send(&request);
            self.behind_since = None;
        }
        if result.is_err() {
            self.lose_storage();
        }
    }

    fn tell_chat(&mut self) {
        let Some(chat) = &mut self.chat else {
            return;
        };
        let mut result = chat.flush();
        while result.is_ok()
            && !chat.is_behind()
            && let Some(event) = self.tasks.next_for_chat()
        {
            result = chat.send(&event);
            self.behind_since = None;
        }
        if result.is_err() {
            self.chat = None;
        }
    }

    fn sleep(&mut self) {
        let is_behind = self.storage.as_ref().is_some_and(Link::is_behind)
            || self.chat.as_ref().is_some_and(Link::is_behind)
            || self.parts.values().any(Link::is_behind);
        let since = is_behind.then(|| self.behind_since.unwrap_or_else(now));
        self.behind_since = since;
        let limit = since.map(|since| {
            let is_slow = now().saturating_sub(since) >= PATIENCE;
            if is_slow { LATER } else { RETRY }
        });
        let due = self.tasks.due().map(|due| due.saturating_sub(now()));
        let limit = limit.into_iter().chain(due).min();
        let mut handles = Vec::from([self.manager.handle()]);
        handles.extend(self.storage.as_ref().map(Link::handle));
        handles.extend(self.clock.as_ref().map(Link::handle));
        handles.extend(self.chat.as_ref().map(Link::handle));
        // What waits in the other channels must not wake it.
        for (&part, link) in &self.parts {
            if !link.is_behind() && self.tasks.takes_from(part, now()) {
                handles.push(link.handle());
            }
        }
        match wait(&handles, limit) {
            Ok(_) | Err(Error::TimedOut) => {}
            Err(error) => panic!("cannot wait: {error:?}"),
        }
    }
}

fn tell_part(
    part: TaskPart,
    link: &mut Link<TaskEvent, TaskRequest>,
    tasks: &mut Tasks,
) -> Result<(), Error> {
    link.flush()?;
    while !link.is_behind()
        && let Some(event) = tasks.next_for_part(part)
    {
        link.send(&event)?;
    }
    Ok(())
}
