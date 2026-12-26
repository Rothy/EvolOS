use crate::{
    http::{self, Head, Place},
    worker::{Job, STEP_LIMIT, Worker},
};
use alloc::vec::Vec;
use core::time::Duration;
use evolos_protocol::{FetchEvent, FetchProblem, FetchRequest, MAX_TEXT};

const MOST_MOVES: usize = 5;
const STEP: usize = 64 << 10;

/// Fetches one file at a time.
pub type Fetcher = Worker<File>;

pub struct File {
    /// The program has the bytes before.
    first: u64,
    moves: usize,
    stage: Stage,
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

impl Job for File {
    type Request = FetchRequest;
    type Event = FetchEvent;

    fn failed(id: u32, problem: FetchProblem) -> FetchEvent {
        FetchEvent::Failed { id, problem }
    }

    fn problem(event: &FetchEvent) -> Option<FetchProblem> {
        match event {
            FetchEvent::Failed { problem, .. } => Some(*problem),
            _ => None,
        }
    }

    fn asked(worker: &mut Fetcher, request: FetchRequest, now: Duration) {
        match request {
            FetchRequest::Get { id, address } => worker.get(id, &address, 0, now),
            FetchRequest::GetRest { id, address, start } => worker.get(id, &address, start, now),
            FetchRequest::Stop => worker.stop(),
        }
    }

    fn answered(
        worker: &mut Fetcher,
        mut data: Vec<u8>,
        now: Duration,
    ) -> Result<(), FetchProblem> {
        let Some(task) = &mut worker.task else {
            return Ok(());
        };
        let (id, first) = (task.id, task.job.first);
        if let Stage::Head(answer) = &mut task.job.stage {
            answer.append(&mut data);
            let found = http::head(answer).map_err(|_| FetchProblem::Broken)?;
            let Some((head, end)) = found else {
                return Ok(());
            };
            match head {
                Head::File { start, size } if start == first => {
                    data = answer.split_off(end);
                    task.job.stage = Stage::File {
                        left: size,
                        arrived: 0,
                    };
                    task.deadline = now + STEP_LIMIT;
                    let size = size as u64;
                    worker.tell(FetchEvent::Found { id, size });
                }
                Head::Moved(place) => {
                    task.job.moves += 1;
                    task.job.stage = Stage::Head(Vec::new());
                    if task.job.moves > MOST_MOVES {
                        return Err(FetchProblem::Broken);
                    }
                    let request = place.request(first).into_bytes();
                    worker.open(place.server, request);
                    return Ok(());
                }
                Head::File { .. } => return Err(FetchProblem::Broken),
                Head::Refused(status) => return Err(FetchProblem::Refused(status)),
            }
        }
        let Some(task) = &mut worker.task else {
            return Ok(());
        };
        if let Stage::File { left, arrived } = &mut task.job.stage {
            *left = left.checked_sub(data.len()).ok_or(FetchProblem::Broken)?;
            *arrived += data.len();
            if *arrived >= STEP {
                *arrived = 0;
                task.deadline = now + STEP_LIMIT;
            }
            let is_complete = *left == 0;
            for part in data.chunks(MAX_TEXT) {
                let data = part.to_vec();
                worker.tell(FetchEvent::Data { id, data });
            }
            if is_complete {
                worker.stop();
                worker.tell(FetchEvent::Done { id });
            }
        }
        Ok(())
    }
}

impl Fetcher {
    fn get(&mut self, id: u32, address: &str, first: u64, now: Duration) {
        let place = Place::parse(address).ok_or(FetchProblem::Address);
        match place.and_then(|place| self.check(now).map(|()| place)) {
            Ok(place) => {
                let file = File {
                    first,
                    moves: 0,
                    stage: Stage::Head(Vec::new()),
                };
                self.begin(id, file, now);
                let request = place.request(first).into_bytes();
                self.open(place.server, request);
            }
            Err(problem) => {
                self.stop();
                self.tell(FetchEvent::Failed { id, problem });
            }
        }
    }
}
