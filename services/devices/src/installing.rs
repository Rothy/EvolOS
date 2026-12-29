//! Puts EvolOS Embedded on a board at USB, after a person agreed. See
//! docs/adr/0071-one-helper-for-old-devices.md

use alloc::{collections::VecDeque, string::String, vec::Vec};
use core::time::Duration;

use evolos_device::package::{MAX_HEAD, read_head};
use evolos_protocol::{BoardProblem, BoardStep, SerialEvent, SerialRequest};
use evolos_recognize::{Adapter, Details, Event, MEMORY, Order, SPEED, Visit, fresh};

use crate::{
    plugged::{STEP, to_driver},
    updating::{image, number, version},
};

const OPENING: Duration = Duration::from_secs(10);
/// Until the board answers with its new firmware.
const START: Duration = Duration::from_secs(3);

/// What is at a port, and can get EvolOS Embedded.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Place {
    pub port: u32,
    pub adapter: Option<Adapter>,
    pub chip: String,
    /// The version that runs there already. Then it keeps what it knows.
    pub runs: Option<String>,
}

/// Checked: the signature belongs to exactly this content.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FirmwareFile {
    pub version: String,
    pub content: Vec<u8>,
}

impl FirmwareFile {
    /// `None` if the file is damaged or for another chip.
    pub fn read(chip: &str, file: &[u8]) -> Option<FirmwareFile> {
        let length = u32::try_from(file.len()).ok()?;
        read_head(&file[..file.len().min(MAX_HEAD)], length)?;
        let version = version(chip, length, file)?;
        let content = image(file.into(), None)?.content;
        Some(FirmwareFile { version, content })
    }
}

pub struct Installing {
    pub id: u32,
    pub place: Place,
    stage: Stage,
    visit: Visit,
    pieces: VecDeque<(u32, Vec<u8>)>,
    /// How many there were.
    all: usize,
    problem: Option<BoardProblem>,
    due: Duration,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Stage {
    /// Nothing has happened to the board so far.
    Opening,
    Working,
    /// It has all of it and starts.
    Starting,
    Over,
}

#[derive(Debug, Default, PartialEq, Eq)]
pub struct Done {
    pub driver: Vec<SerialRequest>,
    pub chat: Vec<BoardStep>,
    /// The port is closed, and somebody should look what is there now.
    pub is_over: bool,
}

impl Installing {
    /// Also returns what the driver has to do first.
    pub fn new(
        id: u32,
        place: Place,
        file: Option<&[u8]>,
        now: Duration,
    ) -> Result<(Installing, SerialRequest), BoardProblem> {
        let file = file.and_then(|file| FirmwareFile::read(&place.chip, file));
        let file = file.ok_or(BoardProblem::NoFile)?;
        let is_newer = |runs: &String| number(&file.version) > number(runs);
        if !place.runs.as_ref().is_none_or(is_newer) {
            return Err(BoardProblem::NotNewer);
        }
        let pieces = fresh(&place.chip, &file.content, place.runs.is_some());
        let pieces = pieces.ok_or(BoardProblem::NoFile)?;
        let (port, speed) = (place.port, SPEED);
        let installing = Installing {
            id,
            visit: Visit::new(place.adapter),
            place,
            stage: Stage::Opening,
            all: pieces.len(),
            pieces: pieces.into(),
            problem: None,
            due: now + OPENING,
        };
        Ok((installing, SerialRequest::Open { port, speed }))
    }

    pub fn deadline(&self, now: Duration) -> Duration {
        match self.stage {
            Stage::Working => now + STEP,
            _ => self.due,
        }
    }

    /// Only events of its own port belong here.
    pub fn event(&mut self, event: SerialEvent, now: Duration) -> Done {
        let mut done = Done::default();
        match event {
            SerialEvent::Opened { .. } if self.stage == Stage::Opening => {
                self.stage = Stage::Working;
                self.work(&[], now, &mut done);
            }
            SerialEvent::Data { bytes, .. } => self.work(&bytes, now, &mut done),
            // Some boards disappear for a moment while they start.
            SerialEvent::Gone { .. } if self.stage == Stage::Starting => self.end(None, &mut done),
            SerialEvent::Gone { .. } => {
                self.end(Some(BoardProblem::Unplugged), &mut done);
            }
            SerialEvent::Refused { .. } => self.end(Some(BoardProblem::Busy), &mut done),
            _ => {}
        }
        done
    }

    pub fn time(&mut self, now: Duration) -> Done {
        let mut done = Done::default();
        match self.stage {
            Stage::Working => self.work(&[], now, &mut done),
            _ if now < self.due => {}
            Stage::Opening => self.end(Some(BoardProblem::Busy), &mut done),
            Stage::Starting => self.end(None, &mut done),
            Stage::Over => {}
        }
        done
    }

    fn work(&mut self, arrived: &[u8], now: Duration, done: &mut Done) {
        let mut arrived = arrived;
        while self.stage == Stage::Working {
            let step = self.visit.next(now, arrived);
            arrived = &[];
            to_driver(self.place.port, step.todo, &mut done.driver);
            let Some(event) = step.event else {
                break;
            };
            self.visited(event, now, done);
        }
    }

    fn visited(&mut self, event: Event, now: Duration, done: &mut Done) {
        match event {
            Event::Arrived(details) if self.fits(&details) => self.next_piece(),
            Event::Arrived(_) => self.give_up(BoardProblem::Unfit),
            Event::Written => {
                self.pieces.pop_front();
                let percent = (self.all - self.pieces.len()) * 100 / self.all;
                let percent = percent as u8;
                done.chat.push(BoardStep::Writing { percent });
                self.next_piece();
            }
            Event::Read(_) | Event::Failed => self.give_up(BoardProblem::Stopped),
            Event::Left if self.problem.is_none() => {
                let port = self.place.port;
                done.driver.push(SerialRequest::Close { port });
                done.chat.push(BoardStep::Starting);
                (self.stage, self.due) = (Stage::Starting, now + START);
            }
            Event::Left => {
                let problem = self.problem.take();
                self.end(problem, done);
            }
            Event::Silent => self.end(Some(BoardProblem::Silent), done),
        }
    }

    /// The chip says it itself, just before the first piece.
    fn fits(&self, details: &Details) -> bool {
        let is_same = details
            .chip
            .is_some_and(|chip| chip.name == self.place.chip);
        is_same && details.is_open() && details.memory.is_some_and(|memory| memory >= MEMORY)
    }

    fn next_piece(&mut self) {
        self.visit.order(match self.pieces.front() {
            Some((start, data)) => Order::Write(*start, data.clone()),
            None => Order::Leave,
        });
    }

    fn give_up(&mut self, problem: BoardProblem) {
        self.problem = Some(problem);
        self.visit.order(Order::Leave);
    }

    fn end(&mut self, problem: Option<BoardProblem>, done: &mut Done) {
        if matches!(self.stage, Stage::Opening | Stage::Working) {
            let port = self.place.port;
            done.driver.push(SerialRequest::Close { port });
        }
        self.stage = Stage::Over;
        done.is_over = true;
        done.chat.push(match problem {
            Some(problem) => BoardStep::Failed(problem),
            None => BoardStep::Done,
        });
    }
}
