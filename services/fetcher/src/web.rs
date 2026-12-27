//! Fetches the files of web pages, one at a time. It asks without cookies and
//! goes nowhere by itself, because a person agreed to one site only.

use crate::{
    http::{self, Body, Found, Place},
    worker::{Job, STEP_LIMIT, Worker},
};
use alloc::vec::Vec;
use core::time::Duration;
use evolos_protocol::{FetchProblem, MAX_TEXT, WebEvent, WebRequest};

/// Whoever asks can have a smaller limit.
const MOST_FILE: usize = 16 << 20;
const STEP: usize = 64 << 10;

pub struct WebFile {
    place: Place,
    stage: Stage,
}

enum Stage {
    /// What came of the head of the answer.
    Head(Vec<u8>),
    File {
        body: Body,
        /// What came since the deadline was set.
        arrived: usize,
    },
}

impl Job for WebFile {
    type Request = WebRequest;
    type Event = WebEvent;

    fn failed(id: u32, problem: FetchProblem) -> WebEvent {
        WebEvent::Failed { id, problem }
    }

    fn problem(event: &WebEvent) -> Option<FetchProblem> {
        match event {
            WebEvent::Failed { problem, .. } => Some(*problem),
            _ => None,
        }
    }

    fn asked(worker: &mut Worker<WebFile>, request: WebRequest, now: Duration) {
        let WebRequest::Get { id, address } = request else {
            return worker.stop();
        };
        let place = Place::parse(&address).ok_or(FetchProblem::Address);
        match place.and_then(|place| worker.check(now).map(|()| place)) {
            Ok(place) => {
                let file = WebFile {
                    place: place.clone(),
                    stage: Stage::Head(Vec::new()),
                };
                worker.begin(id, file, now);
                let request = place.request(0).into_bytes();
                worker.open(place.server, request);
            }
            Err(problem) => {
                worker.stop();
                worker.tell(WebEvent::Failed { id, problem });
            }
        }
    }

    fn answered(
        worker: &mut Worker<WebFile>,
        mut data: Vec<u8>,
        now: Duration,
    ) -> Result<(), FetchProblem> {
        let Some(task) = &mut worker.task else {
            return Ok(());
        };
        let id = task.id;
        let WebFile { place, stage } = &mut task.job;
        if let Stage::Head(answer) = stage {
            answer.append(&mut data);
            let found = http::found(answer, place, MOST_FILE).map_err(|_| FetchProblem::Broken)?;
            let Some((found, end)) = found else {
                return Ok(());
            };
            match found {
                Found::File { kind, body } => {
                    data = answer.split_off(end);
                    *stage = Stage::File { body, arrived: 0 };
                    task.deadline = now + STEP_LIMIT;
                    worker.tell(WebEvent::Found { id, kind });
                }
                Found::Moved(address) => {
                    worker.stop();
                    worker.tell(WebEvent::Moved { id, address });
                    return Ok(());
                }
                Found::Refused(status) => return Err(FetchProblem::Refused(status)),
            }
        }
        let Some(task) = &mut worker.task else {
            return Ok(());
        };
        if let Stage::File { body, arrived } = &mut task.job.stage {
            let content = body.read(&data).map_err(|_| FetchProblem::Broken)?;
            *arrived += data.len();
            if *arrived >= STEP {
                *arrived = 0;
                task.deadline = now + STEP_LIMIT;
            }
            let is_complete = body.is_complete();
            for part in content.chunks(MAX_TEXT) {
                let data = part.to_vec();
                worker.tell(WebEvent::Data { id, data });
            }
            if is_complete {
                worker.stop();
                worker.tell(WebEvent::Done { id });
            }
        }
        Ok(())
    }

    /// Some servers do not say how much follows. That the end is not a cut, the
    /// encryption proves.
    fn ended(worker: &mut Worker<WebFile>) -> Result<(), FetchProblem> {
        match worker.task.as_ref().map(|task| (task.id, &task.job.stage)) {
            Some((id, Stage::File { body, .. })) if body.ends_with_connection() => {
                worker.stop();
                worker.tell(WebEvent::Done { id });
                Ok(())
            }
            _ => Err(FetchProblem::Broken),
        }
    }
}

#[cfg(test)]
mod tests;
