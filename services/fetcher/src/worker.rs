//! Does one job at a time over an encrypted connection. What the job is, the
//! modules `fetcher`, `post` and `web` say.

use crate::tls::{self, Tls};
use alloc::{string::String, vec::Vec};
use core::{convert::Infallible, time::Duration};
use evolos_protocol::{ConnectionEvent, FetchEvent, FetchProblem, FetchRequest, InternetRequest};
use evolos_protocol::{MADE, MAX_TEXT};
use rustls::RootCertStore;

/// How long it may take until the answer begins, wherever it is.
pub(crate) const START_LIMIT: Duration = Duration::from_secs(30);
/// How long each step of the answer may take. Slower is as good as broken.
pub(crate) const STEP_LIMIT: Duration = Duration::from_secs(20);

#[derive(Clone)]
pub enum Input<R = FetchRequest> {
    /// When the PC started, in seconds since 1970, by its own clock.
    Date(u64),
    /// The same, as several time servers agreed.
    AgreedDate(u64),
    Program(R),
    ProgramLost,
    Network(ConnectionEvent),
    NetworkConnected,
    NetworkLost,
    /// The program does not listen, so the server is not to blame for silence.
    Busy,
    Nothing,
}

impl Input<Infallible> {
    /// What does not come from a program means the same for every job.
    pub fn for_any<R>(self) -> Input<R> {
        match self {
            Input::Date(date) => Input::Date(date),
            Input::AgreedDate(date) => Input::AgreedDate(date),
            Input::Program(never) => match never {},
            Input::ProgramLost => Input::ProgramLost,
            Input::Network(event) => Input::Network(event),
            Input::NetworkConnected => Input::NetworkConnected,
            Input::NetworkLost => Input::NetworkLost,
            Input::Busy => Input::Busy,
            Input::Nothing => Input::Nothing,
        }
    }
}

#[derive(Debug, PartialEq, Eq)]
pub enum Output<E = FetchEvent> {
    Program(E),
    Network(InternetRequest),
}

/// One kind of work, and how far it is.
pub trait Job: Sized {
    type Request;
    type Event;

    /// How long a server may be silent after it got the request, if that is
    /// longer than usual.
    const PATIENCE: Option<Duration> = None;

    fn failed(id: u32, problem: FetchProblem) -> Self::Event;

    /// The other way round.
    fn problem(event: &Self::Event) -> Option<FetchProblem>;

    fn asked(worker: &mut Worker<Self>, request: Self::Request, now: Duration);

    /// Takes a part of the answer, already decrypted.
    fn answered(
        worker: &mut Worker<Self>,
        data: Vec<u8>,
        now: Duration,
    ) -> Result<(), FetchProblem>;

    /// The server ends the answer, although the job is not done.
    fn ended(_worker: &mut Worker<Self>) -> Result<(), FetchProblem> {
        Err(FetchProblem::Broken)
    }
}

pub struct Worker<J: Job> {
    roots: RootCertStore,
    has_random: bool,
    has_network: bool,
    date: Option<u64>,
    agreed_date: Option<u64>,
    series: u16,
    /// Number of the last connection in the series.
    connection: u16,
    pub(crate) task: Option<Task<J>>,
    outputs: Vec<Output<J::Event>>,
}

pub(crate) struct Task<J> {
    pub id: u32,
    pub job: J,
    pub deadline: Duration,
    connection: Option<Connection>,
}

struct Connection {
    id: u32,
    server: String,
    request: Vec<u8>,
    /// Begins once the connection is open.
    tls: Option<Tls>,
}

impl<J: Job> Worker<J> {
    /// Servers have to prove their name to one of these roots.
    ///
    /// Several workers can share a network if each has its own `series`, from
    /// which it takes the numbers of its connections.
    pub fn new(roots: RootCertStore, has_random: bool, series: u16) -> Self {
        Worker {
            roots,
            has_random,
            has_network: false,
            date: None,
            agreed_date: None,
            series,
            connection: 0,
            task: None,
            outputs: Vec::new(),
        }
    }

    pub fn handle(&mut self, input: Input<J::Request>, now: Duration) -> Vec<Output<J::Event>> {
        match input {
            Input::Date(date) => self.date = Some(date),
            Input::AgreedDate(date) => self.agreed_date = Some(date),
            Input::Program(request) => J::asked(self, request, now),
            Input::ProgramLost => self.stop(),
            Input::Network(event) => self.network(event, now),
            Input::NetworkConnected => {
                self.has_network = true;
                self.lose();
            }
            Input::NetworkLost => {
                self.has_network = false;
                self.lose();
            }
            Input::Busy => {
                if let Some(task) = &mut self.task {
                    task.deadline = task.deadline.max(now + STEP_LIMIT);
                }
            }
            Input::Nothing => {
                if self.deadline().is_some_and(|deadline| now >= deadline) {
                    self.lose();
                }
            }
        }
        core::mem::take(&mut self.outputs)
    }

    /// When to come back with [`Input::Nothing`].
    pub fn deadline(&self) -> Option<Duration> {
        self.task.as_ref().map(|task| task.deadline)
    }

    /// Whether anything can be reached at all.
    pub(crate) fn check(&self, now: Duration) -> Result<(), FetchProblem> {
        if self.seconds(now).is_none() {
            return Err(FetchProblem::Date);
        }
        if !self.has_random {
            return Err(FetchProblem::Random);
        }
        if !self.has_network {
            return Err(FetchProblem::Unreachable);
        }
        Ok(())
    }

