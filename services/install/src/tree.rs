//! Lists everything in the folders of EvolOS, with the entries as they are.
//! Source: Microsoft FAT32 File System Specification, version 1.03.

use alloc::vec::Vec;
use evolos_storage::fat::{
    Chain, Disk, ENTRY, IS_FOLDER, IS_LONG_NAME, IS_VOLUME, Shape, WAS_REMOVED, long, word,
};

pub type Entry = [u8; ENTRY];
/// As folders store it.
pub type Name = [u8; 11];

/// Everything that EvolOS needs. The rest of a stick may be private.
const FOLDERS: [&Name; 2] = [b"EFI        ", b"EVOLOS     "];
/// Far more than there are. A broken folder could go on forever.
const MOST_ENTRIES: usize = 20_000;
const DEEPEST: usize = 8;

#[derive(Debug, PartialEq, Eq)]
pub struct Node {
    /// The parts of its long name, then the entry itself.
    pub entries: Vec<Entry>,
    pub content: Content,
}

#[derive(Debug, PartialEq, Eq)]
pub enum Content {
    File { cluster: u32, bytes: u32 },
    Folder(Vec<Node>),
}

impl Node {
    pub fn name(&self) -> Name {
        let entry = self.entries.last().and_then(|entry| entry.first_chunk());
        entry.copied().unwrap_or_default()
    }
}

/// `None` if a folder is missing or cannot be read.
pub fn read(disk: &mut impl Disk, shape: &Shape) -> Option<Vec<Node>> {
    let mut left = MOST_ENTRIES;
    let mut folders = folder(disk, shape, shape.top, 0, &mut left)?;
    folders.retain(|node| matches!(node.content, Content::Folder(_)));
    (folders.len() == FOLDERS.len()).then_some(folders)
}

fn folder(
    disk: &mut impl Disk,
    shape: &Shape,
    first: u32,
    depth: usize,
    left: &mut usize,
) -> Option<Vec<Node>> {
    let mut nodes = Vec::new();
    let mut entries = Vec::new();
    let mut chain = Chain::new(*shape, first);
    while let Some(start) = chain.next(disk)? {
        for block in start..start + shape.blocks_per_cluster {
            let data = disk.read(block)?;
            for entry in data.as_chunks::<ENTRY>().0 {
                *left = left.checked_sub(1)?;
                match entry[0] {
                    0 => return Some(nodes),
                    WAS_REMOVED | b'.' => {
                        entries.clear();
                        continue;
                    }
                    _ => entries.push(*entry),
                }
                if entry[11] == IS_LONG_NAME {
                    continue;
                }
                let entries = core::mem::take(&mut entries);
                let is_meant = depth > 0 || FOLDERS.iter().any(|name| entry.starts_with(*name));
                if entry[11] & IS_VOLUME != 0 || !is_meant {
                    continue;
                }
                let cluster = u32::from(word(entry, 20)?) << 16 | u32::from(word(entry, 26)?);
                let content = if entry[11] & IS_FOLDER == 0 {
                    let bytes = long(entry, 28)?;
                    Content::File { cluster, bytes }
                } else if depth < DEEPEST {
                    Content::Folder(folder(disk, shape, cluster, depth + 1, left)?)
                } else {
                    return None;
                };
                nodes.push(Node { entries, content });
            }
        }
    }
    Some(nodes)
}
