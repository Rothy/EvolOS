//! Sends something to one of three places at GitHub. Nobody can name another
//! one, and only the last of them gets a key.

use crate::{
    http::{self, Body},
    worker::{Job, START_LIMIT, STEP_LIMIT, Worker},
};
use alloc::{format, string::String, vec::Vec};
use core::time::Duration;
use evolos_protocol::{FetchProblem, MAX_POST, MAX_TEXT, PostEvent, PostPlace, PostRequest};

#[cfg(test)]
mod tests;

/// Longer than any key of GitHub.
const LONGEST_KEY: usize = 1024;

/// Sends one thing at a time and never sends it a second time by itself.
pub type Poster = Worker<Post>;

pub struct Post {
    stage: Stage,
}

enum Stage {
    /// Waits until everything is here that has to be sent.
    Collecting {
        place: PostPlace,
        key: String,
        size: usize,
        data: Vec<u8>,
    },
    /// What came of the head of the answer.
    Head(Vec<u8>),
    Answer(Body),
}

impl Job for Post {
    type Request = PostRequest;
    type Event = PostEvent;

    fn failed(id: u32, problem: FetchProblem) -> PostEvent {
        PostEvent::Failed { id, problem }
    }

    fn problem(event: &PostEvent) -> Option<FetchProblem> {
        match event {
            PostEvent::Failed { problem, .. } => Some(*problem),
            _ => None,
        }
    }

    fn asked(worker: &mut Poster, request: PostRequest, now: Duration) {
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

    fn answered(worker: &mut Poster, mut data: Vec<u8>, now: Duration) -> Result<(), FetchProblem> {
        let Some(task) = &mut worker.task else {
            return Ok(());
        };
        let id = task.id;
        if let Stage::Head(answer) = &mut task.job.stage {
            answer.append(&mut data);
            let found = http::answer(answer, MAX_POST).map_err(|_| FetchProblem::Broken)?;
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

impl Poster {
    fn post(&mut self, id: u32, place: PostPlace, key: String, size: usize, now: Duration) {
        let is_good = is_key_right(place, &key) && size <= MAX_POST;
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
            let (server, head) = head(*place, key, *size);
            let request = [head.as_bytes(), data].concat();
            task.job.stage = Stage::Head(Vec::new());
            task.deadline = now + START_LIMIT;
            self.open(server.into(), request);
        }
    }
}

/// A key goes to one place only, and cannot bring lines of its own.
fn is_key_right(place: PostPlace, key: &str) -> bool {
    match place {
        PostPlace::SignInCode | PostPlace::SignInKey => key.is_empty(),
        PostPlace::Issues => {
            (1..=LONGEST_KEY).contains(&key.len())
                && key.bytes().all(|letter| letter.is_ascii_graphic())
        }
    }
}

/// The server and the start of what it gets.
fn head(place: PostPlace, key: &str, size: usize) -> (&'static str, String) {
    const FORM: &str =
        "Content-Type: application/x-www-form-urlencoded\r\nAccept: application/json\r\n";
    let (server, path, fields) = match place {
        PostPlace::SignInCode => ("github.com", "/login/device/code", FORM.into()),
        PostPlace::SignInKey => ("github.com", "/login/oauth/access_token", FORM.into()),
        PostPlace::Issues => (
            "api.github.com",
            "/repos/Rothy/EvolOS/issues",
            format!(
                "Content-Type: application/json\r\nAccept: application/vnd.github+json\r\n\
                 X-GitHub-Api-Version: 2022-11-28\r\nAuthorization: Bearer {key}\r\n"
            ),
        ),
    };
    let head = format!(
        "POST {path} HTTP/1.1\r\nHost: {server}\r\nUser-Agent: EvolOS\r\n\
         Accept-Encoding: identity\r\n{fields}Content-Length: {size}\r\n\
         Connection: close\r\n\r\n"
    );
    (server, head)
}
