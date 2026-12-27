//! Hands the cell with the model its file, one part after the other.

use alloc::vec::Vec;
use core::time::Duration;
use evolos_protocol::{BLOCK, ModelFileRequest, StartProblem};
use evolos_saved::{INCLUDED_MODELS, model_name};

use crate::{
    Attempt,
    fat::{Chain, Disk, MANY, Shape},
    models::{FOLDERS, Home},
};

#[derive(Debug, PartialEq, Eq)]
pub enum Answer {
    File { bytes: u32 },
    Part(Vec<u8>),
    Failed(StartProblem),
}

#[derive(Default)]
pub struct ModelReader {
    asked: Option<(ModelFileRequest, Attempt)>,
    file: Option<Reading>,
}

struct Reading {
    chain: Chain,
    blocks_per_cluster: u64,
    /// The next blocks that follow each other.
    block: u64,
    count: usize,
    /// Bytes that are missing.
    left: usize,
}

impl ModelReader {
    pub fn request(&mut self, request: ModelFileRequest) {
        self.asked = Some((request, Attempt::default()));
    }

    pub fn due(&self) -> Option<Duration> {
        self.asked.map(|(_, attempt)| attempt.due)
    }

    /// The id is empty for the model that came with EvolOS.
    pub fn work<D: Disk>(
        &mut self,
        home: &mut Home<'_, D>,
        id: Option<&str>,
        now: Duration,
    ) -> Option<Answer> {
        let (request, attempt) = self.asked.take_if(|(_, attempt)| attempt.due <= now)?;
        let answer = match request {
            ModelFileRequest::Open => id.map_or(Some(None), |id| open(home, id)).map(|file| {
                self.file = file;
                self.file.as_ref().map(|file| Answer::File {
                    bytes: file.left as u32,
                })
            }),
            ModelFileRequest::Next => match &mut self.file {
                Some(file) => file
                    .next(&mut home.disk)
                    .map(|data| Some(Answer::Part(data))),
                None => Some(None),
            },
        };
        match answer {
            Some(Some(answer)) => Some(answer),
            Some(None) => Some(Answer::Failed(StartProblem::Missing)),
            None => match attempt.next(now) {
                Some(attempt) => {
                    self.asked = Some((request, attempt));
                    None
                }
                None => Some(Answer::Failed(StartProblem::Unreadable)),
            },
        }
    }
}

/// The outer `None` means that the disk cannot be read.
fn open<D: Disk>(home: &mut Home<'_, D>, id: &str) -> Option<Option<Reading>> {
    let shape = Shape::read(&mut home.disk, home.start)?;
    let entry = if id.is_empty() {
        let mut found = None;
        for name in INCLUDED_MODELS {
            found = shape.look_up(&mut home.disk, &FOLDERS[..1], name)?;
            if found.is_some() {
                break;
            }
        }
        found
    } else {
        match home.file(id) {
            Some(file) => shape
                .look_up(&mut home.disk, FOLDERS, &model_name(file.slot))?
                .filter(|entry| entry.bytes == file.bytes),
            None => None,
        }
    };
    let entry = entry.filter(|entry| entry.bytes > 0);
    Some(entry.map(|entry| Reading {
        chain: Chain::new(shape, entry.cluster),
        blocks_per_cluster: shape.blocks_per_cluster,
        block: 0,
        count: 0,
        left: entry.bytes as usize,
    }))
}

impl Reading {
    /// Empty behind the end. After `None` the next try begins at the same place.
    fn next(&mut self, disk: &mut impl Disk) -> Option<Vec<u8>> {
        let wanted = self.left.div_ceil(BLOCK).min(MANY);
        while self.count < wanted {
            let end = self.block + self.count as u64;
            if self.count > 0 && !self.chain.continues_at(end) {
                break;
            }
            let block = self.chain.next(disk)??;
            if self.count == 0 {
                self.block = block;
            }
            self.count += self.blocks_per_cluster as usize;
        }
        let blocks = wanted.min(self.count);
        if blocks == 0 {
            return Some(Vec::new());
        }
        let mut data = disk.read_many(self.block, blocks)?;
        data.truncate(self.left);
        self.block += blocks as u64;
        self.count -= blocks;
        self.left -= data.len();
        Some(data)
    }
}

#[cfg(test)]
mod tests;
