//! Fetches the files of web pages, one at a time, and sends what a person wrote
//! into a form. It keeps no cookies and only sends those that come with a
//! request. It goes nowhere by itself, because a person agreed to one site only.

use crate::{
    http::{self, Body, Found, Load, Place},
    worker::{Job, STEP_LIMIT, Worker},
};
use alloc::{string::String, vec::Vec};
use core::time::Duration;
use evolos_protocol::{
    FetchProblem, MAX_CONTENT, MAX_CONTENT_KIND, MAX_COOKIES, MAX_TEXT, WebEvent, WebRequest,
};

/// Whoever asks can have a smaller limit.
const MOST_FILE: usize = 16 << 20;
const STEP: usize = 64 << 10;

pub struct WebFile {
    place: Place,
    load: Load,
    stage: Stage,
}

enum Stage {
    /// Its parts still come.
    Asking,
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
        let (id, address, kind) = match request {
            WebRequest::Get { id, address } => (id, address, None),
            WebRequest::Begin { id, address, kind } => (id, address, Some(kind)),
            WebRequest::Stop => return worker.stop(),
            WebRequest::Send => return send(worker),
            part => {
                if add(worker, part).is_none() {
                    worker.fail(FetchProblem::Address);
                }
                return;
            }
        };
        let is_known = kind.as_ref().is_none_or(|it| it.len() <= MAX_CONTENT_KIND);
        let place = Place::parse(&address).filter(|_| is_known);
        let place = place.ok_or(FetchProblem::Address);
        match place.and_then(|place| worker.check(now).map(|()| place)) {
            Ok(place) => {
                let is_ready = kind.is_none();
                let file = WebFile {
                    place,
                    load: Load {
                        kind: kind.unwrap_or_default(),
                        ..Load::default()
                    },
                    stage: Stage::Asking,
                };
                worker.begin(id, file, now);
                if is_ready {
                    send(worker);
                }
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
        let WebFile { place, load, stage } = &mut task.job;
        if let Stage::Head(answer) = stage {
            answer.append(&mut data);
            let has_content = load.has_content();
            let found = http::found(answer, place, MOST_FILE, has_content);
            let found = found.map_err(|_| FetchProblem::Broken)?;
            let Some((found, end)) = found else {
                return Ok(());
            };
            let cookies = http::cookies(answer);
            match found {
                Found::File { kind, body } => {
                    data = answer.split_off(end);
                    *stage = Stage::File { body, arrived: 0 };
                    task.deadline = now + STEP_LIMIT;
                    tell_cookies(worker, id, &cookies);
                    worker.tell(WebEvent::Found { id, kind });
                }
                Found::Moved { address, is_same } => {
                    worker.stop();
                    tell_cookies(worker, id, &cookies);
                    worker.tell(match is_same && has_content {
                        true => WebEvent::Again { id, address },
                        false => WebEvent::Moved { id, address },
                    });
                    return Ok(());
                }
                Found::Refused(status) => {
                    tell_cookies(worker, id, &cookies);
                    return Err(FetchProblem::Refused(status));
                }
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

/// Takes a part of the request. `None` if it is too large.
fn add(worker: &mut Worker<WebFile>, part: WebRequest) -> Option<()> {
    let Some(task) = &mut worker.task else {
        return Some(());
    };
    let WebFile { load, stage, .. } = &mut task.job;
    if !matches!(stage, Stage::Asking) {
        return Some(());
    }
    let is_small = match part {
        WebRequest::Origin(origin) => {
            load.origin = origin;
            true
        }
        WebRequest::Cookies(text) => {
            load.cookies += &text;
            load.cookies.len() <= MAX_COOKIES
        }
        WebRequest::Content(data) => {
            load.content.extend(data);
            load.content.len() <= MAX_CONTENT
        }
        _ => true,
    };
    is_small.then_some(())
}

/// The request is complete.
fn send(worker: &mut Worker<WebFile>) {
    let Some(task) = &mut worker.task else {
        return;
    };
    let WebFile { place, load, stage } = &mut task.job;
    if !matches!(stage, Stage::Asking) {
        return;
    }
    let Some(request) = load.request(place) else {
        return worker.fail(FetchProblem::Address);
    };
    *stage = Stage::Head(Vec::new());
    // It can hold a password.
    load.content = Vec::new();
    let server = place.server.clone();
    worker.open(server, request);
}

fn tell_cookies(worker: &mut Worker<WebFile>, id: u32, cookies: &[String]) {
    for cookie in cookies {
        let mut rest = &cookie[..];
        while !rest.is_empty() {
            let (text, others) = rest.split_at(rest.floor_char_boundary(MAX_TEXT));
            rest = others;
            worker.tell(WebEvent::Cookie {
                id,
                text: text.into(),
                has_more: !rest.is_empty(),
            });
        }
    }
}

#[cfg(test)]
mod tests;
