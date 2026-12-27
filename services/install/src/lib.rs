//! Copies EvolOS to an empty disk. What makes the disk start is written last,
//! so a power cut never leaves one that starts halfway.
#![cfg_attr(not(test), no_std)]

extern crate alloc;

mod saved;
mod table;
mod tree;
mod volume;

use alloc::{vec, vec::Vec};
use evolos_protocol::{BLOCK, InstallProblem};
use evolos_saved::Id;
use evolos_storage::fat::{Chain, Disk, MANY, Shape};

use table::{COPY_BLOCKS, Table};
use tree::{Content, Node};
use volume::{Plan, START, Source, Volume};

const STEP: usize = MANY * BLOCK;

/// Different for every installation.
#[derive(Clone, Copy)]
pub struct Random {
    /// Of what EvolOS saves there.
    pub id: Id,
    pub disk: [u8; 16],
    pub partition: [u8; 16],
    pub serial: [u8; 4],
}

/// Copies the volume that begins at the block `start`. The other disk has so
/// many blocks and loses everything. `progress` hears the percentage.
pub fn install(
    from: &mut impl Disk,
    start: u64,
    to: &mut impl Disk,
    blocks: u64,
    random: Random,
    progress: impl FnMut(u8),
) -> Result<(), InstallProblem> {
    let source = Shape::read(from, start).ok_or(InstallProblem::Source)?;
    let files = tree::read(from, &source).ok_or(InstallProblem::Source)?;
    let volume = Volume::new(blocks).ok_or(InstallProblem::TooSmall)?;
    let plan = Plan::new(&files, volume.cluster_bytes());
    // The next version has to fit beside this one.
    let twice = plan.clusters + system_clusters(&files, volume.cluster_bytes());
    if twice > volume.clusters.into() {
        return Err(InstallProblem::TooSmall);
    }
    clear(to, blocks).ok_or(InstallProblem::Disk)?;
    let used = plan.clusters as u32;
    let mut copy = Writer {
        disk: to,
        next: START,
        waiting: Vec::with_capacity(2 * STEP),
        sum: 0,
        progress: Progress {
            total: 2 * volume.used_blocks(used),
            done: 0,
            told: None,
            tell: progress,
        },
    };
    copy.add(&volume.head(random.serial, used))?;
    let ends = plan.ends();
    for index in (0..volume.table_blocks).chain(0..volume.table_blocks) {
        copy.add(&volume.table_block(index, &ends))?;
    }
    for piece in &plan.pieces {
        let written = match &piece.content {
            Source::Folder(data) => {
                copy.add(data)?;
                data.len()
            }
            Source::File { cluster, bytes } => {
                let mut read = Reader::new(source, *cluster, *bytes);
                while let Some(data) = read.next(from)? {
                    copy.add(&data)?;
                }
                *bytes as usize
            }
            Source::Saved {
                cluster,
                bytes,
                kind,
            } => {
                let mut read = Reader::new(source, *cluster, *bytes);
                let mut data = Vec::with_capacity(*bytes as usize);
                while let Some(part) = read.next(from)? {
                    data.extend(part);
                }
                copy.add(&kind.renew(&data, random.id))?;
                data.len()
            }
        };
        let room = piece.clusters as usize * volume.cluster_bytes();
        copy.add_zeros(room - written)?;
    }
    copy.finish()?;
    // A model could have come or gone meanwhile.
    if tree::read(from, &source).as_ref() != Some(&files) {
        return Err(InstallProblem::Source);
    }
    let table = Table {
        disk_blocks: blocks,
        partition_blocks: volume.blocks.into(),
        disk_id: random.disk,
        partition_id: random.partition,
    };
    for (block, data) in [table.copy(), table.main(), (0, table.first_block())] {
        write(to, block, &data).ok_or(InstallProblem::Disk)?;
    }
    Ok(())
}

/// Without the models, which a new version keeps.
fn system_clusters(nodes: &[Node], cluster_bytes: usize) -> u64 {
    let clusters = nodes.iter().map(|node| match &node.content {
        Content::Folder(nodes) => 1 + system_clusters(nodes, cluster_bytes),
        Content::File { .. } if node.name().ends_with(b"GGU") => 0,
        Content::File { bytes, .. } => (*bytes as usize).div_ceil(cluster_bytes) as u64,
    });
    clusters.sum()
}

/// Afterwards the disk has no partitions, wherever the old table was.
fn clear(disk: &mut impl Disk, blocks: u64) -> Option<()> {
    let end = blocks - COPY_BLOCKS;
    for (first, last) in [(0, START), (end, blocks)] {
        for block in (first..last).step_by(MANY) {
            let count = (last - block).min(MANY as u64) as usize;
            disk.write_many(block, &vec![0; count * BLOCK])?;
        }
    }
    disk.flush()
}

