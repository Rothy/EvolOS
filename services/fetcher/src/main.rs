//! Fetches files from the internet for other cells, sends something to GitHub
//! for one of them, and asks models on the internet for another one. A second cell
//! with this program only fetches the files of web pages. It reads what strangers
//! send, so it only knows the date and gets random numbers.
#![no_std]
#![no_main]

extern crate alloc;

use alloc::{boxed::Box, vec::Vec};
use core::{convert::Infallible, time::Duration};
use evolos_cell::{Handle, api::Error, log, now, wait};
use evolos_fetcher::{File, Input, Job, Output, Post, WebFile, Worker};
use evolos_protocol::{
    CloudPlace, ConnectionEvent, FromManager, InternetRequest, Link, MANAGER, PostPlace, ROUND,
    Service, TimeEvent, TimeRequest, TimeSource, ToManager, VERSION,
};
use evolos_random::{is_secure, use_seed};
use rustls::{
    RootCertStore,
    pki_types::{CertificateDer, pem::PemObject},
};
use serde::{Serialize, de::DeserializeOwned};

evolos_cell::main!(main, heap: 12 << 20);

const RETRY: Duration = Duration::from_millis(1);
/// More only come if the manager has gone mad.
const MOST_PROGRAMS: usize = 8;

/// What means the same for every program.
type News = Input<Infallible>;

/// Each program has a worker of its own, so nobody waits for the files of
/// somebody else.
struct Program<J: Job> {
    worker: Worker<J>,
    link: Link<J::Event, J::Request>,
    is_lost: bool,
}

/// A program, whatever its worker does. Returns what the network has to do.
trait Client {
    fn hear(&mut self, news: News) -> Vec<InternetRequest>;
    /// Does the next request. `None` if there is none.
    fn serve(&mut self) -> Option<Vec<InternetRequest>>;
    fn flush(&mut self);
    fn lose(&mut self);
    fn is_lost(&self) -> bool;
    fn is_behind(&self) -> bool;
    fn deadline(&self) -> Option<Duration>;
    fn channel(&self) -> &Handle;
}

impl<J: Job> Program<J>
where
    J::Event: Serialize,
    J::Request: DeserializeOwned,
{
    fn handle(&mut self, input: Input<J::Request>) -> Vec<InternetRequest> {
        let mut requests = Vec::new();
        for output in self.worker.handle(input, now()) {
            match output {
                Output::Program(event) => {
                    if let Some(problem) = J::problem(&event) {
                        log!("{problem:?}");
                    }
                    self.is_lost |= self.link.send(&event).is_err();
                }
                Output::Network(request) => requests.push(request),
            }
        }
        requests
    }
}

impl<J: Job> Client for Program<J>
where
    J::Event: Serialize,
    J::Request: DeserializeOwned,
{
    fn hear(&mut self, news: News) -> Vec<InternetRequest> {
        self.handle(news.for_any())
    }

    fn serve(&mut self) -> Option<Vec<InternetRequest>> {
        match self.link.receive() {
            Ok(request) => request.map(|(request, _)| self.handle(Input::Program(request))),
            Err(_) => {
                self.lose();
                None
            }
        }
    }

    fn flush(&mut self) {
        self.is_lost |= self.link.flush().is_err();
    }

    fn lose(&mut self) {
        self.is_lost = true;
    }

    fn is_lost(&self) -> bool {
        self.is_lost
    }

    fn is_behind(&self) -> bool {
        self.link.is_behind()
    }

    fn deadline(&self) -> Option<Duration> {
        self.worker.deadline()
    }

    fn channel(&self) -> &Handle {
        self.link.handle()
    }
}

struct Cell {
    manager: Link<ToManager, FromManager>,
    programs: Vec<Box<dyn Client>>,
    network: Option<Link<InternetRequest, ConnectionEvent>>,
    is_network_lost: bool,
    clock: Option<Link<TimeRequest, TimeEvent>>,
    date: Option<u64>,
    agreed_date: Option<u64>,
    /// Of the last program.
    series: u16,
}

fn main() {
    let mut cell = Cell {
        manager: Link::new(Handle::given(MANAGER)),
        programs: Vec::new(),
        network: None,
        is_network_lost: false,
        clock: None,
        date: None,
        agreed_date: None,
        series: 0,
    };
    loop {
        cell.serve_manager();
        cell.serve_clock();
        cell.serve_programs();
        cell.serve_network();
        cell.tell_all(&Input::Nothing);
        cell.forget_lost();
        cell.sleep();
    }
}

