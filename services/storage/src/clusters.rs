//! Takes and returns the clusters of a FAT32 volume, so that a power cut at any
//! moment leaves at most clusters that nobody uses.
//!
//! Sources: Microsoft FAT32 File System Specification, version 1.03, and
//! ECMA-107 for the two copies of the table.

use alloc::{vec, vec::Vec};
use evolos_protocol::BLOCK;
use evolos_saved::Checksum;

use crate::fat::{CLUSTER_BITS, Disk, FIRST_CLUSTER, LAST_CLUSTER, MANY, Shape, long, word};

/// Enough for 1 TB with the clusters that Windows chooses. More would need too
/// much memory.
const MOST_CLUSTERS: u32 = 1 << 24;
const ENTRY: usize = 4;
const PER_STEP: u32 = (MANY * BLOCK / ENTRY) as u32;
/// Set while the volume is not in use and had no errors.
const IS_CLEAN: u32 = 0x0C00_0000;
const END: u32 = CLUSTER_BITS;
const UNKNOWN: [u8; 8] = [0xFF; 8];

/// A set of clusters.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Clusters(Vec<u64>);

impl Clusters {
    fn new(shape: &Shape) -> Self {
        Clusters(vec![0; end(shape).div_ceil(64) as usize])
    }

    fn insert(&mut self, cluster: u32) {
        self.0[cluster as usize / 64] |= 1 << (cluster % 64);
    }

    fn contains(&self, cluster: u32) -> bool {
        let part = self.0.get(cluster as usize / 64);
        part.is_some_and(|part| part >> (cluster % 64) & 1 != 0)
    }

    /// The first one from here on.
    fn next(&self, from: u32) -> Option<u32> {
        let index = from as usize / 64;
        let first = self.0.get(index)? >> (from % 64) << (from % 64);
        let rest = self.0.iter().enumerate().skip(index + 1);
        let mut parts = core::iter::once((index, first)).chain(rest.map(|(at, part)| (at, *part)));
        let (index, part) = parts.find(|(_, part)| *part != 0)?;
        Some(index as u32 * 64 + part.trailing_zeros())
    }

    pub fn first(&self) -> Option<u32> {
        self.next(0)
    }

    pub fn count(&self) -> u32 {
        self.0.iter().map(|part| part.count_ones()).sum()
    }

    /// This many of them for a new file, in one piece if there is one.
    pub fn choose(&self, count: u32) -> Option<Clusters> {
        let mut start = self.first()?;
        let mut run = (start, 0);
        let mut cluster = Some(start);
        while let Some(next) = cluster {
            if next != run.0 + run.1 {
                run = (next, 0);
            }
            run.1 += 1;
            if run.1 == count {
                start = run.0;
                break;
            }
            cluster = self.next(next + 1);
        }
        let mut chosen = Clusters(vec![0; self.0.len()]);
        let mut next = start;
        for _ in 0..count {
            let cluster = self.next(next)?;
            chosen.insert(cluster);
            next = cluster + 1;
        }
        Some(chosen)
    }
}

/// Behind the number of the last cluster.
fn end(shape: &Shape) -> u32 {
    shape.clusters + FIRST_CLUSTER
}

/// Whether this driver can change the volume without a risk for the files on
/// it. `most` is how many blocks its partition has. The error is the reason,
/// and `None` means that it cannot be read.
pub fn check(
    disk: &mut impl Disk,
    start: u64,
    shape: &Shape,
    most: u64,
) -> Option<Result<(), &'static str>> {
    let head = disk.read(start)?;
    let blocks = u64::from(long(&head, 32)?);
    let is_known = head[42..44] == [0, 0] && head[16] == 2 && head[40] & 0x80 == 0;
    if !is_known || blocks > most || shape.clusters > MOST_CLUSTERS {
        return Some(Err("it has an unusual form"));
    }
    let table = disk.read(shape.table)?;
    let first = long(&table, 0)? & CLUSTER_BITS;
    if first != LAST_CLUSTER & !0xFF | u32::from(head[21]) {
        return Some(Err("its table is broken"));
    }
    if long(&table, 4)? & IS_CLEAN != IS_CLEAN {
        return Some(Err("it needs a repair"));
    }
    let place = u64::from(word(&head, 48)?);
    let reserved = u64::from(word(&head, 14)?);
    if !(1..reserved).contains(&place) {
        return Some(Err("it has an unusual form"));
    }
    let info = disk.read(start + place)?;
    let marks = [(0, 0x4161_5252), (484, 0x6141_7272), (508, 0xAA55_0000)];
    let is_whole = marks
        .into_iter()
        .all(|(place, mark)| long(&info, place) == Some(mark));
    Some(is_whole.then_some(()).ok_or("its table is broken"))
}

