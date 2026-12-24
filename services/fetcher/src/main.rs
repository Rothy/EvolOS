//! Fetches files from the internet for other cells. It reads what strangers
//! send, so it holds no rights except to know the date.
#![no_std]
#![no_main]

extern crate alloc;

use alloc::vec::Vec;
use core::time::Duration;
use evolos_cell::{Handle, api::Error, log, now, wait};
use evolos_fetcher::{Fetcher, Input, Output};
use evolos_protocol::{
    ConnectionEvent, FetchEvent, FetchRequest, FromManager, InternetRequest, Link, MANAGER, ROUND,
    Service, TimeEvent, TimeRequest, TimeSource, ToManager, VERSION,
};
use rustls::RootCertStore;

evolos_cell::main!(main, heap: 8 << 20);

const RETRY: Duration = Duration::from_millis(1);
/// More only come if the manager has gone mad.
const MOST_PROGRAMS: usize = 4;

/// Each program has a fetcher of its own, so nobody waits for the files of
/// somebody else.
struct Program {
    fetcher: Fetcher,
    link: Link<FetchEvent, FetchRequest>,
    is_lost: bool,
}

struct Cell {
    manager: Link<ToManager, FromManager>,
    programs: Vec<Program>,
    network: Option<Link<InternetRequest, ConnectionEvent>>,
    is_network_lost: bool,
    clock: Option<Link<TimeRequest, TimeEvent>>,
    has_random: bool,
    date: Option<u64>,
    agreed_date: Option<u64>,
    /// Of the last program.
    series: u16,
}

fn main() {
    let has_random = getrandom::u64().is_ok();
    if !has_random {
        log!("this processor offers no secure random numbers");
    }
    let mut cell = Cell {
        manager: Link::new(Handle::given(MANAGER)),
        programs: Vec::new(),
        network: None,
        is_network_lost: false,
        clock: None,
        has_random,
        date: None,
        agreed_date: None,
        series: 0,
    };
    loop {
        cell.serve_manager();
        cell.serve_clock();
        cell.serve_programs();
        cell.serve_network();
        cell.handle_all(|| Input::Nothing);
        cell.forget_lost();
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
                (FromManager::Date { seconds }, _) => {
                    self.date = Some(seconds);
                    self.handle_all(|| Input::Date(seconds));
                }
                (FromManager::Connect { service, version }, Some(channel))
                    if version == VERSION =>
                {
                    match service {
                        Service::Files => self.add(Link::new(channel)),
                        Service::Internet => {
                            self.network = Some(Link::new(channel));
                            self.is_network_lost = false;
                            self.handle_all(|| Input::NetworkConnected);
                        }
                        Service::Time => self.clock = Some(Link::new(channel)),
                        _ => {}
                    }
                }
                _ => {}
            }
        }
    }

    fn add(&mut self, link: Link<FetchEvent, FetchRequest>) {
        if self.programs.len() == MOST_PROGRAMS {
            self.programs[0].is_lost = true;
            self.forget_lost();
        }
        self.series = self.series.wrapping_add(1);
        let roots = RootCertStore {
            roots: webpki_roots::TLS_SERVER_ROOTS.to_vec(),
        };
        self.programs.push(Program {
            fetcher: Fetcher::new(roots, self.has_random, self.series),
            link,
            is_lost: false,
        });
        let index = self.programs.len() - 1;
        if let Some(date) = self.date {
            self.handle(index, Input::Date(date));
        }
        if let Some(date) = self.agreed_date {
            self.handle(index, Input::AgreedDate(date));
        }
        if self.network.is_some() {
            self.handle(index, Input::NetworkConnected);
        }
    }

    fn serve_clock(&mut self) {
        for _ in 0..ROUND {
            match self.clock.as_mut().map(Link::receive) {
                Some(Ok(Some((TimeEvent::Time { started, source }, _)))) => {
                    if source == TimeSource::Network {
                        let date = started / 1000;
                        self.agreed_date = Some(date);
                        self.handle_all(|| Input::AgreedDate(date));
                    }
                }
                Some(Err(_)) => self.clock = None,
                _ => break,
            }
        }
    }

    fn forget_lost(&mut self) {
        while let Some(index) = self.programs.iter().position(|program| program.is_lost) {
            self.handle(index, Input::ProgramLost);
            self.programs.remove(index);
        }
    }

    fn serve_programs(&mut self) {
        for index in 0..self.programs.len() {
            if self.programs[index].link.flush().is_err() {
                self.programs[index].is_lost = true;
            }
            for _ in 0..ROUND {
                // Each request can cause messages to the network.
                if self.is_network_behind() {
                    break;
                }
                match self.programs[index].link.receive() {
                    Ok(Some((request, _))) => self.handle(index, Input::Program(request)),
                    Ok(None) => break,
                    Err(_) => {
                        self.programs[index].is_lost = true;
                        break;
                    }
                }
            }
        }
    }

    fn serve_network(&mut self) {
        if let Some(network) = &mut self.network {
            self.is_network_lost |= network.flush().is_err();
        }
        if self.is_network_lost {
            self.lose_network();
        }
        for _ in 0..ROUND {
            // The rest of the files waits at the servers.
            if self.is_program_behind() {
                self.handle_all(|| Input::Busy);
                break;
            }
            match self.network.as_mut().map(Link::receive) {
                Some(Ok(Some((event, _)))) => {
                    self.handle_all(|| Input::Network(event.clone()));
                }
                Some(Err(_)) => self.lose_network(),
                _ => break,
            }
        }
    }

    fn lose_network(&mut self) {
        self.network = None;
        self.is_network_lost = false;
        self.handle_all(|| Input::NetworkLost);
    }

    fn handle_all(&mut self, input: impl Fn() -> Input) {
        for index in 0..self.programs.len() {
            self.handle(index, input());
        }
    }

    fn handle(&mut self, index: usize, input: Input) {
        let program = &mut self.programs[index];
        for output in program.fetcher.handle(input, now()) {
            match output {
                Output::Program(event) => {
                    if let FetchEvent::Failed { problem, .. } = &event {
                        log!("{problem:?}");
                    }
                    program.is_lost |= program.link.send(&event).is_err();
                }
                Output::Network(request) => {
                    if let Some(network) = &mut self.network {
                        self.is_network_lost |= network.send(&request).is_err();
                    }
                }
            }
        }
    }

    fn is_program_behind(&self) -> bool {
        let mut programs = self.programs.iter();
        programs.any(|program| !program.is_lost && program.link.is_behind())
    }

    fn is_network_behind(&self) -> bool {
        self.network.as_ref().is_some_and(Link::is_behind)
    }

    fn sleep(&self) {
        let mut handles = alloc::vec![self.manager.handle()];
        handles.extend(self.clock.as_ref().map(Link::handle));
        if !self.is_network_behind() {
            handles.extend(self.programs.iter().map(|program| program.link.handle()));
        }
        if !self.is_program_behind() {
            handles.extend(self.network.as_ref().map(Link::handle));
        }
        let deadlines = self.programs.iter();
        let deadline = deadlines
            .filter_map(|program| program.fetcher.deadline())
            .min();
        let mut limit = deadline.map(|deadline| deadline.saturating_sub(now()));
        if self.is_program_behind() || self.is_network_behind() {
            limit = Some(limit.map_or(RETRY, |limit| limit.min(RETRY)));
        }
        match wait(&handles, limit) {
            Ok(_) | Err(Error::TimedOut) => {}
            Err(error) => panic!("cannot wait: {error:?}"),
        }
    }
}