/// Builds for tests also trust `tests/certificates/root.pem`, to load something
/// from pretended servers. `tools/release.py` refuses to publish those.
fn roots() -> RootCertStore {
    let mut roots = RootCertStore {
        roots: webpki_roots::TLS_SERVER_ROOTS.to_vec(),
    };
    if let Some(test) = option_env!("EVOLOS_TEST_ROOT") {
        log!("this build trusts a server that is only for tests");
        let test = CertificateDer::from_pem_slice(test.as_bytes());
        let added = roots.add(test.expect("a certificate for tests"));
        added.expect("a root for tests");
    }
    roots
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
                    self.tell_all(&Input::Date(seconds));
                }
                (FromManager::Random(seed), _) => {
                    use_seed(seed);
                    if !is_secure() {
                        log!("this PC offers no secure random numbers");
                    }
                }
                (FromManager::Connect { service, version }, Some(channel))
                    if version == VERSION =>
                {
                    match service {
                        Service::Files => self.add::<File>(channel),
                        Service::Posts => self.add::<Post<PostPlace>>(channel),
                        Service::CloudPosts => self.add::<Post<CloudPlace>>(channel),
                        Service::Web => self.add::<WebFile>(channel),
                        Service::Internet | Service::Sites => {
                            // A question with a photo is encrypted at once.
                            self.network = Some(Link::new_long(channel));
                            self.is_network_lost = false;
                            self.tell_all(&Input::NetworkConnected);
                        }
                        Service::Time => self.clock = Some(Link::new(channel)),
                        _ => {}
                    }
                }
                _ => {}
            }
        }
    }

    fn add<J: Job + 'static>(&mut self, channel: Handle)
    where
        J::Event: Serialize,
        J::Request: DeserializeOwned,
    {
        if self.programs.len() == MOST_PROGRAMS {
            self.programs[0].lose();
            self.forget_lost();
        }
        self.series = self.series.wrapping_add(1);
        self.programs.push(Box::new(Program::<J> {
            worker: Worker::new(roots(), is_secure(), self.series),
            link: Link::new(channel),
            is_lost: false,
        }));
        let index = self.programs.len() - 1;
        if let Some(date) = self.date {
            self.tell(index, Input::Date(date));
        }
        if let Some(date) = self.agreed_date {
            self.tell(index, Input::AgreedDate(date));
        }
        if self.network.is_some() {
            self.tell(index, Input::NetworkConnected);
        }
    }

    fn serve_clock(&mut self) {
        for _ in 0..ROUND {
            match self.clock.as_mut().map(Link::receive) {
                Some(Ok(Some((TimeEvent::Time { started, source }, _)))) => {
                    if source == TimeSource::Network {
                        let date = started / 1000;
                        self.agreed_date = Some(date);
                        self.tell_all(&Input::AgreedDate(date));
                    }
                }
                Some(Err(_)) => self.clock = None,
                _ => break,
            }
        }
    }

    fn forget_lost(&mut self) {
        while let Some(index) = self.programs.iter().position(|program| program.is_lost()) {
            self.tell(index, Input::ProgramLost);
            self.programs.remove(index);
        }
    }

    fn serve_programs(&mut self) {
        for index in 0..self.programs.len() {
            self.programs[index].flush();
            for _ in 0..ROUND {
                // Each request can cause messages to the network.
                if self.is_network_behind() {
                    break;
                }
                let Some(requests) = self.programs[index].serve() else {
                    break;
                };
                self.ask_network(requests);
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
                self.tell_all(&Input::Busy);
                break;
            }
            match self.network.as_mut().map(Link::receive) {
                Some(Ok(Some((event, _)))) => {
                    self.tell_all(&Input::Network(event));
                }
                Some(Err(_)) => self.lose_network(),
                _ => break,
            }
        }
    }

    fn lose_network(&mut self) {
        self.network = None;
        self.is_network_lost = false;
        self.tell_all(&Input::NetworkLost);
    }

    fn tell_all(&mut self, news: &News) {
        for index in 0..self.programs.len() {
            self.tell(index, news.clone());
        }
    }

    fn tell(&mut self, index: usize, news: News) {
        let requests = self.programs[index].hear(news);
        self.ask_network(requests);
    }

    fn ask_network(&mut self, requests: Vec<InternetRequest>) {
        if let Some(network) = &mut self.network {
            for request in requests {
                self.is_network_lost |= network.send(&request).is_err();
            }
        }
    }

    fn is_program_behind(&self) -> bool {
        let mut programs = self.programs.iter();
        programs.any(|program| !program.is_lost() && program.is_behind())
    }

    fn is_network_behind(&self) -> bool {
        self.network.as_ref().is_some_and(Link::is_behind)
    }

    fn sleep(&self) {
        let mut handles = alloc::vec![self.manager.handle()];
        handles.extend(self.clock.as_ref().map(Link::handle));
        if !self.is_network_behind() {
            handles.extend(self.programs.iter().map(|program| program.channel()));
        }
        if !self.is_program_behind() {
            handles.extend(self.network.as_ref().map(Link::handle));
        }
        let deadlines = self.programs.iter();
        let deadline = deadlines.filter_map(|program| program.deadline()).min();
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
