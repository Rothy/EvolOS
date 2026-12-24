//! Offers language models. It holds no rights: others load the files and write
//! them.
#![no_std]
#![no_main]

extern crate alloc;

use alloc::vec::Vec;
use core::time::Duration;
use evolos_cell::{Handle, api::Error, log, now, wait};
use evolos_library::{Input, Library, Output};
use evolos_protocol::{
    FetchEvent, FetchRequest, FromManager, LibraryEvent, LibraryRequest, Link, MANAGER,
    ModelFilesEvent, ModelFilesRequest, ModelState, ROUND, Service, ToManager, VERSION,
};

evolos_cell::main!(main, heap: 8 << 20);

const RETRY: Duration = Duration::from_millis(10);

struct Cell {
    library: Library,
    manager: Link<ToManager, FromManager>,
    chat: Option<Link<LibraryEvent, LibraryRequest>>,
    fetcher: Option<Link<FetchRequest, FetchEvent>>,
    storage: Option<Link<ModelFilesRequest, ModelFilesEvent>>,
}

fn main() {
    let mut cell = Cell {
        library: Library::default(),
        manager: Link::new(Handle::given(MANAGER)),
        chat: None,
        fetcher: None,
        storage: None,
    };
    loop {
        cell.serve_manager();
        cell.serve_chat();
        cell.serve_storage();
        cell.serve_fetcher();
        cell.handle(Input::Nothing);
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
                Service::Library => {
                    self.chat = Some(Link::new(channel));
                    self.handle(Input::ChatConnected);
                }
                Service::Files => {
                    self.lose_fetcher();
                    self.fetcher = Some(Link::new(channel));
                    self.handle(Input::FetcherConnected);
                }
                Service::ModelFiles => {
                    self.storage = Some(Link::new(channel));
                    self.handle(Input::StorageConnected);
                }
                _ => {}
            }
        }
    }

    fn serve_chat(&mut self) {
        self.chat.take_if(|chat| chat.flush().is_err());
        for _ in 0..ROUND {
            // Each request can cause messages to both.
            if is_behind(&self.storage) || is_behind(&self.chat) {
                break;
            }
            match self.chat.as_mut().map(Link::receive) {
                Some(Ok(Some((request, _)))) => self.handle(Input::Chat(request)),
                Some(Err(_)) => self.chat = None,
                _ => break,
            }
        }
    }

    fn serve_storage(&mut self) {
        if self.storage.as_mut().is_some_and(|it| it.flush().is_err()) {
            self.lose_storage();
        }
        for _ in 0..ROUND {
            match self.storage.as_mut().map(Link::receive) {
                Some(Ok(Some((event, _)))) => self.handle(Input::Storage(event)),
                Some(Err(_)) => self.lose_storage(),
                _ => break,
            }
        }
    }

    fn serve_fetcher(&mut self) {
        if self.fetcher.as_mut().is_some_and(|it| it.flush().is_err()) {
            self.lose_fetcher();
        }
        for _ in 0..ROUND {
            // The stick is slower than the internet, so the rest waits there.
            if is_behind(&self.storage) {
                break;
            }
            match self.fetcher.as_mut().map(Link::receive) {
                Some(Ok(Some((event, _)))) => self.handle(Input::Fetcher(event)),
                Some(Err(_)) => self.lose_fetcher(),
                _ => break,
            }
        }
    }

    fn lose_storage(&mut self) {
        if self.storage.take().is_some() {
            self.handle(Input::StorageLost);
        }
    }

    fn lose_fetcher(&mut self) {
        if self.fetcher.take().is_some() {
            self.handle(Input::FetcherLost);
        }
    }

    fn handle(&mut self, input: Input) {
        for output in self.library.handle(input, now()) {
            match output {
                Output::Chat(event) => self.tell(&event),
                Output::Fetcher(request) => {
                    if let Some(fetcher) = &mut self.fetcher
                        && fetcher.send(&request).is_err()
                    {
                        log!("the fetcher does not listen");
                    }
                }
                Output::Storage(request) => {
                    if let Some(storage) = &mut self.storage
                        && storage.send(&request).is_err()
                    {
                        log!("the storage does not listen");
                    }
                }
            }
        }
    }

    fn tell(&mut self, event: &LibraryEvent) {
        if let LibraryEvent::State { id, state } = event {
            match state {
                // The next one says more.
                ModelState::Loading { .. } if is_behind(&self.chat) => return,
                ModelState::Loading { .. } => {}
                _ => log!("{id}: {state:?}"),
            }
        }
        self.chat.take_if(|chat| chat.send(event).is_err());
    }

    fn sleep(&self) {
        let is_storage_behind = is_behind(&self.storage);
        let is_chat_behind = is_behind(&self.chat);
        let mut handles = Vec::from([self.manager.handle()]);
        handles.extend(self.storage.as_ref().map(Link::handle));
        if !is_storage_behind {
            handles.extend(self.fetcher.as_ref().map(Link::handle));
            let chat = self.chat.as_ref().filter(|_| !is_chat_behind);
            handles.extend(chat.map(Link::handle));
        }
        let deadline = self.library.deadline();
        let mut limit = deadline.map(|deadline| deadline.saturating_sub(now()));
        if is_storage_behind || is_chat_behind || is_behind(&self.fetcher) {
            limit = Some(limit.map_or(RETRY, |limit| limit.min(RETRY)));
        }
        match wait(&handles, limit) {
            Ok(_) | Err(Error::TimedOut) => {}
            Err(error) => panic!("cannot wait: {error:?}"),
        }
    }
}

fn is_behind<Out, In>(link: &Option<Link<Out, In>>) -> bool
where
    Out: serde::Serialize,
    In: serde::de::DeserializeOwned,
{
    link.as_ref().is_some_and(Link::is_behind)
}