/// Whoever uses the volume next counts the free clusters again.
pub fn forget_count(disk: &mut impl Disk, start: u64) -> Option<()> {
    let head = disk.read(start)?;
    let place = start + u64::from(word(&head, 48)?);
    let mut info = disk.read(place)?;
    if info[488..496] != UNKNOWN {
        info[488..496].copy_from_slice(&UNKNOWN);
        disk.write(place, &info)?;
        disk.flush()?;
    }
    Some(())
}

/// `false` if another system counted them since then.
pub fn is_count_forgotten(disk: &mut impl Disk, start: u64) -> Option<bool> {
    let head = disk.read(start)?;
    let info = disk.read(start + u64::from(word(&head, 48)?))?;
    Some(info[488..496] == UNKNOWN)
}

/// What the table says.
#[derive(Debug, Default)]
pub struct Table {
    /// Without the chain.
    pub free: Clusters,
    /// The file that begins at the given cluster, as far as it goes.
    pub chain: Clusters,
    /// The table says where the file ends.
    pub is_complete: bool,
    /// Of the whole table, as if the chain was free.
    pub sum: u32,
}

/// Why nothing is changed.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Doubt {
    Unreadable,
    /// The two copies differ.
    Different,
    /// The file does not go upwards from cluster to cluster.
    Chain,
}

/// Reads the table in steps.
pub struct Scan {
    shape: Shape,
    next: u32,
    /// Next cluster of the file.
    chain: Option<u32>,
    /// A power cut can leave the copies different.
    may_differ: bool,
    sum: Checksum,
    table: Table,
}

impl Scan {
    pub fn new(shape: Shape, chain: Option<u32>, may_differ: bool) -> Self {
        Scan {
            shape,
            next: 0,
            chain,
            may_differ,
            sum: Checksum::default(),
            table: Table {
                free: Clusters::new(&shape),
                chain: Clusters::new(&shape),
                ..Table::default()
            },
        }
    }

    /// `None` as long as there is more to read.
    pub fn step(&mut self, disk: &mut impl Disk) -> Result<Option<Table>, Doubt> {
        let (block, count) = part(&self.shape, self.next);
        let mut data = disk.read_many(block, count).ok_or(Doubt::Unreadable)?;
        if !self.may_differ {
            let other = disk.read_many(block + self.shape.table_blocks, count);
            if other.ok_or(Doubt::Unreadable)? != data {
                return Err(Doubt::Different);
            }
        }
        let end = end(&self.shape);
        for (cluster, entry) in (self.next..).zip(data.as_chunks_mut::<ENTRY>().0) {
            let raw = u32::from_le_bytes(*entry);
            let mut next = raw & CLUSTER_BITS;
            if self.chain == Some(cluster) && cluster >= FIRST_CLUSTER {
                self.table.chain.insert(cluster);
                self.table.is_complete = next >= LAST_CLUSTER;
                self.chain = match next {
                    0 | LAST_CLUSTER.. => None,
                    _ if next > cluster && next < end => Some(next),
                    _ => return Err(Doubt::Chain),
                };
                next = 0;
                *entry = (raw & !CLUSTER_BITS).to_le_bytes();
            }
            if cluster == 1 {
                // The firmware marks here that it uses the volume.
                *entry = [0; ENTRY];
            }
            if next == 0 && (FIRST_CLUSTER..end).contains(&cluster) {
                self.table.free.insert(cluster);
            }
        }
        self.sum.add(&data);
        self.next += PER_STEP;
        if self.next < end {
            return Ok(None);
        }
        if self.chain.is_some() {
            return Err(Doubt::Chain);
        }
        let mut table = core::mem::take(&mut self.table);
        table.sum = self.sum.value();
        for (free, chain) in table.free.0.iter_mut().zip(&table.chain.0) {
            *free &= !chain;
        }
        Ok(Some(table))
    }
}

/// First block and number of blocks of the table for a step.
fn part(shape: &Shape, first: u32) -> (u64, usize) {
    let block = u64::from(first / PER_STEP) * MANY as u64;
    let blocks = u64::from(end(shape)).div_ceil((BLOCK / ENTRY) as u64);
    let count = (blocks - block).min(MANY as u64);
    (shape.table + block, count as usize)
}

/// Changes the table in steps.
pub enum Change {
    /// Upwards, so that a chain that was cut can be followed to its end.
    Take { clusters: Clusters, next: u32 },
    /// Downwards, for the same reason. Also makes both copies equal.
    Return { clusters: Clusters, end: u32 },
}

