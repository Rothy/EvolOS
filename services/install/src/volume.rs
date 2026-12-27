//! A new FAT32 volume in which everything lies side by side.
//! Source: Microsoft FAT32 File System Specification, version 1.03.

use alloc::{vec, vec::Vec};
use evolos_protocol::BLOCK;
use evolos_storage::fat::{CLUSTER_BITS, ENTRY, FIRST_CLUSTER, IS_FOLDER, LAST_CLUSTER};

use crate::{
    saved::{self, Saved},
    tree::{Content, Name, Node},
};

/// First block of the partition. Everything is aligned to it, because the
/// memory of a disk is erased in large pieces.
pub const START: u64 = 2048;
/// Enough for many models. A file system with fewer limits can use the rest of
/// the disk one day.
const MOST_BLOCKS: u64 = 64_000_000_000 / BLOCK as u64;
/// The size of a volume and the blocks of its clusters, as Windows chooses.
const CLUSTERS: [(u64, u32); 3] = [(8 << 30, 8), (16 << 30, 16), (32 << 30, 32)];
const LARGEST_CLUSTER: u32 = 64;
const FEWEST_CLUSTERS: u32 = 65_536;
const FEWEST_RESERVED: u32 = 32;
/// Where the start of the volume and its count of free clusters are repeated.
const COPY: usize = 6;
const PER_TABLE_BLOCK: u32 = (BLOCK / 4) as u32;
/// Files that EvolOS adds later need a place in their folder.
const SPARE_ENTRIES: usize = 32;
/// January 1, 1980.
const FIRST_DAY: [u8; 2] = [0x21, 0];
const MEDIA: u8 = 0xF8;

#[derive(Clone, Copy, Debug)]
pub struct Volume {
    pub blocks: u32,
    pub blocks_per_cluster: u32,
    pub clusters: u32,
    pub reserved: u32,
    pub table_blocks: u32,
}

impl Volume {
    /// `None` if a disk with so many blocks is too small for any.
    pub fn new(disk_blocks: u64) -> Option<Volume> {
        // At the end is the copy of the partition table.
        let room = disk_blocks.checked_sub(2 * START)?.min(MOST_BLOCKS);
        let blocks = (room - room % START) as u32;
        let bytes = u64::from(blocks) * BLOCK as u64;
        let fitting = CLUSTERS.iter().find(|(most, _)| bytes <= *most);
        let blocks_per_cluster = fitting.map_or(LARGEST_CLUSTER, |(_, blocks)| *blocks);
        let rest = blocks.checked_sub(FEWEST_RESERVED)? + 2 * blocks_per_cluster;
        let table_blocks = rest.div_ceil(PER_TABLE_BLOCK * blocks_per_cluster + 2);
        let before = (FEWEST_RESERVED + 2 * table_blocks).next_multiple_of(START as u32);
        let clusters = blocks.checked_sub(before)? / blocks_per_cluster;
        (clusters >= FEWEST_CLUSTERS).then_some(Volume {
            blocks,
            blocks_per_cluster,
            clusters,
            reserved: before - 2 * table_blocks,
            table_blocks,
        })
    }

    pub fn cluster_bytes(&self) -> usize {
        self.blocks_per_cluster as usize * BLOCK
    }

    /// Up to the end of the last cluster that is used.
    pub fn used_blocks(&self, clusters: u32) -> u64 {
        let before = self.reserved + 2 * self.table_blocks;
        u64::from(before) + u64::from(clusters) * u64::from(self.blocks_per_cluster)
    }

    /// Everything before the tables.
    pub fn head(&self, serial: [u8; 4], used: u32) -> Vec<u8> {
        let mut first = vec![0; BLOCK];
        let mut put = |place: usize, data: &[u8]| {
            first[place..place + data.len()].copy_from_slice(data);
        };
        put(0, &[0xEB, 0x58, 0x90]);
        put(3, b"EVOLOS  ");
        put(11, &(BLOCK as u16).to_le_bytes());
        put(13, &[self.blocks_per_cluster as u8]);
        put(14, &(self.reserved as u16).to_le_bytes());
        put(16, &[2]);
        put(21, &[MEDIA]);
        put(24, &63_u16.to_le_bytes());
        put(26, &255_u16.to_le_bytes());
        put(28, &(START as u32).to_le_bytes());
        put(32, &self.blocks.to_le_bytes());
        put(36, &self.table_blocks.to_le_bytes());
        put(44, &FIRST_CLUSTER.to_le_bytes());
        put(48, &1_u16.to_le_bytes());
        put(50, &(COPY as u16).to_le_bytes());
        put(64, &[0x80, 0, 0x29]);
        put(67, &serial);
        put(71, b"EVOLOS     FAT32   ");
        put(510, &[0x55, 0xAA]);

        let mut count = vec![0; BLOCK];
        let mut put = |place: usize, number: u32| {
            count[place..place + 4].copy_from_slice(&number.to_le_bytes());
        };
        put(0, 0x4161_5252);
        put(484, 0x6141_7272);
        put(488, self.clusters - used);
        put(492, FIRST_CLUSTER + used);
        put(508, 0xAA55_0000);

        let mut head = [first, count].concat();
        let start = head.clone();
        head.resize(self.reserved as usize * BLOCK, 0);
        head[COPY * BLOCK..][..start.len()].copy_from_slice(&start);
        head
    }

