//! Leads to a driver for a device that has none. It holds no rights: the
//! program asks the model, the manager starts the driver.
#![no_std]
#![no_main]

extern crate alloc;

use alloc::vec::Vec;
use core::time::Duration;
use evolos_cell::{Handle, api::Error, log, now, wait};
use evolos_protocol::{
    FetchEvent, FetchRequest, FromManager, Link, MANAGER, ROUND, Service, SourceEvent,
    SourceRequest, ToManager, TrialEvent, VERSION, WorkshopEvent, WorkshopRequest,
};
use evolos_workshop::{Input, Output, Workshop};

evolos_cell::main!(main, heap: 4 << 20);

const RETRY: Duration = Duration::from_millis(1);

struct Cell {
    workshop: Workshop,
    manager: Link<ToManager, FromManager>,
    chat: Option<Link<WorkshopEvent, WorkshopRequest>>,
    fetcher: Option<Link<FetchRequest, FetchEvent>>,
    storage: Option<Link<SourceRequest, SourceEvent>>,
    trial: Option<Link<(), TrialEvent>>,
}

fn main() {
    let mut cell = Cell {
        workshop: Workshop::default(),
        manager: Link::new(Handle::given(MANAGER)),
        chat: None,
        fetcher: None,
        storage: None,
        trial: None,
    };
    loop {
        cell.serve_manager();
        cell.serve_chat();
        cell.serve_fetcher();
        cell.serve_storage();
        cell.serve_trial();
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
                Service::Workshop => {
                    self.chat = Some(Link::new(channel));
                    self.handle(Input::ChatConnected);
                }
                Service::Files => {
                    self.lose_fetcher();
                    self.fetcher = Some(Link::new(channel));
                }
                Service::Source => {
                    self.lose_storage();
                    self.storage = Some(Link::new(channel));
                }
                Service::Trial => {
                    self.lose_trial();
                    self.trial = Some(Link::new(channel));
                    self.handle(Input::TrialConnected);
                }
                _ => {}
            }
        }
    }

    fn serve_chat(&mut self) {
        self.chat.take_if(|chat| chat.flush().is_err());
        for _ in 0..ROUND {
            // A request can cause many messages.
            if self.is_chat_behind() {
                break;
            }
            match self.chat.as_mut().map(Link::receive) {
                Some(Ok(Some((request, _)))) => self.handle(Input::Chat(request)),
                Some(Err(_)) => self.chat = None,
                _ => break,
            }
        }
    }

    fn serve_fetcher(&mut self) {
        if self.fetcher.as_mut().is_some_and(|it| it.flush().is_err()) {
            self.lose_fetcher();
        }
        for _ in 0..ROUND {
            match self.fetcher.as_mut().map(Link::receive) {
                Some(Ok(Some((event, _)))) => self.handle(Input::Fetcher(event)),
                Some(Err(_)) => self.lose_fetcher(),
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

    fn serve_trial(&mut self) {
        for _ in 0..ROUND {
            // What the driver says waits until the workshop knows of the try.
            if !self.workshop.is_trying() || self.is_chat_behind() {
                break;
            }
            match self.trial.as_mut().map(Link::receive) {
                Some(Ok(Some((event, _)))) => self.handle(Input::Trial(event)),
                Some(Err(_)) => self.lose_trial(),
                _ => break,
            }
        }
    }

    fn lose_fetcher(&mut self) {
        if self.fetcher.take().is_some() {
            self.handle(Input::FetcherLost);
        }
    }

    fn lose_storage(&mut self) {
        if self.storage.take().is_some() {
            self.handle(Input::StorageLost);
        }
    }

    fn lose_trial(&mut self) {
        if self.trial.take().is_some() {
            self.handle(Input::TrialLost);
        }
    }

    fn handle(&mut self, input: Input) {
        let mut lost = None;
        for output in self.workshop.handle(input, now()) {
            match output {
                Output::Chat(event) => {
                    if let WorkshopEvent::State(state) = &event {
                        log!("{:?}", state.step);
                    }
                    self.chat.take_if(|chat| chat.send(&event).is_err());
                }
                Output::Fetcher(request) => {
                    let fetcher = self.fetcher.as_mut();
                    if fetcher.is_none_or(|it| it.send(&request).is_err()) {
                        lost = Some(Input::FetcherLost);
                    }
                }
                Output::Storage(request) => {
                    let storage = self.storage.as_mut();
                    if storage.is_none_or(|it| it.send(&request).is_err()) {
                        lost = Some(Input::StorageLost);
                    }
                }
                Output::ForgetTrial => self.trial = None,
            }
        }
        if let Some(lost) = lost {
            self.handle(lost);
        }
    }

    fn is_chat_behind(&self) -> bool {
        self.chat.as_ref().is_some_and(Link::is_behind)
    }

    fn sleep(&self) {
        let is_chat_behind = self.is_chat_behind();
        let mut handles = Vec::from([self.manager.handle()]);
        handles.extend(self.fetcher.as_ref().map(Link::handle));
        handles.extend(self.storage.as_ref().map(Link::handle));
        if !is_chat_behind {
            handles.extend(self.chat.as_ref().map(Link::handle));
            let trial = self.trial.as_ref().filter(|_| self.workshop.is_trying());
            handles.extend(trial.map(Link::handle));
        }
        let is_behind = is_chat_behind
            || self.fetcher.as_ref().is_some_and(Link::is_behind)
            || self.storage.as_ref().is_some_and(Link::is_behind);
        let deadline = self.workshop.deadline();
        let mut limit = deadline.map(|deadline| deadline.saturating_sub(now()));
        if is_behind {
            limit = Some(limit.map_or(RETRY, |limit| limit.min(RETRY)));
        }
        match wait(&handles, limit) {
            Ok(_) | Err(Error::TimedOut) => {}
            Err(error) => panic!("cannot wait: {error:?}"),
        }
    }
}