impl Change {
    pub fn take(clusters: Clusters) -> Self {
        let next = clusters.first().unwrap_or(u32::MAX);
        Change::Take { clusters, next }
    }

    pub fn give_back(clusters: Clusters, shape: &Shape) -> Self {
        let end = end(shape).next_multiple_of(PER_STEP);
        Change::Return { clusters, end }
    }

    /// Returns the clusters when all is done. `None` in between.
    #[allow(clippy::type_complexity)]
    pub fn step(&mut self, disk: &mut impl Disk, shape: &Shape) -> Result<Option<Clusters>, Doubt> {
        match self {
            Change::Take { clusters, next } => {
                let first = *next / PER_STEP * PER_STEP;
                let taken = &*clusters;
                write(disk, shape, first, true, |cluster, old| {
                    if !taken.contains(cluster) {
                        return Some(old);
                    }
                    let next = taken.next(cluster + 1).unwrap_or(END);
                    (old & CLUSTER_BITS == 0).then_some(old | next)
                })?;
                match clusters.next(first + PER_STEP) {
                    Some(cluster) => *next = cluster,
                    None => return Ok(Some(core::mem::take(clusters))),
                }
            }
            Change::Return {
                clusters,
                end: next,
            } => {
                *next -= PER_STEP;
                write(disk, shape, *next, false, |cluster, old| {
                    let is_ours = clusters.contains(cluster);
                    Some(if is_ours { old & !CLUSTER_BITS } else { old })
                })?;
                if *next == 0 {
                    return Ok(Some(core::mem::take(clusters)));
                }
            }
        }
        Ok(None)
    }
}

/// Changes one part of the first table and copies it to the second. Writes only
/// blocks that change, and nothing at all if a cluster has no new entry.
fn write(
    disk: &mut impl Disk,
    shape: &Shape,
    first: u32,
    upwards: bool,
    change: impl Fn(u32, u32) -> Option<u32>,
) -> Result<(), Doubt> {
    let (block, count) = part(shape, first);
    let old = disk.read_many(block, count).ok_or(Doubt::Unreadable)?;
    let mut new = old.clone();
    for (cluster, entry) in (first..end(shape)).zip(new.as_chunks_mut::<ENTRY>().0) {
        if cluster >= FIRST_CLUSTER {
            let changed = change(cluster, u32::from_le_bytes(*entry));
            *entry = changed.ok_or(Doubt::Chain)?.to_le_bytes();
        }
    }
    let copy = block + shape.table_blocks;
    let old_copy = disk.read_many(copy, count).ok_or(Doubt::Unreadable)?;
    for (block, old) in [(block, old), (copy, old_copy)] {
        write_changed(disk, block, (&old, &new), upwards).ok_or(Doubt::Unreadable)?;
    }
    Ok(())
}

fn write_changed(
    disk: &mut impl Disk,
    block: u64,
    (old, new): (&[u8], &[u8]),
    upwards: bool,
) -> Option<()> {
    let blocks = old.chunks(BLOCK).zip(new.chunks(BLOCK)).enumerate();
    let mut changed: Vec<_> = blocks.filter(|(_, (old, new))| old != new).collect();
    if !upwards {
        changed.reverse();
    }
    for (index, (_, new)) in changed {
        disk.write(block + index as u64, new)?;
        // The stick must not change the order.
        disk.flush()?;
    }
    Some(())
}

/// A place in a file that was just made.
#[derive(Clone, Copy, Debug)]
pub struct Cursor {
    cluster: Option<u32>,
    block: u64,
}

impl Cursor {
    pub fn new(clusters: &Clusters) -> Self {
        Cursor {
            cluster: clusters.first(),
            block: 0,
        }
    }

    /// The next blocks that lie side by side, at most this many. Goes on
    /// behind them.
    pub fn take(
        &mut self,
        clusters: &Clusters,
        shape: &Shape,
        most: usize,
    ) -> Option<(u64, usize)> {
        let start = shape.first_block(self.cluster?) + self.block;
        let mut count = 0;
        while count < most as u64
            && let Some(cluster) = self.cluster
            && shape.first_block(cluster) + self.block == start + count
        {
            let blocks = (shape.blocks_per_cluster - self.block).min(most as u64 - count);
            count += blocks;
            self.block += blocks;
            if self.block == shape.blocks_per_cluster {
                self.block = 0;
                self.cluster = clusters.next(cluster + 1);
            }
        }
        Some((start, count as usize))
    }
}
