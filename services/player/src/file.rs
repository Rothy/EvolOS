//! The open file as the decoders want to read it.

use evolos_protocol::{BLOCK, PIECE};
use std::{
    io::{Error, ErrorKind, Read, Result, Seek, SeekFrom},
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
};
use symphonia::core::io::MediaSource;

/// Reads the file in parts.
pub trait Parts: Send + Sync {
    /// What follows this place, which is a multiple of [`BLOCK`]. Empty at the
    /// end. An error means that nothing more can be read.
    fn read(&self, at: u64) -> std::result::Result<Vec<u8>, Gone>;
}

/// The stick was pulled out, or another file is wanted by now.
#[derive(Debug)]
pub struct Gone;

/// Some formats jump between two places while they open.
const KEPT: usize = 2;

pub struct File<P> {
    parts: P,
    bytes: u64,
    at: u64,
    /// The newest one is last.
    kept: Vec<(u64, Vec<u8>)>,
    is_gone: Arc<AtomicBool>,
}

impl<P: Parts> File<P> {
    pub fn new(parts: P, bytes: u64) -> Self {
        File {
            parts,
            bytes,
            at: 0,
            kept: Vec::new(),
            is_gone: Arc::default(),
        }
    }

    /// Becomes true when a part cannot be read, because the decoders do not
    /// always say it.
    pub fn is_gone(&self) -> Arc<AtomicBool> {
        self.is_gone.clone()
    }

    fn part(&mut self) -> Result<&[u8]> {
        let at = self.at;
        let has =
            |(start, data): &(u64, Vec<u8>)| (*start..start + data.len() as u64).contains(&at);
        if let Some(place) = self.kept.iter().position(has) {
            let part = self.kept.remove(place);
            self.kept.push(part);
        } else {
            let start = at - at % BLOCK as u64;
            let Ok(data) = self.parts.read(start) else {
                self.is_gone.store(true, Ordering::Relaxed);
                return Err(Error::other("the file is gone"));
            };
            if self.kept.len() == KEPT {
                self.kept.remove(0);
            }
            self.kept.push((start, data));
        }
        let (start, data) = self.kept.last().expect("one was added");
        Ok(data.get((at - start) as usize..).unwrap_or_default())
    }
}

impl<P: Parts> Read for File<P> {
    fn read(&mut self, target: &mut [u8]) -> Result<usize> {
        if self.at >= self.bytes || target.is_empty() {
            return Ok(0);
        }
        let part = self.part()?;
        let count = part.len().min(target.len()).min(PIECE);
        target[..count].copy_from_slice(&part[..count]);
        self.at += count as u64;
        Ok(count)
    }
}

impl<P: Parts> Seek for File<P> {
    fn seek(&mut self, to: SeekFrom) -> Result<u64> {
        let place = match to {
            SeekFrom::Start(place) => Some(place),
            SeekFrom::End(more) => self.bytes.checked_add_signed(more),
            SeekFrom::Current(more) => self.at.checked_add_signed(more),
        };
        self.at = place.ok_or(ErrorKind::InvalidInput)?;
        Ok(self.at)
    }
}

impl<P: Parts> MediaSource for File<P> {
    fn is_seekable(&self) -> bool {
        true
    }

    fn byte_len(&self) -> Option<u64> {
        Some(self.bytes)
    }
}
