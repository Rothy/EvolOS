//! Loads new versions of EvolOS and drivers. It can neither write to the stick
//! nor start anything: the manager checks each piece and passes it on.
#![no_std]
#![no_main]

extern crate alloc;

use alloc::vec::Vec;
use core::time::Duration;
use evolos_cell::{Handle, Registers, api::Error, log, now, wait};
use evolos_protocol::{
    FetchEvent, FetchRequest, FromManager, Link, MANAGER, ROUND, Service, ToManager, UpdateRequest,
    UpdateState, VERSION,
};
use evolos_updates::{Input, Output, Updates};

evolos_cell::main!(main, heap: 2 << 20);

const RETRY: Duration = Duration::from_millis(1);

struct Cell {
    updates: Updates,
    manager: Link<ToManager, FromManager>,
    /// The manager reads it.
    window: Option<Registers<'static>>,
    chat: Option<Link<UpdateState, UpdateRequest>>,
    fetcher: Option<Link<FetchRequest, FetchEvent>>,
}

fn main() {
    let mut cell = Cell {
        updates: Updates::default(),
        manager: Link::new(Handle::given(MANAGER)),
        window: None,
        chat: None,
        fetcher: None,
    };
    loop {
        cell.serve_manager();
        cell.serve_chat();
        cell.serve_fetcher();
        cell.handle(Input::Nothing);
        cell.sleep();
    }
}

impl Cell {
    fn serve_manager(&mut self) {
        let _ = self.manager.flush();
        for _ in 0..ROUND {
            let message = self.manager.receive().expect("the manager is gone");
            let Some((message, handle)) = message else {
                break;
            };
            match (message, handle) {
                (FromManager::Update(order), memory) => {
                    if let Some(memory) = memory {
                        self.window = Registers::map(&memory).ok();
                    }
                    self.handle(Input::Manager(order));
                }
                (
                    FromManager::Connect {
                        service,
                        version: VERSION,
                    },
                    Some(channel),
                ) => match service {
                    Service::Updates => {
                        self.chat = Some(Link::new(channel));
                        self.handle(Input::ChatConnected);
                    }
                    Service::Files => {
                        self.lose_fetcher();
                        self.fetcher = Some(Link::new(channel));
                        self.handle(Input::FetcherConnected);
                    }
                    _ => {}
                },
                _ => {}
            }
        }
    }

    fn serve_chat(&mut self) {
        self.chat.take_if(|chat| chat.flush().is_err());
        for _ in 0..ROUND {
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
            // The rest waits there until the manager took this piece.
            if self.updates.is_full() {
                break;
            }
            match self.fetcher.as_mut().map(Link::receive) {
                Some(Ok(Some((event, _)))) => self.handle(Input::Fetcher(event)),
                Some(Err(_)) => self.lose_fetcher(),
                _ => break,
            }
        }
    }

    fn lose_fetcher(&mut self) {
        if self.fetcher.take().is_some() {
            self.handle(Input::FetcherLost);
        }
    }

    fn handle(&mut self, input: Input) {
        for output in self.updates.handle(input, now()) {
            match output {
                Output::Chat(state) => {
                    if !matches!(state, UpdateState::Loading { .. }) {
                        log!("{state:?}");
                    }
                    self.chat.take_if(|chat| chat.send(&state).is_err());
                }
                Output::Fetcher(request) => {
                    if let Some(fetcher) = &mut self.fetcher
                        && fetcher.send(&request).is_err()
                    {
                        log!("the fetcher does not listen");
                    }
                }
                Output::Put { start, data } => {
                    if let Some(window) = &self.window {
                        for (place, byte) in (start..window.bytes()).zip(data) {
                            window.write(place, byte);
                        }
                    }
                }
                Output::Manager(answer) => {
                    if self.manager.send(&ToManager::Update(answer)).is_err() {
                        log!("the manager does not listen");
                    }
                }
            }
        }
    }

    fn sleep(&self) {
        let mut handles = Vec::from([self.manager.handle()]);
        handles.extend(self.chat.as_ref().map(Link::handle));
        if !self.updates.is_full() {
            handles.extend(self.fetcher.as_ref().map(Link::handle));
        }
        let deadline = self.updates.deadline();
        let mut limit = deadline.map(|deadline| deadline.saturating_sub(now()));
        let is_behind = self.manager.is_behind()
            || self.chat.as_ref().is_some_and(Link::is_behind)
            || self.fetcher.as_ref().is_some_and(Link::is_behind);
        if is_behind {
            limit = Some(limit.map_or(RETRY, |limit| limit.min(RETRY)));
        }
        match wait(&handles, limit) {
            Ok(_) | Err(Error::TimedOut) => {}
            Err(error) => panic!("cannot wait: {error:?}"),
        }
    }
}
