//! Fetches files from the internet for other cells. It reads what strangers
//! send, so it holds no rights except to know the date.
#![no_std]
#![no_main]

extern crate alloc;

use core::time::Duration;
use evolos_cell::{Handle, api::Error, log, now, wait};
use evolos_fetcher::{Fetcher, Input, Output};
use evolos_protocol::{
    ConnectionEvent, FetchEvent, FetchRequest, FromManager, InternetRequest, Link, MANAGER, ROUND,
    Service, ToManager, VERSION,
};
use rustls::RootCertStore;
use serde::{Serialize, de::DeserializeOwned};

evolos_cell::main!(main, heap: 8 << 20);

const RETRY: Duration = Duration::from_millis(10);

struct Cell {
    fetcher: Fetcher,
    manager: Link<ToManager, FromManager>,
    program: Option<Link<FetchEvent, FetchRequest>>,
    network: Option<Link<InternetRequest, ConnectionEvent>>,
}

fn main() {
    let has_random = getrandom::u64().is_ok();
    if !has_random {
        log!("this processor offers no secure random numbers");
    }
    let roots = RootCertStore {
        roots: webpki_roots::TLS_SERVER_ROOTS.to_vec(),
    };
    let mut cell = Cell {
        fetcher: Fetcher::new(roots, has_random),
        manager: Link::new(Handle::given(MANAGER)),
        program: None,
        network: None,
    };
    loop {
        cell.serve_manager();
        cell.flush(|cell| &mut cell.program, Input::ProgramLost);
        cell.flush(|cell| &mut cell.network, Input::NetworkLost);
        for _ in 0..ROUND {
            // Each request can cause messages to the network.
            if cell.is_network_behind() {
                break;
            }
            cell.read(|cell| &mut cell.program, Input::Program, Input::ProgramLost);
        }
        for _ in 0..ROUND {
            // The rest of the file waits at the server.
            if cell.is_program_behind() {
                cell.handle(Input::Busy);
                break;
            }
            cell.read(|cell| &mut cell.network, Input::Network, Input::NetworkLost);
        }
        cell.handle(Input::Nothing);
        cell.sleep();
    }
}

impl Cell {
    fn serve_manager(&mut self) {
        for _ in 0..ROUND {
            let Some((message, handle)) = self.manager.receive().expect("the manager is gone")
            else {
                break;
            };
            match (message, handle) {
                (FromManager::Date { seconds }, _) => self.handle(Input::Date(seconds)),
                (FromManager::Connect { service, version }, Some(channel))
                    if version == VERSION =>
                {
                    match service {
                        Service::Files => {
                            self.handle(Input::ProgramLost);
                            self.program = Some(Link::new(channel));
                        }
                        Service::Internet => {
                            self.network = Some(Link::new(channel));
                            self.handle(Input::NetworkConnected);
                        }
                        _ => {}
                    }
                }
                _ => {}
            }
        }
    }

    fn flush<S, R>(&mut self, link: fn(&mut Cell) -> &mut Option<Link<S, R>>, lost: Input)
    where
        S: Serialize,
        R: DeserializeOwned,
    {
        let is_lost = link(self)
            .as_mut()
            .is_some_and(|open| open.flush().is_err());
        if is_lost {
            *link(self) = None;
            self.handle(lost);
        }
    }

    /// Handles one message, if there is one.
    fn read<S, R>(
        &mut self,
        link: fn(&mut Cell) -> &mut Option<Link<S, R>>,
        input: fn(R) -> Input,
        lost: Input,
    ) where
        S: Serialize,
        R: DeserializeOwned,
    {
        let Some(open) = link(self) else {
            return;
        };
        match open.receive() {
            Ok(Some((message, _))) => self.handle(input(message)),
            Ok(None) => {}
            Err(_) => {
                *link(self) = None;
                self.handle(lost);
            }
        }
    }

    fn handle(&mut self, input: Input) {
        for output in self.fetcher.handle(input, now()) {
            let lost = match &output {
                Output::Program(event) => {
                    if let FetchEvent::Failed { problem, .. } = event {
                        log!("{problem:?}");
                    }
                    send(&mut self.program, event).then_some(Input::ProgramLost)
                }
                Output::Network(request) => {
                    send(&mut self.network, request).then_some(Input::NetworkLost)
                }
            };
            if let Some(lost) = lost {
                self.handle(lost);
            }
        }
    }

    fn is_program_behind(&self) -> bool {
        self.program.as_ref().is_some_and(Link::is_behind)
    }

    fn is_network_behind(&self) -> bool {
        self.network.as_ref().is_some_and(Link::is_behind)
    }

    fn sleep(&self) {
        let mut handles = alloc::vec![self.manager.handle()];
        if !self.is_network_behind() {
            handles.extend(self.program.as_ref().map(Link::handle));
        }
        if !self.is_program_behind() {
            handles.extend(self.network.as_ref().map(Link::handle));
        }
        let is_behind = self.is_program_behind() || self.is_network_behind();
        let mut limit = self
            .fetcher
            .deadline()
            .map(|deadline| deadline.saturating_sub(now()));
        if is_behind {
            limit = Some(limit.map_or(RETRY, |limit| limit.min(RETRY)));
        }
        match wait(&handles, limit) {
            Ok(_) | Err(Error::TimedOut) => {}
            Err(error) => panic!("cannot wait: {error:?}"),
        }
    }
}

/// Returns whether the other side is gone, or as good as gone.
fn send<S, R>(link: &mut Option<Link<S, R>>, message: &S) -> bool
where
    S: Serialize,
    R: DeserializeOwned,
{
    let is_lost = link
        .as_mut()
        .is_some_and(|link| link.send(message).is_err());
    if is_lost {
        *link = None;
    }
    is_lost
}