    /// The entries of one block of a table, if every piece has so many clusters
    /// in a row.
    pub fn table_block(&self, index: u32, ends: &[u32]) -> Vec<u8> {
        let first = index * PER_TABLE_BLOCK;
        let after = ends.partition_point(|end| *end < first);
        let mut ends = ends[after..].iter().peekable();
        let entry = |cluster: u32| match cluster {
            0 => LAST_CLUSTER & !0xFF | u32::from(MEDIA),
            1 => CLUSTER_BITS,
            _ => match ends.peek() {
                None => 0,
                Some(end) if **end == cluster => {
                    ends.next();
                    CLUSTER_BITS
                }
                Some(_) => cluster + 1,
            },
        };
        let entries = (first..first + PER_TABLE_BLOCK).map(entry);
        entries.flat_map(u32::to_le_bytes).collect()
    }
}

/// Goes into one or more clusters in a row.
pub struct Piece {
    pub clusters: u64,
    pub content: Source,
}

pub enum Source {
    Folder(Vec<u8>),
    /// Copied as it is.
    File {
        cluster: u32,
        bytes: u32,
    },
    /// Belongs to this one disk or stick.
    Saved {
        cluster: u32,
        bytes: u32,
        kind: Saved,
    },
}

/// Where everything gets its place, in the order of the disk.
pub struct Plan {
    pub pieces: Vec<Piece>,
    pub clusters: u64,
    cluster_bytes: usize,
}

impl Plan {
    pub fn new(top: &[Node], cluster_bytes: usize) -> Plan {
        let mut plan = Plan {
            pieces: Vec::new(),
            clusters: 0,
            cluster_bytes,
        };
        plan.folder(top, None, &mut Vec::new());
        plan
    }

    /// The last cluster of each piece.
    pub fn ends(&self) -> Vec<u32> {
        let mut next = FIRST_CLUSTER;
        let ends = self.pieces.iter().map(|piece| {
            next += piece.clusters as u32;
            next - 1
        });
        ends.collect()
    }

    /// Returns its first cluster. It means nothing if not everything fits.
    fn add(&mut self, bytes: usize, content: Source) -> u32 {
        let clusters = bytes.div_ceil(self.cluster_bytes) as u64;
        let first = u64::from(FIRST_CLUSTER) + self.clusters;
        self.clusters += clusters;
        self.pieces.push(Piece { clusters, content });
        first as u32
    }

    fn folder(&mut self, nodes: &[Node], parent: Option<u32>, path: &mut Vec<Name>) -> u32 {
        let entries: usize = nodes.iter().map(|node| node.entries.len()).sum();
        let own = self.pieces.len();
        let bytes = (entries + 2 + SPARE_ENTRIES) * ENTRY;
        let first = self.add(bytes, Source::Folder(Vec::new()));
        let mut data = Vec::new();
        if let Some(parent) = parent {
            data.extend(link(b".          ", first));
            data.extend(link(b"..         ", parent));
        }
        for node in nodes {
            let cluster = match &node.content {
                Content::File { bytes: 0, .. } => 0,
                Content::File { cluster, bytes } => {
                    let (cluster, bytes) = (*cluster, *bytes);
                    let source = match saved::kind(path, &node.name(), bytes) {
                        Some(kind) => Source::Saved {
                            cluster,
                            bytes,
                            kind,
                        },
                        None => Source::File { cluster, bytes },
                    };
                    self.add(bytes as usize, source)
                }
                Content::Folder(nodes) => {
                    path.push(node.name());
                    // The top folder has no number of its own there.
                    let parent = parent.map_or(0, |_| first);
                    let cluster = self.folder(nodes, Some(parent), path);
                    path.pop();
                    cluster
                }
            };
            data.extend(node.entries.iter().flatten());
            let entry = data.len() - ENTRY;
            put_cluster(&mut data[entry..], cluster);
        }
        self.pieces[own].content = Source::Folder(data);
        first
    }
}

fn link(name: &Name, cluster: u32) -> [u8; ENTRY] {
    let mut entry = [0; ENTRY];
    entry[..11].copy_from_slice(name);
    entry[11] = IS_FOLDER;
    for day in [16, 18, 24] {
        entry[day..day + 2].copy_from_slice(&FIRST_DAY);
    }
    put_cluster(&mut entry, cluster);
    entry
}

fn put_cluster(entry: &mut [u8], cluster: u32) {
    let [low, more, high, highest] = cluster.to_le_bytes();
    entry[20..22].copy_from_slice(&[high, highest]);
    entry[26..28].copy_from_slice(&[low, more]);
}
