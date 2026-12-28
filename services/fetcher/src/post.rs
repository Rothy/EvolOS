//! Sends something to a place that the program names, and passes on the answer.
//! Which places there are is in `places`.

use crate::{
    http::{self, Body},
    worker::{Job, START_LIMIT, STEP_LIMIT, Worker},
};
use alloc::{format, string::String, vec::Vec};
use core::time::Duration;
use evolos_protocol::{FetchProblem, MAX_POST, MAX_TEXT, PostEvent, PostRequest};
use places::Place;

mod places;
#[cfg(test)]
mod tests;

/// Sends one thing at a time and never sends it a second time by itself.
pub type Poster<P> = Worker<Post<P>>;

pub struct Post<P> {
    stage: Stage<P>,
}

enum Stage<P> {
    /// Waits until everything is here that has to be sent.
    Collecting {
        place: P,
        key: String,
        size: usize,
        data: Vec<u8>,
    },
    /// What came of the head of the answer.
    Head(Vec<u8>),
    Answer(Body),
}

impl<P: Place> Job for Post<P> {
    type Request = PostRequest<P>;
    type Event = PostEvent;

    const PATIENCE: Option<Duration> = P::PATIENCE;

    fn failed(id: u32, problem: FetchProblem) -> PostEvent {
        PostEvent::Failed { id, problem }
    }

    fn problem(event: &PostEvent) -> Option<FetchProblem> {
        match event {
            PostEvent::Failed { problem, .. } => Some(*problem),
            _ => None,
        }
    }

    fn asked(worker: &mut Poster<P>, request: PostRequest<P>, now: Duration) {
        match request {
            PostRequest::Post {
                id,
                place,
                key,
                size,
            } => worker.post(id, place, key, size as usize, now),
            PostRequest::Data { id, data } => worker.collect(id, &data, now),
            PostRequest::Stop => worker.stop(),
        }
    }

    fn answered(
        worker: &mut Poster<P>,
        mut data: Vec<u8>,
        now: Duration,
    ) -> Result<(), FetchProblem> {
        let Some(task) = &mut worker.task else {
            return Ok(());
        };
        let id = task.id;
        if let Stage::Head(answer) = &mut task.job.stage {
            answer.append(&mut data);
            let found = http::answer(answer, P::MOST_ANSWER).map_err(|_| FetchProblem::Broken)?;
            let Some((status, body, end)) = found else {
                return Ok(());
            };
            data = answer.split_off(end);
            task.job.stage = Stage::Answer(body);
            task.deadline = now + STEP_LIMIT;
            worker.tell(PostEvent::Answer { id, status });
        }
        let Some(task) = &mut worker.task else {
            return Ok(());
        };
        if let Some(patience) = P::PATIENCE {
            task.deadline = now + patience;
        }
        if let Stage::Answer(body) = &mut task.job.stage {
            let part = body.read(&data).map_err(|_| FetchProblem::Broken)?;
            let is_complete = body.is_complete();
            for part in part.chunks(MAX_TEXT) {
                let data = part.to_vec();
                worker.tell(PostEvent::Data { id, data });
            }
            if is_complete {
                worker.stop();
                worker.tell(PostEvent::Done { id });
            }
        }
        Ok(())
    }
}

impl<P: Place> Poster<P> {
    fn post(&mut self, id: u32, place: P, key: String, size: usize, now: Duration) {
        let most = if place.only_answers() { 0 } else { MAX_POST };
        let is_good = is_right(&place, &key) && size <= most;
        let checked = match is_good {
            true => self.check(now),
            false => Err(FetchProblem::Address),
        };
        if let Err(problem) = checked {
            self.stop();
            return self.tell(PostEvent::Failed { id, problem });
        }
        let stage = Stage::Collecting {
            place,
            key,
            size,
            data: Vec::new(),
        };
        self.begin(id, Post { stage }, now);
        self.collect(id, &[], now);
    }

    fn collect(&mut self, from: u32, part: &[u8], now: Duration) {
        let Some(task) = self.task.as_mut().filter(|task| task.id == from) else {
            return;
        };
        let Stage::Collecting {
            place,
            key,
            size,
            data,
        } = &mut task.job.stage
        else {
            // More than announced.
            return self.fail(FetchProblem::Address);
        };
        data.extend_from_slice(part);
        if data.len() > *size {
            return self.fail(FetchProblem::Address);
        }
        if data.len() == *size {
            let (server, head) = head(place, key, *size);
            let request = [head.as_bytes(), data].concat();
            task.job.stage = Stage::Head(Vec::new());
            task.deadline = now + START_LIMIT;
            self.open(server, request);
        }
    }
}

/// A key only goes where it belongs, and cannot bring lines of its own.
fn is_right(place: &impl Place, key: &str) -> bool {
    let is_key =
        (1..=MAX_TEXT).contains(&key.len()) && key.bytes().all(|letter| letter.is_ascii_graphic());
    place.is_right()
        && if place.has_key() {
            is_key
        } else {
            key.is_empty()
        }
}

/// The server and the start of what it gets.
fn head(place: &impl Place, key: &str, size: usize) -> (String, String) {
    let (server, path, fields) = place.head(key);
    let (method, length) = match place.only_answers() {
        true => ("GET", String::new()),
        false => ("POST", format!("Content-Length: {size}\r\n")),
    };
    let head = format!(
        "{method} {path} HTTP/1.1\r\nHost: {server}\r\nUser-Agent: EvolOS\r\n\
         Accept-Encoding: identity\r\n{fields}{length}Connection: close\r\n\r\n"
    );
    (server.into(), head)
}
