//! Leads from an old device to what it can become. It holds no rights: the
//! program asks the model, the storage reads the photos.
#![no_std]
#![no_main]

extern crate alloc;

use alloc::{collections::VecDeque, vec::Vec};
use core::time::Duration;
use evolos_analysis::{Analysis, Input, Output};
use evolos_cell::{Handle, api::Error, log, wait};
use evolos_protocol::{
    AnalysisEvent, AnalysisRequest, FromManager, Link, MANAGER, PhotosEvent, PhotosRequest, ROUND,
    Service, ToManager, VERSION,
};

// The pixels of a photo take most of it.
evolos_cell::main!(main, heap: 48 << 20);

const RETRY: Duration = Duration::from_millis(1);

struct Cell {
    analysis: Analysis,
    manager: Link<ToManager, FromManager>,
    chat: Option<Link<AnalysisEvent, AnalysisRequest>>,
    /// Photos are longer than what a channel takes.
    for_chat: VecDeque<AnalysisEvent>,
    storage: Option<Link<PhotosRequest, PhotosEvent>>,
}

fn main() {
    let mut cell = Cell {
        analysis: Analysis::default(),
        manager: Link::new(Handle::given(MANAGER)),
        chat: None,
        for_chat: VecDeque::new(),
        storage: None,
    };
    loop {
        cell.serve_manager();
        cell.serve_chat();
        cell.serve_storage();
        cell.tell_chat();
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
                Service::Analysis => {
                    self.chat = Some(Link::new(channel));
                    self.for_chat.clear();
                    self.handle(Input::ChatConnected);
                }
                Service::Photos => {
                    self.lose_storage();
                    self.storage = Some(Link::new(channel));
                }
                _ => {}
            }
        }
    }

    fn serve_chat(&mut self) {
        for _ in 0..ROUND {
            // A request can cause many messages.
            if !self.for_chat.is_empty() {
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

    fn lose_storage(&mut self) {
        if self.storage.take().is_some() {
            self.handle(Input::StorageLost);
        }
    }

    fn handle(&mut self, input: Input) {
        let mut is_lost = false;
        for output in self.analysis.handle(input) {
            match output {
                Output::Chat(event) => {
                    if let AnalysisEvent::State(state) = &event {
                        log!("{:?}", state.step);
                    }
                    self.for_chat.push_back(event);
                }
                Output::Storage(request) => {
                    let storage = self.storage.as_mut();
                    is_lost |= storage.is_none_or(|it| it.send(&request).is_err());
                }
            }
        }
        if is_lost {
            self.storage = None;
            self.handle(Input::StorageLost);
        }
    }

    /// No more leaves than the channel takes.
    fn tell_chat(&mut self) {
        self.chat.take_if(|chat| chat.flush().is_err());
        while let Some(chat) = self.chat.as_mut().filter(|chat| !chat.is_behind())
            && let Some(event) = self.for_chat.pop_front()
        {
            if chat.send(&event).is_err() {
                self.chat = None;
            }
        }
        if self.chat.is_none() {
            self.for_chat.clear();
        }
    }

    fn sleep(&self) {
        let is_chat_behind = self.chat.as_ref().is_some_and(Link::is_behind);
        let mut handles = Vec::from([self.manager.handle()]);
        handles.extend(self.storage.as_ref().map(Link::handle));
        if self.for_chat.is_empty() {
            handles.extend(self.chat.as_ref().map(Link::handle));
        }
        let is_behind = is_chat_behind || self.storage.as_ref().is_some_and(Link::is_behind);
        match wait(&handles, is_behind.then_some(RETRY)) {
            Ok(_) | Err(Error::TimedOut) => {}
            Err(error) => panic!("cannot wait: {error:?}"),
        }
    }
}
