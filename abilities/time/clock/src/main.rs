//! Tells other cells what time it is. It reads what strangers send, so it
//! holds no rights except to know the date.
#![no_std]
#![no_main]

extern crate alloc;

use core::time::Duration;
use evolos_cell::{Handle, api::Error, log, now, random, wait};
use evolos_clock::{Clock, Input, Output};
use evolos_protocol::{
    FromManager, Link, MANAGER, ROUND, Service, TimeEvent, TimeRequest, TimeServerEvent,
    TimeServerRequest, ToManager, VERSION,
};
use serde::{Serialize, de::DeserializeOwned};

evolos_cell::main!(main, heap: 4 << 20);

const RETRY: Duration = Duration::from_millis(10);

struct Cell {
    clock: Clock,
    manager: Link<ToManager, FromManager>,
    program: Option<Link<TimeEvent, TimeRequest>>,
    network: Option<Link<TimeServerRequest, TimeServerEvent>>,
}

fn main() {
    let mut cell = Cell {
        clock: Clock::new(random),
        manager: Link::new(Handle::given(MANAGER)),
        program: None,
        network: None,
    };
    loop {
        cell.serve_manager();
        for _ in 0..ROUND {
            if let Some(request) = read(&mut cell.program) {
                cell.handle(Input::Program(request));
            }
            if let Some(event) = read(&mut cell.network) {
                cell.handle(Input::Network(event));
            }
        }
        if cell.network.is_none() {
            cell.handle(Input::NetworkLost);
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
                        Service::Time => {
                            self.program = Some(Link::new(channel));
                            self.handle(Input::ProgramConnected);
                        }
                        Service::TimeServers => {
                            self.network = Some(Link::new(channel));
                            self.handle(Input::NetworkLost);
                        }
                        _ => {}
                    }
                }
                _ => {}
            }
        }
    }

    fn handle(&mut self, input: Input) {
        for output in self.clock.handle(input, now()) {
            match output {
                Output::Program(event) => send(&mut self.program, &event),
                Output::Network(request) => send(&mut self.network, &request),
                Output::Log(text) => log!("{text}"),
            }
        }
    }

    fn sleep(&self) {
        let mut handles = alloc::vec![self.manager.handle()];
        handles.extend(self.program.as_ref().map(Link::handle));
        handles.extend(self.network.as_ref().map(Link::handle));
        let is_behind = self.program.as_ref().is_some_and(Link::is_behind)
            || self.network.as_ref().is_some_and(Link::is_behind);
        let deadline = self.clock.deadline();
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

/// The next message. A link whose other side is gone is closed.
fn read<S: Serialize, R: DeserializeOwned>(link: &mut Option<Link<S, R>>) -> Option<R> {
    let open = link.as_mut()?;
    match open.flush().and_then(|()| open.receive()) {
        Ok(message) => message.map(|(message, _)| message),
        Err(_) => {
            *link = None;
            None
        }
    }
}

fn send<S: Serialize, R: DeserializeOwned>(link: &mut Option<Link<S, R>>, message: &S) {
    if link
        .as_mut()
        .is_some_and(|open| open.send(message).is_err())
    {
        *link = None;
    }
}
