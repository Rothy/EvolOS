use crate::{
    http::{self, Head, Place},
    tls::{self, Tls},
};
use alloc::vec::Vec;
use core::time::Duration;
use evolos_protocol::{
    ConnectionEvent, FetchEvent, FetchProblem, FetchRequest, InternetRequest, MAX_TEXT,
};
use rustls::RootCertStore;

const MOST_MOVES: usize = 5;
/// How long it may take until the file begins, wherever it is.
const START_LIMIT: Duration = Duration::from_secs(30);
/// How long each step of the file may take. Slower is as good as broken.
const STEP_LIMIT: Duration = Duration::from_secs(20);
const STEP: usize = 64 << 10;

pub enum Input {
    /// When the PC started, in seconds since 1970.
    Date(u64),
    Program(FetchRequest),
    ProgramLost,
    Network(ConnectionEvent),
    NetworkConnected,
    NetworkLost,
    /// The program does not listen, so the server is not to blame for silence.
    Busy,
    Nothing,
}

#[derive(Debug, PartialEq, Eq)]
pub enum Output {
    Program(FetchEvent),
    Network(InternetRequest),
}

/// Fetches one file at a time.
pub struct Fetcher {
    roots: RootCertStore,
    has_random: bool,
    has_network: bool,
    date: Option<u64>,
    /// Number of the last connection.
    connection: u32,
    transfer: Option<Transfer>,
    outputs: Vec<Output>,
}

struct Transfer {
    id: u32,
    place: Place,
    moves: usize,
    connection: u32,
    /// Begins once the connection is open.
    tls: Option<Tls>,
    stage: Stage,
    deadline: Duration,
}

enum Stage {
    /// What came of the head of the answer.
    Head(Vec<u8>),
    File {
        left: usize,
        /// What came since the deadline was set.
        arrived: usize,
    },
}

impl Fetcher {
    /// Servers have to prove their name to one of these roots.
    pub fn new(roots: RootCertStore, has_random: bool) -> Fetcher {
        Fetcher {
            roots,
            has_random,
            has_network: false,
            date: None,
            connection: 0,
            transfer: None,
            outputs: Vec::new(),
        }
    }

