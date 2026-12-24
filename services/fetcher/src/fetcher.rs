use crate::{
    http::{self, Head, Place},
    tls::{self, Tls},
};
use alloc::vec::Vec;
use core::time::Duration;
use evolos_protocol::{
    ConnectionEvent, FetchEvent, FetchProblem, FetchRequest, InternetRequest, MADE, MAX_TEXT,
};
use rustls::RootCertStore;

const MOST_MOVES: usize = 5;
/// How long it may take until the file begins, wherever it is.
const START_LIMIT: Duration = Duration::from_secs(30);
/// How long each step of the file may take. Slower is as good as broken.
const STEP_LIMIT: Duration = Duration::from_secs(20);
const STEP: usize = 64 << 10;

pub enum Input {
    /// When the PC started, in seconds since 1970, by its own clock.
    Date(u64),
    /// The same, as several time servers agreed.
    AgreedDate(u64),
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
    agreed_date: Option<u64>,
    series: u16,
    /// Number of the last connection in the series.
    connection: u16,
    transfer: Option<Transfer>,
    outputs: Vec<Output>,
}

struct Transfer {
    id: u32,
    place: Place,
    /// The program has the bytes before.
    first: u64,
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
    ///
    /// Several fetchers can share a network if each has its own `series`, from
    /// which it takes the numbers of its connections.
    pub fn new(roots: RootCertStore, has_random: bool, series: u16) -> Fetcher {
        Fetcher {
            roots,
            has_random,
            has_network: false,
            date: None,
            agreed_date: None,
            series,
            connection: 0,
            transfer: None,
            outputs: Vec::new(),
        }
    }

    pub fn handle(&mut self, input: Input, now: Duration) -> Vec<Output> {
        match input {
            Input::Date(date) => self.date = Some(date),
            Input::AgreedDate(date) => self.agreed_date = Some(date),
            Input::Program(FetchRequest::Get { id, address }) => self.get(id, &address, 0, now),
            Input::Program(FetchRequest::GetRest { id, address, start }) => {
                self.get(id, &address, start, now);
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

    fn get(&mut self, id: u32, address: &str, first: u64, now: Duration) {
        self.stop();
        match self.check(address, now) {
            Ok(place) => self.start(id, place, first, now + START_LIMIT),
            Err(problem) => self.tell(FetchEvent::Failed { id, problem }),
        }
    }

    fn check(&self, address: &str, now: Duration) -> Result<Place, FetchProblem> {
        let place = Place::parse(address).ok_or(FetchProblem::Address)?;
        if self.seconds(now).is_none() {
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

    fn start(&mut self, id: u32, place: Place, first: u64, deadline: Duration) {
        self.connection = self.connection.wrapping_add(1);
        let connection = u32::from(self.series) << 16 | u32::from(self.connection);
        self.outputs.push(Output::Network(InternetRequest::Open {
            id: connection,
            server: place.server.clone(),
        }));
        self.transfer = Some(Transfer {
            id,
            place,
            first,
            moves: 0,
            connection,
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
            ConnectionEvent::Offline { id } if Some(id) == connection => Err(FetchProblem::Offline),
            _ => return,
        };
        if let Err(problem) = result {
            self.fail(problem);
        }
    }

    fn ask(&mut self, now: Duration) -> Result<(), FetchProblem> {
        let seconds = self.seconds(now).ok_or(FetchProblem::Date)?;
        let Some(transfer) = &mut self.transfer else {
            return Ok(());
        };
        let settings = tls::settings(self.roots.clone(), seconds);
        let mut tls = Tls::new(settings, &transfer.place.server)?;
        tls.write(transfer.place.request(transfer.first).as_bytes())?;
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
            let Some((head, end)) = found else {
                return Ok(());
            };
            match head {
                Head::File { start, size } if start == transfer.first => {
                    data = answer.split_off(end);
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
                    let (first, deadline) = (transfer.first, transfer.deadline);
                    self.stop();
                    self.start(id, place, first, deadline);
                    if let Some(transfer) = &mut self.transfer {
                        transfer.moves = moves;
                    }
                    return Ok(());
                }
                Head::File { .. } => return Err(FetchProblem::Broken),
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
