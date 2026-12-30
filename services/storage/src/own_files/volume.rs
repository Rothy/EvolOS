//! Reads files of any size from a volume that another computer wrote, in parts
//! and from any place in them.
//! Sources: Microsoft FAT32 File System Specification, version 1.03, and
//! Microsoft exFAT file system specification.

use alloc::vec::Vec;
use evolos_protocol::BLOCK;

use crate::fat::{CLUSTER_BITS, Disk, FIRST_CLUSTER, LAST_CLUSTER, MANY, Shape, long, word};

/// Blocks of the table that are read at once.
const TABLE_PART: usize = 8;
/// Parts of the table in one step, so that other work never waits long.
const TABLE_PARTS_AT_ONCE: usize = 32;
/// A file in more pieces is not read.
const MAX_PIECES: usize = 1 << 17;
/// In exFAT, the end of a file has no other mark.
const EX_LAST_CLUSTER: u32 = 0xFFFF_FFF8;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Fat32,
    ExFat,
}

/// Where the parts of a volume are.
#[derive(Clone, Copy, Debug)]
pub struct Volume {
    pub kind: Kind,
    table: u64,
    table_blocks: u64,
    /// The first block of the first cluster.
    data: u64,
    blocks_per_cluster: u64,
    clusters: u32,
    /// Where its top folder begins.
    pub top: u32,
}

impl Volume {
    /// `None` if there is no volume that makes sense.
    pub fn read(disk: &mut impl Disk, start: u64) -> Option<Self> {
        let head = disk.read(start)?;
        if head.get(3..11)? == b"EXFAT   " {
            return Volume::read_ex_fat(&head, start);
        }
        let shape = Shape::read(disk, start)?;
        Some(Volume {
            kind: Kind::Fat32,
            table: shape.table,
            table_blocks: shape.table_blocks,
            data: shape.first_block(FIRST_CLUSTER),
            blocks_per_cluster: shape.blocks_per_cluster,
            clusters: shape.clusters,
            top: shape.top,
        })
    }

    fn read_ex_fat(head: &[u8], start: u64) -> Option<Self> {
        let (sector, cluster) = (u32::from(head[108]), u32::from(head[109]));
        let is_whole = word(head, 510)? == 0xAA55;
        // The specification allows 512 to 4096 bytes and clusters of 32 MiB.
        if !is_whole || !(9..=12).contains(&sector) || sector + cluster > 25 {
            return None;
        }
        let per_sector = 1 << (sector - 9);
        let table_blocks = u64::from(long(head, 84)?) * per_sector;
        let second = u64::from(word(head, 106)? & 1);
        let clusters = long(head, 92)?;
        let entries = table_blocks * (BLOCK / 4) as u64;
        if second >= head[110].into() || entries < u64::from(clusters) + u64::from(FIRST_CLUSTER) {
            return None;
        }
        let table = u64::from(long(head, 80)?) * per_sector + second * table_blocks;
        Some(Volume {
            kind: Kind::ExFat,
            table: start.checked_add(table)?,
            table_blocks,
            data: start.checked_add(u64::from(long(head, 88)?) * per_sector)?,
            blocks_per_cluster: per_sector << cluster,
            clusters,
            top: long(head, 96)?,
        })
    }

    fn cluster_bytes(&self) -> u64 {
        self.blocks_per_cluster * BLOCK as u64
    }

    fn block_of(&self, cluster: u32) -> Option<u64> {
        let index = cluster.checked_sub(FIRST_CLUSTER)?;
        (index < self.clusters).then(|| self.data + u64::from(index) * self.blocks_per_cluster)
    }
}

/// A file or folder, as a folder describes it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Place {
    pub first: u32,
    /// Of a folder, there may be fewer.
    pub bytes: u64,
    /// All its clusters follow each other, and the table does not know them.
    pub is_in_row: bool,
}

/// Clusters that follow each other.
struct Piece {
    /// Clusters of the file before it.
    index: u32,
    cluster: u32,
}

pub struct Reading {
    volume: Volume,
    place: Place,
    pieces: Vec<Piece>,
    /// Clusters that are known, and the one after them.
    known: u32,
    next: Option<u32>,
    table: Option<(u64, Vec<u8>)>,
}

#[derive(Debug, PartialEq, Eq)]
pub enum Part {
    Data(Vec<u8>),
    /// The file ends before this place.
    End,
    /// The next call goes on with the search for this place.
    NotYet,
}

