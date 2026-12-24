//! Finds a file on a disk with FAT32, without changing anything there.
//! Source: Microsoft FAT32 File System Specification, version 1.03.

use alloc::vec::Vec;
use evolos_protocol::BLOCK;

/// One disk.
pub trait Disk {
    /// Returns [`BLOCK`] bytes.
    fn read(&mut self, block: u64) -> Option<Vec<u8>>;
    fn write(&mut self, block: u64, data: &[u8]) -> Option<()>;
    /// Afterwards everything written survives a power cut.
    fn flush(&mut self) -> Option<()>;
}

/// A folder is not longer than this, even with the smallest clusters.
const MAX_CLUSTERS: usize = 4096;
const FIRST_CLUSTER: u32 = 2;
/// The upper four bits have no meaning.
const CLUSTER_BITS: u32 = 0x0FFF_FFFF;
const LAST_CLUSTER: u32 = 0x0FFF_FFF8;
/// Volumes with fewer have smaller entries in their table.
const FEWEST_CLUSTERS: u32 = 65_525;

const ENTRY: usize = 32;
const IS_VOLUME: u8 = 0x08;
const IS_FOLDER: u8 = 0x10;

/// Where the blocks of a file are.
#[derive(Debug, PartialEq, Eq)]
pub struct Place {
    /// First block of each cluster.
    clusters: Vec<u64>,
    blocks_per_cluster: u64,
    pub bytes: u32,
}

impl Place {
    /// `None` behind the end of the file.
    pub fn block(&self, index: usize) -> Option<u64> {
        let index = index as u64;
        if index * BLOCK as u64 >= self.bytes.into() {
            return None;
        }
        let cluster = self
            .clusters
            .get((index / self.blocks_per_cluster) as usize)?;
        Some(cluster + index % self.blocks_per_cluster)
    }
}

struct Volume<'a, D> {
    disk: &'a mut D,
    table: u64,
    data: u64,
    blocks_per_cluster: u64,
    clusters: u32,
}

/// The volume begins at the block `start`. Names are written as in "A.TXT".
pub fn find(disk: &mut impl Disk, start: u64, folders: &[&str], file: &str) -> Option<Place> {
    let (mut volume, mut folder) = Volume::open(disk, start)?;
    for name in folders {
        let entry = volume.look_up(folder, name)?;
        if entry.attributes & IS_FOLDER == 0 {
            return None;
        }
        folder = entry.cluster;
    }
    let entry = volume.look_up(folder, file)?;
    if entry.attributes & IS_FOLDER != 0 {
        return None;
    }
    let clusters = volume.chain(entry.cluster)?;
    let room = clusters.len() as u64 * volume.blocks_per_cluster * BLOCK as u64;
    (room >= entry.bytes.into()).then_some(Place {
        clusters,
        blocks_per_cluster: volume.blocks_per_cluster,
        bytes: entry.bytes,
    })
}

struct Entry {
    attributes: u8,
    cluster: u32,
    bytes: u32,
}

impl<'a, D: Disk> Volume<'a, D> {
    /// Also returns the first cluster of the top folder.
    fn open(disk: &'a mut D, start: u64) -> Option<(Self, u32)> {
        let head = disk.read(start)?;
        let blocks_per_cluster = *head.get(13)?;
        let (reserved, tables) = (word(&head, 14)?, *head.get(16)?);
        let is_fat32 = word(&head, 17)? == 0 && word(&head, 22)? == 0;
        let is_whole = word(&head, 510)? == 0xAA55 && word(&head, 11)? == BLOCK as u16;
        if !is_fat32
            || !is_whole
            || !blocks_per_cluster.is_power_of_two()
            || reserved == 0
            || tables == 0
        {
            return None;
        }
        let table_blocks = long(&head, 36)?;
        let before = u64::from(reserved) + u64::from(tables) * u64::from(table_blocks);
        let data_blocks = u64::from(long(&head, 32)?).checked_sub(before)?;
        let clusters = (data_blocks / u64::from(blocks_per_cluster)) as u32;
        let entries = u64::from(table_blocks) * (BLOCK / 4) as u64;
        if clusters < FEWEST_CLUSTERS || entries < u64::from(clusters + FIRST_CLUSTER) {
            return None;
        }
        let flags = word(&head, 40)?;
        let active = if flags & 0x80 != 0 { flags & 0xF } else { 0 };
        if active >= tables.into() {
            return None;
        }
        let first_table = start.checked_add(reserved.into())?;
        let volume = Volume {
            disk,
            table: first_table + u64::from(active) * u64::from(table_blocks),
            data: start.checked_add(before)?,
            blocks_per_cluster: blocks_per_cluster.into(),
            clusters,
        };
        Some((volume, long(&head, 44)?))
    }

