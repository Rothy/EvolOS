//! Loads the files of FreeBSD that the model named.

use alloc::{
    collections::VecDeque,
    format,
    string::{String, ToString},
    vec::Vec,
};
use evolos_protocol::{FetchEvent, FetchProblem, FetchRequest, MAX_SOURCE};

use crate::{answers::refusal, questions::start_of};

/// The mirror that the FreeBSD project keeps at GitHub.
const FROM: &str = "https://raw.githubusercontent.com/freebsd/freebsd-src/main/";

pub struct Loading {
    id: u32,
    rest: VecDeque<String>,
    path: String,
    data: Vec<u8>,
    source: String,
    /// The names of the files, one on each line.
    files: String,
}

pub enum Progress {
    More(Option<FetchRequest>),
    Done { source: String, files: String },
    Failed,
}

impl Loading {
    /// `None` without any file.
    pub fn new(files: &[String], id: u32) -> Option<(Self, FetchRequest)> {
        let mut loading = Loading {
            id,
            rest: files.iter().cloned().collect(),
            path: String::new(),
            data: Vec::new(),
            source: String::new(),
            files: String::new(),
        };
        let first = loading.next()?;
        Some((loading, first))
    }

    pub fn id(&self) -> u32 {
        self.id
    }

    pub fn bytes(&self) -> usize {
        self.source.len() + self.data.len()
    }

    fn next(&mut self) -> Option<FetchRequest> {
        self.path = self.rest.pop_front()?;
        self.id += 1;
        Some(FetchRequest::Get {
            id: self.id,
            address: format!("{FROM}{}", self.path),
        })
    }

    fn room(&self) -> usize {
        MAX_SOURCE.saturating_sub(self.source.len() + self.path.len() + 16)
    }

    pub fn read(&mut self, event: FetchEvent) -> Progress {
        let (FetchEvent::Found { id, .. }
        | FetchEvent::Data { id, .. }
        | FetchEvent::Done { id }
        | FetchEvent::Failed { id, .. }) = event;
        if id != self.id {
            return Progress::More(None);
        }
        match event {
            FetchEvent::Found { .. } => Progress::More(None),
            FetchEvent::Data { data, .. } => {
                self.data.extend(data);
                if self.data.len() <= self.room() {
                    return Progress::More(None);
                }
                self.finish(true)
            }
            FetchEvent::Done { .. } => self.finish(false),
            // The model may have made one of the names up.
            FetchEvent::Failed {
                problem: FetchProblem::Refused(404),
                ..
            } if !self.rest.is_empty() || !self.source.is_empty() => self.go_on(),
            FetchEvent::Failed { .. } => Progress::Failed,
        }
    }

    fn finish(&mut self, is_cut: bool) -> Progress {
        let data = core::mem::take(&mut self.data);
        let text = String::from_utf8_lossy(&data);
        if refusal(&text).is_some() {
            return Progress::Failed;
        }
        let text = start_of(&text, self.room());
        self.source += &format!("==== {} ====\n{text}\n", self.path);
        self.files += &self.path;
        if is_cut {
            self.files += &format!(", only the first {} KiB", text.len() >> 10);
        }
        self.files.push('\n');
        if is_cut {
            self.rest.clear();
        }
        self.go_on()
    }

    fn go_on(&mut self) -> Progress {
        if let Some(next) = self.next() {
            return Progress::More(Some(next));
        }
        Progress::Done {
            source: core::mem::take(&mut self.source),
            files: self.files.trim_end().to_string(),
        }
    }
}