    pub fn handle(&mut self, input: Input, now: Duration) -> Vec<Output> {
        match input {
            Input::Date(date) => self.date = Some(date),
            Input::Program(FetchRequest::Get { id, address }) => {
                self.stop();
                match self.check(&address) {
                    Ok(place) => self.start(id, place, now + START_LIMIT),
                    Err(problem) => self.tell(FetchEvent::Failed { id, problem }),
                }
            }
            Input::Program(FetchRequest::Stop) | Input::ProgramLost => self.stop(),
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
                if let Some(transfer) = &mut self.transfer {
                    transfer.deadline = now + STEP_LIMIT;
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
        self.transfer.as_ref().map(|transfer| transfer.deadline)
    }

    fn check(&self, address: &str) -> Result<Place, FetchProblem> {
        let place = Place::parse(address).ok_or(FetchProblem::Address)?;
        if self.date.is_none() {
            return Err(FetchProblem::Date);
        }
        if !self.has_random {
            return Err(FetchProblem::Random);
        }
        if !self.has_network {
            return Err(FetchProblem::Unreachable);
        }
        Ok(place)
    }

    fn start(&mut self, id: u32, place: Place, deadline: Duration) {
        self.connection = self.connection.wrapping_add(1);
        self.outputs.push(Output::Network(InternetRequest::Open {
            id: self.connection,
            server: place.server.clone(),
        }));
        self.transfer = Some(Transfer {
            id,
            place,
            moves: 0,
            connection: self.connection,
            tls: None,
            stage: Stage::Head(Vec::new()),
            deadline,
        });
    }

    fn stop(&mut self) {
        if let Some(Transfer { connection, .. }) = self.transfer.take() {
            let close = InternetRequest::Close { id: connection };
            self.outputs.push(Output::Network(close));
        }
    }

    fn fail(&mut self, problem: FetchProblem) {
        if let Some(&Transfer { id, .. }) = self.transfer.as_ref() {
            self.stop();
            self.tell(FetchEvent::Failed { id, problem });
        }
    }

    /// The connection is over, or as good as over.
    fn lose(&mut self) {
        let has_answered = |transfer: &Transfer| transfer.tls.is_some();
        self.fail(if self.transfer.as_ref().is_some_and(has_answered) {
            FetchProblem::Broken
        } else {
            FetchProblem::Unreachable
        });
    }

    fn tell(&mut self, event: FetchEvent) {
        self.outputs.push(Output::Program(event));
    }

    fn network(&mut self, event: ConnectionEvent, now: Duration) {
        let connection = self.transfer.as_ref().map(|transfer| transfer.connection);
        let result = match event {
            ConnectionEvent::Opened { id } if Some(id) == connection => self.ask(now),
            ConnectionEvent::Data { id, data } if Some(id) == connection => self.read(&data, now),
            ConnectionEvent::Closed { id } if Some(id) == connection => return self.lose(),
            _ => return,
        };
        if let Err(problem) = result {
            self.fail(problem);
        }
    }

    fn ask(&mut self, now: Duration) -> Result<(), FetchProblem> {
        let Some(transfer) = &mut self.transfer else {
            return Ok(());
        };
        let date = self.date.ok_or(FetchProblem::Date)?;
        let settings = tls::settings(self.roots.clone(), date.saturating_add(now.as_secs()));
        let mut tls = Tls::new(settings, &transfer.place.server)?;
        tls.write(transfer.place.request().as_bytes())?;
        send(&mut tls, transfer.connection, &mut self.outputs);
        transfer.tls = Some(tls);
        Ok(())
    }

    fn read(&mut self, data: &[u8], now: Duration) -> Result<(), FetchProblem> {
        let Some(transfer) = &mut self.transfer else {
            return Ok(());
        };
        let tls = transfer.tls.as_mut().ok_or(FetchProblem::Broken)?;
        tls.arrived(data)?;
        send(tls, transfer.connection, &mut self.outputs);
        let received = tls.take_received();
        let has_ended = tls.has_ended();
        self.answer(received, now)?;
        // After a move there is a new transfer that has not begun yet.
        let waits_for_more = |transfer: &Transfer| transfer.tls.is_some();
        if has_ended && self.transfer.as_ref().is_some_and(waits_for_more) {
            return Err(FetchProblem::Broken);
        }
        Ok(())
    }

    /// Takes a part of the answer, already decrypted.
    fn answer(&mut self, mut data: Vec<u8>, now: Duration) -> Result<(), FetchProblem> {
        let Some(transfer) = &mut self.transfer else {
            return Ok(());
        };
        let id = transfer.id;
        if let Stage::Head(answer) = &mut transfer.stage {
            answer.append(&mut data);
            let found = http::head(answer).map_err(|_| FetchProblem::Broken)?;
            let Some((head, start)) = found else {
                return Ok(());
            };
            match head {
                Head::File(size) => {
                    data = answer.split_off(start);
                    transfer.stage = Stage::File {
                        left: size,
                        arrived: 0,
                    };
                    transfer.deadline = now + STEP_LIMIT;
                    let size = size as u64;
                    self.outputs
                        .push(Output::Program(FetchEvent::Found { id, size }));
                }
                Head::Moved(place) => {
                    let moves = transfer.moves + 1;
                    if moves > MOST_MOVES {
                        return Err(FetchProblem::Broken);
                    }
                    let deadline = transfer.deadline;
                    self.stop();
                    self.start(id, place, deadline);
                    if let Some(transfer) = &mut self.transfer {
                        transfer.moves = moves;
                    }
                    return Ok(());
                }
                Head::Refused(status) => return Err(FetchProblem::Refused(status)),
            }
        }
        if let Stage::File { left, arrived } = &mut transfer.stage {
            *left = left.checked_sub(data.len()).ok_or(FetchProblem::Broken)?;
            *arrived += data.len();
            if *arrived >= STEP {
                *arrived = 0;
                transfer.deadline = now + STEP_LIMIT;
            }
            let is_complete = *left == 0;
            for part in data.chunks(MAX_TEXT) {
                let data = part.to_vec();
                self.tell(FetchEvent::Data { id, data });
            }
            if is_complete {
                self.stop();
                self.tell(FetchEvent::Done { id });
            }
        }
        Ok(())
    }
}

fn send(tls: &mut Tls, id: u32, outputs: &mut Vec<Output>) {
    for part in tls.take_outgoing().chunks(MAX_TEXT) {
        let data = part.to_vec();
        outputs.push(Output::Network(InternetRequest::Send { id, data }));
    }
}