    /// First block of every cluster of a file or folder.
    fn chain(&mut self, first: u32) -> Option<Vec<u64>> {
        let mut chain = Vec::new();
        let mut cached = None;
        let mut cluster = first;
        loop {
            let index = cluster.checked_sub(FIRST_CLUSTER)?;
            if index >= self.clusters || chain.len() == MAX_CLUSTERS {
                return None;
            }
            chain.push(self.data + u64::from(index) * self.blocks_per_cluster);
            let place = cluster as usize * 4;
            let block = self.table + (place / BLOCK) as u64;
            if cached.as_ref().is_none_or(|(number, _)| *number != block) {
                cached = Some((block, self.disk.read(block)?));
            }
            let (_, data) = cached.as_ref()?;
            cluster = long(data, place % BLOCK)? & CLUSTER_BITS;
            if cluster >= LAST_CLUSTER {
                return Some(chain);
            }
        }
    }

    fn look_up(&mut self, folder: u32, name: &str) -> Option<Entry> {
        let name = short_name(name)?;
        for cluster in self.chain(folder)? {
            for block in cluster..cluster + self.blocks_per_cluster {
                let data = self.disk.read(block)?;
                for entry in data.as_chunks::<ENTRY>().0 {
                    if entry[0] == 0 {
                        return None;
                    }
                    if entry.starts_with(&name) && entry[11] & IS_VOLUME == 0 {
                        let high = u32::from(word(entry, 20)?);
                        return Some(Entry {
                            attributes: entry[11],
                            cluster: high << 16 | u32::from(word(entry, 26)?),
                            bytes: long(entry, 28)?,
                        });
                    }
                }
            }
        }
        None
    }
}

/// "A.TXT" as folders store it.
fn short_name(name: &str) -> Option<[u8; 11]> {
    let (stem, ending) = name.split_once('.').unwrap_or((name, ""));
    let mut short = [b' '; 11];
    short[..8]
        .get_mut(..stem.len())?
        .copy_from_slice(stem.as_bytes());
    short[8..]
        .get_mut(..ending.len())?
        .copy_from_slice(ending.as_bytes());
    Some(short)
}

pub(crate) fn word(data: &[u8], place: usize) -> Option<u16> {
    let bytes = data.get(place..place + 2)?;
    Some(u16::from_le_bytes(bytes.try_into().ok()?))
}