/// Reads it again. Afterwards it survives a power cut.
fn write(disk: &mut impl Disk, block: u64, data: &[u8]) -> Option<()> {
    disk.write_many(block, data)?;
    disk.flush()?;
    (disk.read_many(block, data.len() / BLOCK)? == data).then_some(())
}

struct Reader {
    chain: Chain,
    blocks_per_cluster: usize,
    left: usize,
}

impl Reader {
    fn new(shape: Shape, cluster: u32, bytes: u32) -> Self {
        Reader {
            chain: Chain::new(shape, cluster),
            blocks_per_cluster: shape.blocks_per_cluster as usize,
            left: bytes as usize,
        }
    }

    /// The next part of the file, `None` behind its end.
    fn next(&mut self, disk: &mut impl Disk) -> Result<Option<Vec<u8>>, InstallProblem> {
        if self.left == 0 {
            return Ok(None);
        }
        let data = self.read(disk).ok_or(InstallProblem::Source)?;
        self.left -= data.len();
        Ok(Some(data))
    }

    fn read(&mut self, disk: &mut impl Disk) -> Option<Vec<u8>> {
        let start = self.chain.next(disk)??;
        let mut count = self.blocks_per_cluster;
        while count + self.blocks_per_cluster <= MANY
            && count * BLOCK < self.left
            && self.chain.continues_at(start + count as u64)
        {
            self.chain.next(disk)?;
            count += self.blocks_per_cluster;
        }
        let bytes = self.left.min(count * BLOCK);
        let mut data = disk.read_many(start, bytes.div_ceil(BLOCK))?;
        data.truncate(bytes);
        Some(data)
    }
}

/// Fills the partition from its start, without a gap.
struct Writer<'a, D, P> {
    disk: &'a mut D,
    next: u64,
    waiting: Vec<u8>,
    sum: u64,
    progress: Progress<P>,
}

impl<D: Disk, P: FnMut(u8)> Writer<'_, D, P> {
    fn add(&mut self, data: &[u8]) -> Result<(), InstallProblem> {
        for part in data.chunks(STEP) {
            self.waiting.extend_from_slice(part);
            if self.waiting.len() >= STEP {
                self.write(STEP)?;
            }
        }
        Ok(())
    }

    fn add_zeros(&mut self, count: usize) -> Result<(), InstallProblem> {
        self.add(&vec![0; count])
    }

    fn write(&mut self, bytes: usize) -> Result<(), InstallProblem> {
        let data = &self.waiting[..bytes];
        self.sum = add_up(self.sum, data);
        let written = self.disk.write_many(self.next, data);
        written.ok_or(InstallProblem::Disk)?;
        self.waiting.drain(..bytes);
        self.next += (bytes / BLOCK) as u64;
        self.progress.add(bytes / BLOCK);
        Ok(())
    }

    /// Reads everything again.
    fn finish(mut self) -> Result<(), InstallProblem> {
        if !self.waiting.is_empty() {
            self.write(self.waiting.len())?;
        }
        self.compare().ok_or(InstallProblem::Disk)
    }

    fn compare(&mut self) -> Option<()> {
        self.disk.flush()?;
        let mut sum = 0;
        for block in (START..self.next).step_by(MANY) {
            let count = (self.next - block).min(MANY as u64) as usize;
            sum = add_up(sum, &self.disk.read_many(block, count)?);
            self.progress.add(count);
        }
        (sum == self.sum).then_some(())
    }
}

/// No change of a single word goes unnoticed, and it is much faster than a CRC.
fn add_up(sum: u64, data: &[u8]) -> u64 {
    let words = data
        .as_chunks()
        .0
        .iter()
        .map(|word| u64::from_le_bytes(*word));
    words.fold(sum, |sum, word| {
        (sum ^ word)
            .wrapping_mul(0x9E37_79B9_7F4A_7C15)
            .rotate_left(31)
    })
}

struct Progress<P> {
    /// Blocks to write and to read.
    total: u64,
    done: u64,
    told: Option<u8>,
    tell: P,
}

impl<P: FnMut(u8)> Progress<P> {
    fn add(&mut self, blocks: usize) {
        self.done += blocks as u64;
        // The tables that follow are the last percent.
        let percent = (self.done * 99 / self.total) as u8;
        if self.told != Some(percent) {
            self.told = Some(percent);
            (self.tell)(percent);
        }
    }
}

#[cfg(test)]
mod tests;
