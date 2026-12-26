//! Passes on what a person wants to share. It holds no rights: the fetcher
//! reaches the internet for it, and only the places it may use.
#![no_std]
#![no_main]

extern crate alloc;

use alloc::vec::Vec;
use core::time::Duration;
use evolos_cell::{Handle, api::Error, log, now, wait};
use evolos_protocol::{
    FromManager, Link, MANAGER, PostEvent, PostPlace, PostRequest, ROUND, Service, SharingEvent,
    SharingRequest, ToManager, VERSION,
};
use evolos_sharing::{CLIENT, Input, Output, Sharing};

evolos_cell::main!(main, heap: 8 << 20);

const RETRY: Duration = Duration::from_millis(1);

struct Cell {
    sharing: Sharing,
    manager: Link<ToManager, FromManager>,
    chat: Option<Link<SharingEvent, SharingRequest>>,
    fetcher: Option<Link<PostRequest<PostPlace>, PostEvent>>,
}

fn main() {
    let mut cell = Cell {
        sharing: Sharing::new(CLIENT),
        manager: Link::new(Handle::given(MANAGER)),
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
                Service::Sharing => {
                    self.lose_chat();
                    self.chat = Some(Link::new(channel));
                    self.handle(Input::ChatConnected);
                }
                Service::Posts => {
                    self.lose_fetcher();
                    self.fetcher = Some(Link::new(channel));
                    self.handle(Input::FetcherConnected);
                }
                _ => {}
            }
        }
    }

    fn serve_chat(&mut self) {
        if self.chat.as_mut().is_some_and(|it| it.flush().is_err()) {
            self.lose_chat();
        }
        for _ in 0..ROUND {
            // Each request can cause messages to both.
            if is_behind(&self.fetcher) || is_behind(&self.chat) {
                break;
            }
            match self.chat.as_mut().map(Link::receive) {
                Some(Ok(Some((request, _)))) => self.handle(Input::Chat(request)),
                Some(Err(_)) => self.lose_chat(),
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

    fn lose_chat(&mut self) {
        if self.chat.take().is_some() {
            self.handle(Input::ChatLost);
        }
    }

    fn lose_fetcher(&mut self) {
        if self.fetcher.take().is_some() {
            self.handle(Input::FetcherLost);
        }
    }

    fn handle(&mut self, input: Input) {
        for output in self.sharing.handle(input, now()) {
            match output {
                Output::Chat(event) => self.tell(&event),
                Output::Fetcher(request) => {
                    if let Some(fetcher) = &mut self.fetcher
                        && fetcher.send(&request).is_err()
                    {
                        log!("the fetcher does not listen");
                    }
                }
            }
        }
    }

    /// The log says nothing about who shares and what.
    fn tell(&mut self, event: &SharingEvent) {
        match event {
            SharingEvent::Shared { .. } => log!("a view is shared"),
            SharingEvent::Failed { problem, .. } => log!("a view is not shared: {problem:?}"),
            SharingEvent::State(_) => {}
        }
        if let Some(chat) = &mut self.chat
            && chat.send(event).is_err()
        {
            log!("the chat does not listen");
        }
    }

    fn sleep(&self) {
        let is_fetcher_behind = is_behind(&self.fetcher);
        let is_chat_behind = is_behind(&self.chat);
        let mut handles = Vec::from([self.manager.handle()]);
        handles.extend(self.fetcher.as_ref().map(Link::handle));
        if !is_fetcher_behind && !is_chat_behind {
            handles.extend(self.chat.as_ref().map(Link::handle));
        }
        let deadline = self.sharing.deadline();
        let mut limit = deadline.map(|deadline| deadline.saturating_sub(now()));
        if is_fetcher_behind || is_chat_behind {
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