    /// The time for certificates. Nothing proves what time servers say, so
    /// they only count if the clock of this PC cannot be right.
    fn seconds(&self, now: Duration) -> Option<u64> {
        let at = |started: Option<u64>| Some(started?.saturating_add(now.as_secs()));
        let is_possible = |seconds: &u64| *seconds >= MADE;
        let own = at(self.date);
        let possible = own.filter(is_possible);
        let agreed = at(self.agreed_date).filter(is_possible);
        possible.or(agreed).or(own)
    }

    pub(crate) fn begin(&mut self, id: u32, job: J, now: Duration) {
        self.stop();
        self.task = Some(Task {
            id,
            job,
            deadline: now + START_LIMIT,
            connection: None,
        });
    }

    /// Sends the request as soon as the server has proved who it is. Closes the
    /// connection before.
    pub(crate) fn open(&mut self, server: String, request: Vec<u8>) {
        self.close();
        let Some(task) = &mut self.task else {
            return;
        };
        self.connection = self.connection.wrapping_add(1);
        let id = u32::from(self.series) << 16 | u32::from(self.connection);
        self.outputs.push(Output::Network(InternetRequest::Open {
            id,
            server: server.clone(),
        }));
        task.connection = Some(Connection {
            id,
            server,
            request,
            tls: None,
        });
    }

    fn close(&mut self) {
        let connection = self.task.as_mut().and_then(|task| task.connection.take());
        if let Some(Connection { id, .. }) = connection {
            let close = InternetRequest::Close { id };
            self.outputs.push(Output::Network(close));
        }
    }

    pub(crate) fn stop(&mut self) {
        self.close();
        self.task = None;
    }

    pub(crate) fn fail(&mut self, problem: FetchProblem) {
        if let Some(&Task { id, .. }) = self.task.as_ref() {
            self.stop();
            self.tell(J::failed(id, problem));
        }
    }

    fn is_secured(&self) -> bool {
        let connection = self.task.as_ref().and_then(|task| task.connection.as_ref());
        connection.is_some_and(|connection| connection.tls.is_some())
    }

    /// The connection is over, or as good as over.
    fn lose(&mut self) {
        self.fail(if self.is_secured() {
            FetchProblem::Broken
        } else {
            FetchProblem::Unreachable
        });
    }

    pub(crate) fn tell(&mut self, event: J::Event) {
        self.outputs.push(Output::Program(event));
    }

    fn network(&mut self, event: ConnectionEvent, now: Duration) {
        let connection = self.task.as_ref().and_then(|task| task.connection.as_ref());
        let connection = connection.map(|connection| connection.id);
        let result = match event {
            ConnectionEvent::Opened { id } if Some(id) == connection => self.ask(now),
            ConnectionEvent::Data { id, data } if Some(id) == connection => self.read(&data, now),
            ConnectionEvent::Closed { id } if Some(id) == connection => return self.lose(),
            ConnectionEvent::Offline { id } if Some(id) == connection && !self.is_secured() => {
                Err(FetchProblem::Offline)
            }
            ConnectionEvent::Offline { id } if Some(id) == connection => return self.lose(),
            _ => return,
        };
        if let Err(problem) = result {
            self.fail(problem);
        }
    }

    fn ask(&mut self, now: Duration) -> Result<(), FetchProblem> {
        let seconds = self.seconds(now).ok_or(FetchProblem::Date)?;
        let Some(task) = &mut self.task else {
            return Ok(());
        };
        let connection = task.connection.as_mut();
        // Whoever opens a connection twice does not get the request twice.
        let Some(connection) = connection.filter(|connection| connection.tls.is_none()) else {
            return Ok(());
        };
        let settings = tls::settings(self.roots.clone(), seconds);
        let mut tls = Tls::new(settings, &connection.server)?;
        tls.write(&core::mem::take(&mut connection.request))?;
        send(&mut tls, connection.id, &mut self.outputs);
        connection.tls = Some(tls);
        Ok(())
    }

    fn read(&mut self, data: &[u8], now: Duration) -> Result<(), FetchProblem> {
        let Some(task) = &mut self.task else {
            return Ok(());
        };
        let Some(connection) = &mut task.connection else {
            return Ok(());
        };
        let tls = connection.tls.as_mut().ok_or(FetchProblem::Broken)?;
        let was_ready = tls.is_ready();
        tls.arrived(data)?;
        if let Some(patience) = J::PATIENCE.filter(|_| !was_ready && tls.is_ready()) {
            task.deadline = now + patience;
        }
        send(tls, connection.id, &mut self.outputs);
        let received = tls.take_received();
        let has_ended = tls.has_ended();
        J::answered(self, received, now)?;
        // After a move there is a new connection that has not begun yet.
        if has_ended && self.is_secured() {
            return J::ended(self);
        }
        Ok(())
    }
}

fn send<E>(tls: &mut Tls, id: u32, outputs: &mut Vec<Output<E>>) {
    for part in tls.take_outgoing().chunks(MAX_TEXT) {
        let data = part.to_vec();
        outputs.push(Output::Network(InternetRequest::Send { id, data }));
    }
}