pub(crate) fn long(data: &[u8], place: usize) -> Option<u32> {
    let bytes = data.get(place..place + 4)?;
    Some(u32::from_le_bytes(bytes.try_into().ok()?))
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use alloc::{collections::BTreeMap, vec};

    pub const START: u64 = 2048;
    const RESERVED: u64 = 32;
    const TABLE_BLOCKS: u64 = 520;
    const DATA: u64 = START + RESERVED + 2 * TABLE_BLOCKS;
    const PER_CLUSTER: u64 = 2;

    /// A disk in memory. Blocks that nobody wrote are zero.
    #[derive(Clone, Default)]
    pub struct Stick {
        pub blocks: BTreeMap<u64, Vec<u8>>,
        /// Writes until the power is cut.
        pub writes_left: Option<usize>,
        /// Reads that work before one fails.
        pub fails_after: Option<usize>,
        pub writes: usize,
        pub flushes: usize,
    }

    impl Disk for Stick {
        fn read(&mut self, block: u64) -> Option<Vec<u8>> {
            if let Some(left) = self.fails_after.take() {
                self.fails_after = Some(left.checked_sub(1)?);
            }
            Some(self.blocks.get(&block).cloned().unwrap_or(vec![0; BLOCK]))
        }

        fn write(&mut self, block: u64, data: &[u8]) -> Option<()> {
            assert_eq!(data.len(), BLOCK);
            if let Some(left) = &mut self.writes_left {
                *left = left.checked_sub(1)?;
            }
            self.writes += 1;
            self.blocks.insert(block, data.into());
            Some(())
        }

        fn flush(&mut self) -> Option<()> {
            self.flushes += 1;
            Some(())
        }
    }

    impl Stick {
        fn put(&mut self, block: u64, place: usize, bytes: &[u8]) {
            let data = self.blocks.entry(block).or_insert(vec![0; BLOCK]);
            data[place..place + bytes.len()].copy_from_slice(bytes);
        }

        fn link(&mut self, cluster: u32, next: u32) {
            let place = cluster as usize * 4;
            let block = START + RESERVED + (place / BLOCK) as u64;
            self.put(block, place % BLOCK, &next.to_le_bytes());
        }

        fn entry(&mut self, block: u64, index: usize, name: &[u8; 11], kind: u8, to: (u32, u32)) {
            let (cluster, bytes) = to;
            let mut entry = [0; ENTRY];
            entry[..11].copy_from_slice(name);
            entry[11] = kind;
            entry[20..22].copy_from_slice(&((cluster >> 16) as u16).to_le_bytes());
            entry[26..28].copy_from_slice(&(cluster as u16).to_le_bytes());
            entry[28..].copy_from_slice(&bytes.to_le_bytes());
            self.put(block, index * ENTRY, &entry);
        }
    }

    impl Stick {
        /// Another file in EVOLOS/SAVED, in clusters that follow each other.
        pub fn add_file(&mut self, name: &[u8; 11], cluster: u32, content: &[u8]) {
            let to = (cluster, content.len() as u32);
            self.entry(block_of(4), 1, name, 0x20, to);
            for (index, data) in content.chunks(BLOCK).enumerate() {
                self.put(block_of(cluster) + index as u64, 0, data);
            }
            let count = content.len().div_ceil(PER_CLUSTER as usize * BLOCK) as u32;
            for index in cluster..cluster + count - 1 {
                self.link(index, index + 1);
            }
            self.link(cluster + count - 1, LAST_CLUSTER);
        }
    }

    pub fn block_of(cluster: u32) -> u64 {
        DATA + u64::from(cluster - FIRST_CLUSTER) * PER_CLUSTER
    }

    /// With the file EVOLOS/SAVED/SETTINGS.DAT. Its clusters go from 100 to
    /// 109 and then on from 70000.
    pub fn stick(bytes: u32) -> Stick {
        let mut stick = Stick::default();
        stick.put(START, 11, &(BLOCK as u16).to_le_bytes());
        stick.put(START, 13, &[PER_CLUSTER as u8]);
        stick.put(START, 14, &(RESERVED as u16).to_le_bytes());
        stick.put(START, 16, &[2]);
        let blocks = DATA - START + 66_000 * PER_CLUSTER + 1;
        let blocks = blocks.max(DATA - START + 80_000);
        stick.put(START, 32, &(blocks as u32).to_le_bytes());
        stick.put(START, 36, &(TABLE_BLOCKS as u32).to_le_bytes());
        stick.put(START, 44, &2_u32.to_le_bytes());
        stick.put(START, 510, &[0x55, 0xAA]);

        for (cluster, next) in [(2, 5), (5, LAST_CLUSTER), (3, u32::MAX), (4, u32::MAX)] {
            stick.link(cluster, next);
        }
        let top = block_of(2);
        stick.entry(top, 0, b"EVOLOS     ", IS_VOLUME, (0, 0));
        for index in 1..32 {
            let block = top + index as u64 / 16;
            stick.entry(block, index % 16, b"\xE5THER   TXT", 0, (9, 9));
        }
        stick.entry(block_of(5), 0, b"EVOLOS     ", IS_FOLDER, (3, 0));
        stick.entry(block_of(3), 0, b"SETTINGSDAT", 0x0F, (0, 0));
        stick.entry(block_of(3), 1, b"SAVED      ", IS_FOLDER, (4, 0));
        stick.entry(block_of(4), 0, b"SETTINGSDAT", 0x20, (100, bytes));
        let count = bytes.div_ceil((PER_CLUSTER as usize * BLOCK) as u32);
        for index in 0..count {
            let is_last = index + 1 == count;
            let next = if is_last {
                u32::MAX
            } else {
                cluster(index + 1)
            };
            stick.link(cluster(index), next);
        }
        stick
    }

    fn cluster(index: u32) -> u32 {
        if index < 10 {
            100 + index
        } else {
            60_000 + index
        }
    }

    pub fn find_settings(stick: &mut Stick) -> Option<Place> {
        find(stick, START, &["EVOLOS", "SAVED"], "SETTINGS.DAT")
    }

    #[test]
    fn a_file_in_pieces_is_found() {
        let mut stick = stick(1 << 20);
        let place = find_settings(&mut stick).unwrap();
        assert_eq!(place.bytes, 1 << 20);
        assert_eq!(place.block(0), Some(block_of(100)));
        assert_eq!(place.block(19), Some(block_of(109) + 1));
        assert_eq!(place.block(20), Some(block_of(60_010)));
        assert!(place.block(2047).is_some());
        assert_eq!(place.block(2048), None);
        assert_eq!(stick.writes, 0);
    }

    #[test]
    fn what_is_not_there_is_not_found() {
        let mut stick = stick(3000);
        for (folders, file) in [
            (&["EVOLOS"][..], "SETTINGS.DAT"),
            (&["EVOLOS", "SAVED"], "OTHER.DAT"),
            (&["EVOLOS", "SAVED", "SETTINGS.DAT"], "A.TXT"),
            (&["EVOLOS"], "SAVED"),
            (&["EVOLOS"], "MUCH_TOO_LONG.DAT"),
        ] {
            assert_eq!(find(&mut stick, START, folders, file), None);
        }
        assert_eq!(find(&mut stick, 0, &[], "A.TXT"), None);
        assert_eq!(find(&mut stick, u64::MAX, &[], "A.TXT"), None);
    }

    #[test]
    fn broken_tables_do_no_harm() {
        let good = stick(1 << 20);
        for (cluster, next) in [
            (109, 100),
            (109, 0),
            (109, 1),
            (109, 90_000),
            (109, LAST_CLUSTER),
        ] {
            let mut broken = good.clone();
            broken.link(cluster, next);
            assert_eq!(find_settings(&mut broken), None, "{next}");
        }
    }

    #[test]
    fn broken_heads_do_no_harm() {
        let good = stick(1 << 20);
        for (place, bytes) in [
            (11, &[0, 16][..]),
            (13, &[0]),
            (13, &[3]),
            (14, &[0, 0]),
            (16, &[0]),
            (17, &[1]),
            (22, &[1]),
            (32, &[0; 4]),
            (32, &[0xFF; 4]),
            (36, &[0xFF; 4]),
            (36, &[1, 0, 0, 0]),
            (40, &[0x82]),
            (44, &[0xFF; 4]),
            (510, &[0]),
        ] {
            let mut broken = good.clone();
            broken.put(START, place, bytes);
            assert_eq!(find_settings(&mut broken), None, "{place}");
        }
    }

    #[test]
    fn only_the_active_table_counts() {
        let mut stick = stick(3000);
        stick.put(START, 40, &[0x81]);
        assert_eq!(find_settings(&mut stick), None, "the second one is empty");
        for block in START + RESERVED..START + RESERVED + TABLE_BLOCKS {
            if let Some(data) = stick.blocks.remove(&block) {
                stick.blocks.insert(block + TABLE_BLOCKS, data);
            }
        }
        assert!(find_settings(&mut stick).is_some());
    }
}