impl Reading {
    pub fn new(volume: Volume, place: Place) -> Self {
        Reading {
            volume,
            place,
            pieces: Vec::new(),
            known: 0,
            next: (place.bytes > 0).then_some(place.first),
            table: None,
        }
    }

    pub fn bytes(&self) -> u64 {
        self.place.bytes
    }

    /// At most [`MANY`] blocks from this place on, which is a multiple of
    /// [`BLOCK`]. `None` if the disk cannot be read or makes no sense.
    pub fn read(&mut self, disk: &mut impl Disk, at: u64) -> Option<Part> {
        let Some(left) = self.place.bytes.checked_sub(at).filter(|left| *left > 0) else {
            return Some(Part::End);
        };
        let volume = self.volume;
        let index = u32::try_from(at / volume.cluster_bytes()).ok()?;
        if !self.find(disk, index)? {
            return Some(Part::NotYet);
        }
        if index >= self.known {
            return Some(Part::End);
        }
        let inside = at % volume.cluster_bytes() / BLOCK as u64;
        let piece = self.pieces.partition_point(|piece| piece.index <= index);
        let after = self.pieces.get(piece).map_or(self.known, |it| it.index);
        let piece = &self.pieces[piece - 1];
        let block = volume.block_of(piece.cluster + (index - piece.index))?;
        let in_row = u64::from(after - index) * volume.blocks_per_cluster - inside;
        let count = left.div_ceil(BLOCK as u64).min(in_row).min(MANY as u64);
        let mut data = disk.read_many(block + inside, count as usize)?;
        data.truncate(usize::try_from(left).unwrap_or(usize::MAX));
        Some(Part::Data(data))
    }

    /// Follows the file up to this cluster and a little further. False if that
    /// takes longer.
    fn find(&mut self, disk: &mut impl Disk, index: u32) -> Option<bool> {
        let bytes = self.volume.cluster_bytes();
        let count = self.place.bytes.div_ceil(bytes);
        if self.place.is_in_row {
            let count = u32::try_from(count).ok()?;
            if self.known == 0 {
                self.volume.block_of(self.place.first)?;
                let last = self.place.first.checked_add(count - 1)?;
                self.volume.block_of(last)?;
                self.pieces.push(Piece {
                    index: 0,
                    cluster: self.place.first,
                });
                self.known = count;
                self.next = None;
            }
            return Some(true);
        }
        // Enough for one part, so that it does not end at each cluster.
        let more = (MANY as u64 / self.volume.blocks_per_cluster) as u32;
        let wanted = u64::from(index) + 1 + u64::from(more);
        let mut parts = 0;
        while u64::from(self.known) < wanted.min(count)
            && let Some(cluster) = self.next
        {
            let next = self.after(disk, cluster, &mut parts)?;
            if parts > TABLE_PARTS_AT_ONCE {
                return Some(false);
            }
            let is_piece = self
                .pieces
                .last()
                .is_none_or(|last| last.cluster + (self.known - last.index) != cluster);
            if is_piece {
                if self.pieces.len() == MAX_PIECES {
                    return None;
                }
                self.pieces.push(Piece {
                    index: self.known,
                    cluster,
                });
            }
            self.known += 1;
            self.next = next;
        }
        Some(true)
    }

    /// The cluster behind this one, if the file goes on.
    fn after(
        &mut self,
        disk: &mut impl Disk,
        cluster: u32,
        parts: &mut usize,
    ) -> Option<Option<u32>> {
        self.volume.block_of(cluster)?;
        let block = u64::from(cluster) * 4 / BLOCK as u64;
        let part = block - block % TABLE_PART as u64;
        if self.table.as_ref().is_none_or(|(known, _)| *known != part) {
            let count = (self.volume.table_blocks - part).min(TABLE_PART as u64);
            let data = disk.read_many(self.volume.table + part, count as usize)?;
            self.table = Some((part, data));
            *parts += 1;
        }
        let (_, data) = self.table.as_ref()?;
        let next = long(data, cluster as usize * 4 - part as usize * BLOCK)?;
        let (next, last) = match self.volume.kind {
            Kind::Fat32 => (next & CLUSTER_BITS, LAST_CLUSTER),
            Kind::ExFat => (next, EX_LAST_CLUSTER),
        };
        Some((next < last).then_some(next))
    }
}
