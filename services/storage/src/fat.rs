//! Files and folders on a disk with FAT32.
//! Source: Microsoft FAT32 File System Specification, version 1.03.

use alloc::{format, string::String, vec::Vec};
use evolos_protocol::{BLOCK, MANY_BLOCKS};
use evolos_release::PLACE_BYTES;

/// One disk.
pub trait Disk {
    /// Returns [`BLOCK`] bytes.
    fn read(&mut self, block: u64) -> Option<Vec<u8>>;
    fn write(&mut self, block: u64, data: &[u8]) -> Option<()>;
    /// Afterwards everything written survives a power cut.
    fn flush(&mut self) -> Option<()>;

    /// Several blocks in a row, at most [`MANY`].
    fn read_many(&mut self, block: u64, count: usize) -> Option<Vec<u8>> {
        self.read_each(block, count)
    }

    /// As many blocks as there is data, at most [`MANY`].
    fn write_many(&mut self, block: u64, data: &[u8]) -> Option<()> {
        self.write_each(block, data)
    }

    /// The same with one request for each block.
    fn read_each(&mut self, block: u64, count: usize) -> Option<Vec<u8>> {
        let mut data = Vec::with_capacity(count * BLOCK);
        for index in 0..count as u64 {
            data.extend(self.read(block + index)?);
        }
        Some(data)
    }

    fn write_each(&mut self, block: u64, data: &[u8]) -> Option<()> {
        for (index, data) in data.chunks(BLOCK).enumerate() {
            self.write(block + index as u64, data)?;
        }
        Some(())
    }
}

/// Blocks in one step, so that other work never waits long.
pub const MANY: usize = MANY_BLOCKS;

/// Room for a whole version with clusters of 1 KB. A folder is never longer.
const MAX_CLUSTERS: usize = PLACE_BYTES >> 10;
pub const FIRST_CLUSTER: u32 = 2;
/// The upper four bits have no meaning.
pub const CLUSTER_BITS: u32 = 0x0FFF_FFFF;
pub const LAST_CLUSTER: u32 = 0x0FFF_FFF8;
/// Volumes with fewer have smaller entries in their table.
const FEWEST_CLUSTERS: u32 = 65_525;

/// Bytes of an entry in a folder.
pub const ENTRY: usize = 32;
pub const IS_VOLUME: u8 = 0x08;
pub const IS_FOLDER: u8 = 0x10;
/// Marks a part of a long name, which stands before its entry.
pub const IS_LONG_NAME: u8 = 0x0F;
/// The number of a part that is the first and the last one.
const ONLY_PART: u8 = 0x41;
/// Where the letters of such a part are.
const LETTERS: [core::ops::Range<usize>; 3] = [1..11, 14..26, 28..32];
/// Letters in it.
const LONGEST_NAME: usize = 13;
/// Changed since the last backup.
const IS_NEW: u8 = 0x20;
pub const WAS_REMOVED: u8 = 0xE5;
/// January 1, 1980. EvolOS may not know the date.
const FIRST_DAY: u16 = 1 << 5 | 1;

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

/// Where the parts of a volume are.
#[derive(Clone, Copy, Debug)]
pub struct Shape {
    /// First block of the table that counts, and of the one behind it.
    pub table: u64,
    pub table_blocks: u64,
    data: u64,
    pub blocks_per_cluster: u64,
    /// The first has the number [`FIRST_CLUSTER`].
    pub clusters: u32,
    /// Where its top folder begins.
    pub top: u32,
}

/// The clusters of a file, one after the other.
pub struct Chain {
    shape: Shape,
    /// `None` behind the last one.
    next: Option<u32>,
    /// The part of the table that was read last.
    known: Option<(u64, Vec<u8>)>,
}

impl Chain {
    pub fn new(shape: Shape, first: u32) -> Self {
        Chain {
            shape,
            next: Some(first),
            known: None,
        }
    }

    /// Whether the next cluster begins with this block.
    pub fn continues_at(&self, block: u64) -> bool {
        let next = self.next.filter(|cluster| *cluster >= FIRST_CLUSTER);
        next.is_some_and(|cluster| self.shape.first_block(cluster) == block)
    }

    /// The first block of the next cluster. The outer `None` means that the
    /// disk cannot be read or that the table makes no sense. It is worth
    /// another try.
    pub fn next(&mut self, disk: &mut impl Disk) -> Option<Option<u64>> {
        let Some(cluster) = self.next else {
            return Some(None);
        };
        if cluster.checked_sub(FIRST_CLUSTER)? >= self.shape.clusters {
            return None;
        }
        let place = cluster as usize * 4;
        let block = self.shape.table + (place / BLOCK) as u64;
        if self.known.as_ref().is_none_or(|(known, _)| *known != block) {
            self.known = Some((block, disk.read(block)?));
        }
        let (_, data) = self.known.as_ref()?;
        let next = long(data, place % BLOCK)? & CLUSTER_BITS;
        self.next = (next < LAST_CLUSTER).then_some(next);
        Some(Some(self.shape.first_block(cluster)))
    }
}

struct Volume<'a, D> {
    disk: &'a mut D,
    shape: Shape,
}

/// The volume begins at the block `start`. Names are written as in "A.TXT". A
/// longer one has at most 13 letters, all of them ASCII.
pub fn find(disk: &mut impl Disk, start: u64, folders: &[&str], file: &str) -> Option<Place> {
    let shape = Shape::read(disk, start)?;
    let mut volume = Volume { disk, shape };
    let folder = volume.enter(folders)??;
    let entry = volume.look_up(folder, file)??;
    if entry.attributes & IS_FOLDER != 0 {
        return None;
    }
    let clusters = volume.chain(entry.cluster)?;
    let room = clusters.len() as u64 * shape.blocks_per_cluster * BLOCK as u64;
    (room >= entry.bytes.into()).then_some(Place {
        clusters,
        blocks_per_cluster: shape.blocks_per_cluster,
        bytes: entry.bytes,
    })
}

pub struct TooLarge;

/// A whole file of the folder EVOLOS, `None` if there is none or if the disk
/// fails.
pub fn read_file(
    disk: &mut impl Disk,
    start: u64,
    file: &str,
    most: usize,
) -> Option<Result<Vec<u8>, TooLarge>> {
    let place = find(disk, start, &["EVOLOS"], file)?;
    let bytes = place.bytes as usize;
    if bytes > most {
        return Some(Err(TooLarge));
    }
    let mut data = Vec::with_capacity(bytes);
    let mut index = 0;
    while let Some(block) = place.block(index) {
        data.extend(disk.read(block)?);
        index += 1;
    }
    data.truncate(bytes);
    Some(Ok(data))
}

/// A file or folder.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Entry {
    /// Its block and its place there.
    place: (u64, usize),
    attributes: u8,
    pub cluster: u32,
    pub bytes: u32,
}

impl Entry {
    fn read(entry: &[u8; ENTRY], place: (u64, usize)) -> Option<Self> {
        let high = u32::from(word(entry, 20)?);
        Some(Entry {
            place,
            attributes: entry[11],
            cluster: high << 16 | u32::from(word(entry, 26)?),
            bytes: long(entry, 28)?,
        })
    }

    pub fn is_file(&self) -> bool {
        self.attributes & IS_FOLDER == 0
    }
}

/// Where new entries go.
struct Room {
    place: (u64, usize),
    /// Entries before it that were never used. A folder ends at the first of
    /// them, so they have to become removed ones.
    gap: Option<(u64, usize)>,
}

impl Shape {
    /// `None` if there is no volume that makes sense.
    pub fn read(disk: &mut impl Disk, start: u64) -> Option<Self> {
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
        Some(Shape {
            table: first_table + u64::from(active) * u64::from(table_blocks),
            table_blocks: table_blocks.into(),
            data: start.checked_add(before)?,
            blocks_per_cluster: blocks_per_cluster.into(),
            clusters,
            top: long(&head, 44)?,
        })
    }

    /// Clusters are at least [`FIRST_CLUSTER`].
    pub fn first_block(&self, cluster: u32) -> u64 {
        self.data + u64::from(cluster - FIRST_CLUSTER) * self.blocks_per_cluster
    }

    /// The outer `None` means that the disk cannot be read.
    pub fn look_up(
        &self,
        disk: &mut impl Disk,
        folders: &[&str],
        name: &str,
    ) -> Option<Option<Entry>> {
        let mut volume = Volume { disk, shape: *self };
        match volume.enter(folders)? {
            Some(folder) => volume.look_up(folder, name),
            None => Some(None),
        }
    }

    /// The first files in a folder with their short names, none if there is no
    /// folder. The outer `None` means that the disk cannot be read.
    pub fn files(
        &self,
        disk: &mut impl Disk,
        folders: &[&str],
        most: usize,
    ) -> Option<Vec<(String, Entry)>> {
        let mut volume = Volume { disk, shape: *self };
        let mut files = Vec::new();
        let Some(folder) = volume.enter(folders)? else {
            return Some(files);
        };
        for cluster in volume.chain(folder)? {
            for block in cluster..cluster + self.blocks_per_cluster {
                let data = volume.disk.read(block)?;
                for (index, entry) in data.as_chunks::<ENTRY>().0.iter().enumerate() {
                    if entry[0] == 0 || files.len() == most {
                        return Some(files);
                    }
                    let is_file = entry[11] & (IS_VOLUME | IS_FOLDER) == 0;
                    if entry[0] != WAS_REMOVED && is_file {
                        files.push((name_of(entry), Entry::read(entry, (block, index))?));
                    }
                }
            }
        }
        Some(files)
    }

    /// Adds a file with one write. The error says why there is none.
    pub fn add_entry(
        &self,
        disk: &mut impl Disk,
        folders: &[&str],
        name: &str,
        (cluster, bytes): (u32, u32),
    ) -> Result<(), &'static str> {
        const SILENT: &str = "the folder cannot be read";
        let mut volume = Volume { disk, shape: *self };
        let folder = volume.enter(folders).ok_or(SILENT)?;
        let folder = folder.ok_or("there is no folder")?;
        if volume.look_up(folder, name).ok_or(SILENT)?.is_some() {
            return Err("there is such a file");
        }
        const WRONG: &str = "the name is wrong";
        let mut new = Vec::new();
        let short = match short_name(name) {
            Some(short) => short,
            None => {
                let short = volume.unused_short_name(folder, name).ok_or(SILENT)?;
                let short = short.ok_or(WRONG)?;
                new.extend(long_name(name, &short).ok_or(WRONG)?);
                short
            }
        };
        let mut entry = [0; ENTRY];
        entry[..11].copy_from_slice(&short);
        entry[11] = IS_NEW;
        for day in [16, 18, 24] {
            entry[day..day + 2].copy_from_slice(&FIRST_DAY.to_le_bytes());
        }
        point_to(&mut entry, (cluster, bytes));
        new.extend(entry);
        let room = volume.free_place(folder, new.len() / ENTRY);
        let room = room.ok_or(SILENT)?.ok_or("the folder is full")?;
        const DEAF: &str = "the folder cannot be written";
        if let Some(gap) = room.gap {
            let close = |old: &mut [u8]| {
                let entries = old.as_chunks_mut::<ENTRY>().0;
                entries.iter_mut().for_each(|entry| entry[0] = WAS_REMOVED);
            };
            change_entry(disk, gap, close).ok_or(DEAF)?;
        }
        let write = |old: &mut [u8]| old[..new.len()].copy_from_slice(&new);
        change_entry(disk, room.place, write).ok_or(DEAF)
    }

    /// Gives a file another content with one write.
    pub fn replace(&self, disk: &mut impl Disk, entry: &Entry, to: (u32, u32)) -> Option<()> {
        change_entry(disk, entry.place, |old| point_to(old, to))
    }

    /// Afterwards nothing refers to the clusters of the file.
    pub fn remove_entry(&self, disk: &mut impl Disk, entry: &Entry) -> Option<()> {
        change_entry(disk, entry.place, |old| old[0] = WAS_REMOVED)
    }
}

fn point_to(entry: &mut [u8], (cluster, bytes): (u32, u32)) {
    entry[20..22].copy_from_slice(&((cluster >> 16) as u16).to_le_bytes());
    entry[26..28].copy_from_slice(&(cluster as u16).to_le_bytes());
    entry[28..ENTRY].copy_from_slice(&bytes.to_le_bytes());
}

/// `change` gets the block from this entry on.
fn change_entry(
    disk: &mut impl Disk,
    (block, index): (u64, usize),
    change: impl Fn(&mut [u8]),
) -> Option<()> {
    let mut data = disk.read(block)?;
    change(data.get_mut(index * ENTRY..)?);
    disk.write(block, &data)?;
    disk.flush()?;
    (disk.read(block)? == data).then_some(())
}

impl<D: Disk> Volume<'_, D> {
    /// First block of every cluster of a file or folder.
    fn chain(&mut self, first: u32) -> Option<Vec<u64>> {
        let mut chain = Chain::new(self.shape, first);
        let mut blocks = Vec::new();
        while let Some(block) = chain.next(self.disk)? {
            if blocks.len() == MAX_CLUSTERS {
                return None;
            }
            blocks.push(block);
        }
        Some(blocks)
    }

    /// The first cluster of the last folder. The outer `None` means that the
    /// disk cannot be read.
    fn enter(&mut self, folders: &[&str]) -> Option<Option<u32>> {
        let mut folder = self.shape.top;
        for name in folders {
            match self.look_up(folder, name)? {
                Some(entry) if entry.attributes & IS_FOLDER != 0 => folder = entry.cluster,
                _ => return Some(None),
            }
        }
        Some(Some(folder))
    }

    fn look_up(&mut self, folder: u32, name: &str) -> Option<Option<Entry>> {
        let short = short_name(name);
        // The checksum of the entry that has this long name.
        let mut named = None;
        for cluster in self.chain(folder)? {
            for block in cluster..cluster + self.shape.blocks_per_cluster {
                let data = self.disk.read(block)?;
                for (index, entry) in data.as_chunks::<ENTRY>().0.iter().enumerate() {
                    if entry[0] == 0 {
                        return Some(None);
                    }
                    let is_named = named.take() == Some(checksum(entry));
                    if entry[11] == IS_LONG_NAME {
                        named = has_long_name(entry, name).then_some(entry[13]);
                        continue;
                    }
                    let is_meant = match &short {
                        Some(short) => entry.starts_with(short),
                        None => is_named && entry[0] != WAS_REMOVED,
                    };
                    if is_meant && entry[11] & IS_VOLUME == 0 {
                        return Some(Some(Entry::read(entry, (block, index))?));
                    }
                }
            }
        }
        Some(None)
    }

    /// Room for entries side by side in one block, so that one write adds them.
    /// Behind the first entry that was never used, there may be only others
    /// like it. A folder where that is different gets nothing new there.
    fn free_place(&mut self, folder: u32, count: usize) -> Option<Option<Room>> {
        let mut unused = None;
        let mut room = None;
        for cluster in self.chain(folder)? {
            for block in cluster..cluster + self.shape.blocks_per_cluster {
                let data = self.disk.read(block)?;
                let mut free = 0;
                for (index, entry) in data.as_chunks::<ENTRY>().0.iter().enumerate() {
                    match (entry[0], unused) {
                        (0, _) if room.is_some() => return Some(room),
                        (0, _) => _ = unused.get_or_insert((block, index)),
                        (_, Some(_)) => return Some(None),
                        (WAS_REMOVED, None) => {}
                        _ => {
                            free = 0;
                            continue;
                        }
                    }
                    free += 1;
                    if free == count {
                        room = Some(Room {
                            place: (block, index + 1 - count),
                            gap: unused.filter(|place| place.0 != block),
                        });
                        if unused.is_none() {
                            return Some(room);
                        }
                    }
                }
            }
        }
        Some(room)
    }

    /// The short name for a file with a long one, such as "KEYS~1.KDB".
    fn unused_short_name(&mut self, folder: u32, name: &str) -> Option<Option<[u8; 11]>> {
        let (stem, ending) = name.split_once('.').unwrap_or((name, ""));
        let part = |text: &str, most| -> String {
            let letters = text.chars().filter(char::is_ascii_alphanumeric);
            letters.take(most).collect::<String>().to_ascii_uppercase()
        };
        for number in 1..=9 {
            let short = format!("{}~{number}.{}", part(stem, 6), part(ending, 3));
            if self.look_up(folder, &short)?.is_none() {
                return Some(short_name(&short));
            }
        }
        Some(None)
    }
}

/// "A.TXT" as folders store it.
pub fn short_name(name: &str) -> Option<[u8; 11]> {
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

/// The short name of an entry as in "A.TXT".
pub fn name_of(entry: &[u8; ENTRY]) -> String {
    let [name, ending] = [&entry[..8], &entry[8..11]].map(String::from_utf8_lossy);
    match ending.trim_end() {
        "" => name.trim_end().into(),
        ending => format!("{}.{ending}", name.trim_end()),
    }
}

/// The same as a person wrote it. Windows gives no long name to one like
/// "song.mp3" and only notes that both parts are in small letters.
pub fn written_name_of(entry: &[u8; ENTRY]) -> String {
    const IS_SMALL: u8 = 0x08;
    const IS_ENDING_SMALL: u8 = 0x10;
    let name = name_of(entry);
    let (stem, ending) = name.split_once('.').unwrap_or((&name, ""));
    let written = |text: &str, sign| {
        if entry[12] & sign == 0 {
            text.into()
        } else {
            text.to_ascii_lowercase()
        }
    };
    let stem = written(stem, IS_SMALL);
    match ending {
        "" => stem,
        ending => format!("{stem}.{}", written(ending, IS_ENDING_SMALL)),
    }
}

/// The part before the entry with this short name. `None` if one part is not
/// enough.
fn long_name(name: &str, short: &[u8]) -> Option<[u8; ENTRY]> {
    if !name.is_ascii() || name.len() > LONGEST_NAME {
        return None;
    }
    let mut letters = name.bytes().map(u16::from).chain([0]);
    let mut entry = [0; ENTRY];
    for range in LETTERS {
        for unit in entry[range].as_chunks_mut::<2>().0 {
            *unit = letters.next().unwrap_or(u16::MAX).to_le_bytes();
        }
    }
    entry[0] = ONLY_PART;
    entry[11] = IS_LONG_NAME;
    entry[13] = checksum(short);
    Some(entry)
}

/// The letters in a part of a long name, as UTF-16.
pub fn units_of(entry: &[u8; ENTRY]) -> impl Iterator<Item = u16> {
    let units = LETTERS
        .iter()
        .flat_map(|range| entry[range.clone()].as_chunks::<2>().0);
    units.map(|unit| u16::from_le_bytes(*unit))
}

/// Whether this part is the whole name.
fn has_long_name(entry: &[u8; ENTRY], name: &str) -> bool {
    let letters = units_of(entry).take_while(|unit| *unit != 0);
    entry[0] == ONLY_PART
        && letters
            .map(|unit| u8::try_from(unit).unwrap_or_default().to_ascii_lowercase())
            .eq(name.bytes().map(|letter| letter.to_ascii_lowercase()))
}

/// Ties a long name to the short one behind it.
pub fn checksum(entry: &[u8]) -> u8 {
    let short = entry[..11].iter();
    short.fold(0, |sum: u8, letter| {
        sum.rotate_right(1).wrapping_add(*letter)
    })
}

pub fn word(data: &[u8], place: usize) -> Option<u16> {
    let bytes = data.get(place..place + 2)?;
    Some(u16::from_le_bytes(bytes.try_into().ok()?))
}

pub fn long(data: &[u8], place: usize) -> Option<u32> {
    let bytes = data.get(place..place + 4)?;
    Some(u32::from_le_bytes(bytes.try_into().ok()?))
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use alloc::{collections::BTreeMap, vec};

    pub const START: u64 = 2048;
    const RESERVED: u64 = 32;
    const TABLE_BLOCKS: u64 = 1040;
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
        /// What was there before the writes since the last flush.
        unsure: Vec<(u64, Option<Vec<u8>>)>,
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
            let old = self.blocks.insert(block, data.into());
            self.unsure.push((block, old));
            Some(())
        }

        fn flush(&mut self) -> Option<()> {
            self.flushes += 1;
            if self.writes_left != Some(0) {
                self.unsure.clear();
            }
            Some(())
        }
    }

    impl Stick {
        /// The power is back. Any of the last writes may be lost.
        pub fn restart(&mut self, mut seed: u32) {
            while let Some((block, old)) = self.unsure.pop() {
                seed = seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
                if seed >> 16 & 1 != 0 {
                    self.blocks.insert(block, old.unwrap_or(vec![0; BLOCK]));
                }
            }
        }

        pub fn put(&mut self, block: u64, place: usize, bytes: &[u8]) {
            let data = self.blocks.entry(block).or_insert(vec![0; BLOCK]);
            data[place..place + bytes.len()].copy_from_slice(bytes);
        }

        pub fn link(&mut self, cluster: u32, next: u32) {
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
            let entries = self.blocks[&block_of(4)].as_chunks::<ENTRY>().0;
            let is_its = |entry: &[u8; ENTRY]| entry[0] == 0 || entry.starts_with(name);
            let place = entries.iter().position(is_its).unwrap();
            self.entry(block_of(4), place, name, 0x20, to);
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

    impl Stick {
        /// A folder with these entries instead of the old ones, in one cluster.
        pub fn add_folder_at(&mut self, cluster: u32, entries: &[[u8; ENTRY]]) {
            let mut data = entries.as_flattened().to_vec();
            data.resize(PER_CLUSTER as usize * BLOCK, 0);
            self.add_content(&[cluster], &data);
        }

        /// The content of a file in these clusters.
        pub fn add_content(&mut self, clusters: &[u32], content: &[u8]) {
            let parts = content.chunks(PER_CLUSTER as usize * BLOCK);
            for (index, (cluster, part)) in clusters.iter().zip(parts).enumerate() {
                self.link(
                    *cluster,
                    clusters.get(index + 1).copied().unwrap_or(u32::MAX),
                );
                for (index, data) in part.chunks(BLOCK).enumerate() {
                    self.put(block_of(*cluster) + index as u64, 0, data);
                }
            }
        }
    }

    /// Another folder in EVOLOS with empty files, by name, cluster and size.
    pub fn add_folder(
        stick: &mut Stick,
        name: &[u8; 11],
        cluster: u32,
        files: &[(&[u8; 11], u32, usize)],
    ) {
        stick.entry(block_of(3), 2, name, IS_FOLDER, (cluster, 0));
        stick.link(cluster, LAST_CLUSTER);
        for (index, (name, first, bytes)) in files.iter().enumerate() {
            stick.entry(
                block_of(cluster),
                index,
                name,
                0x20,
                (*first, *bytes as u32),
            );
            let count = bytes.div_ceil(PER_CLUSTER as usize * BLOCK) as u32;
            for index in *first..first + count - 1 {
                stick.link(index, index + 1);
            }
            stick.link(first + count - 1, LAST_CLUSTER);
        }
    }

    pub const KEYS: &[u8] = &[7; 1500];

    /// The part of a long name that Windows puts before the short one.
    pub fn long_name_of_windows(name: &str, short: &[u8; 11]) -> [u8; ENTRY] {
        let mut units: Vec<u16> = name.encode_utf16().collect();
        if units.len() < 13 {
            units.push(0);
        }
        units.resize(13, 0xFFFF);
        let mut entry = [0; ENTRY];
        entry[0] = 0x41;
        entry[11] = 0x0F;
        let mut sum = 0_u8;
        for letter in short {
            sum = sum.rotate_right(1).wrapping_add(*letter);
        }
        entry[13] = sum;
        let places = (1..11).chain(14..26).chain(28..32);
        for (place, byte) in places.zip(units.iter().flat_map(|unit| unit.to_le_bytes())) {
            entry[place] = byte;
        }
        entry
    }

    /// As Windows writes EVOLOS/keys.kdbx.
    pub fn add_keys(stick: &mut Stick, content: &[u8]) {
        add_long(stick, "keys.kdbx", b"KEYS~1  KDB", content);
    }

    /// As a person copies EVOLOS/ESP32C3.EFW to the stick.
    pub fn add_firmware(stick: &mut Stick, content: &[u8]) {
        add_long(stick, "esp32c3.efw", b"ESP32C3 EFW", content);
    }

    fn add_long(stick: &mut Stick, name: &str, short: &[u8; 11], content: &[u8]) {
        const CLUSTER: u32 = 20_000;
        let long = long_name_of_windows(name, short);
        stick.put(block_of(3), 2 * ENTRY, &long);
        let to = (CLUSTER, content.len() as u32);
        stick.entry(block_of(3), 3, short, 0x20, to);
        for (index, data) in content.chunks(BLOCK).enumerate() {
            stick.put(block_of(CLUSTER) + index as u64, 0, data);
        }
        let count = content.len().div_ceil(PER_CLUSTER as usize * BLOCK) as u32;
        for index in 0..count.max(1) {
            let next = if index + 1 < count {
                CLUSTER + index + 1
            } else {
                LAST_CLUSTER
            };
            stick.link(CLUSTER + index, next);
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
        let blocks = DATA - START + 130_000 * PER_CLUSTER + 1;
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
    fn a_long_name_is_found() {
        let find = |stick: &mut Stick, name| find(stick, START, &["EVOLOS"], name);
        let mut good = stick(3000);
        assert_eq!(find(&mut good, "keys.kdbx"), None);
        add_keys(&mut good, KEYS);
        let place = find(&mut good, "keys.kdbx").unwrap();
        assert_eq!(place.bytes as usize, KEYS.len());
        assert_eq!(find(&mut good, "KEYS.KDBX"), Some(place));
        for name in ["keys.kdb", "keys.kdbx2", "eys.kdbx", "keys.kdbx\0"] {
            assert_eq!(find(&mut good, name), None, "{name}");
        }
        let mut thirteen = stick(3000);
        add_long(&mut thirteen, "Exactly13.txt", b"EXACTL~1TXT", KEYS);
        assert!(find(&mut thirteen, "exactly13.txt").is_some());

        for (index, place, byte) in [
            (2, 0, WAS_REMOVED),
            (2, 0, 0x42),
            (2, 13, 0),
            (2, 2, 1),
            (3, 0, WAS_REMOVED),
            (3, 0, b'X'),
        ] {
            let mut other = good.clone();
            other.put(block_of(3), index * ENTRY + place, &[byte]);
            assert_eq!(find(&mut other, "keys.kdbx"), None, "{index} {place}");
        }
        let mut apart = good.clone();
        apart.entry(block_of(3), 3, b"OTHER   TXT", 0x20, (9, 9));
        apart.entry(block_of(3), 4, b"KEYS~1  KDB", 0x20, (9, 9));
        assert_eq!(find(&mut apart, "keys.kdbx"), None);
    }

    #[test]
    fn a_long_name_is_written_as_windows_does() {
        for (name, short) in [
            ("keys.kdbx", b"KEYS~1  KDB"),
            ("exactly13.txt", b"EXACTL~1TXT"),
            ("twelve_1.txt", b"TWELVE~1TXT"),
        ] {
            let expected = Some(long_name_of_windows(name, short));
            assert_eq!(long_name(name, short), expected);
        }
        assert_eq!(long_name("fourteen12.txt", b"FOURTE~1TXT"), None);
        assert_eq!(long_name("\u{e4}.kdbx", b"A~1     KDB"), None);
    }

    fn add_new(stick: &mut Stick) -> Result<(), &'static str> {
        let shape = Shape::read(stick, START).unwrap();
        shape.add_entry(stick, &["EVOLOS"], "keys.kdbx", (20_000, 700))
    }

    fn look_up(stick: &mut Stick, name: &str) -> Option<Entry> {
        let shape = Shape::read(stick, START).unwrap();
        shape.look_up(stick, &["EVOLOS"], name).unwrap()
    }

    #[test]
    fn a_file_with_a_long_name_is_added_at_once() {
        const NAME: &str = "keys.kdbx";
        const IN_FOLDER: usize = 32;
        let empty = stick(3000);
        for (used, removed) in (2..=IN_FOLDER).flat_map(|used| [(used, 99), (used, 3), (used, 15)])
        {
            let mut stick = empty.clone();
            for index in 2..used {
                let is_removed = index == removed || index == removed + 1;
                let first = if is_removed { WAS_REMOVED } else { b'O' };
                let mut name = *b"OTHER   TXT";
                name[0] = first;
                let block = block_of(3) + index as u64 / 16;
                stick.entry(block, index % 16, &name, 0x20, (9, 9));
            }
            let before = stick.clone();
            let added = add_new(&mut stick);
            if added.is_err() {
                assert_eq!((look_up(&mut stick, NAME), stick.writes), (None, 0));
                assert!(used > IN_FOLDER - 2, "{used} {removed}");
                continue;
            }
            let found = look_up(&mut stick, NAME).unwrap();
            assert_eq!((found.cluster, found.bytes), (20_000, 700));
            let others = |stick: &Stick| {
                let blocks = [block_of(3), block_of(3) + 1].into_iter();
                let blocks = blocks.flat_map(|block| stick.blocks.get(&block).cloned());
                let count = blocks.collect::<Vec<_>>().concat();
                count
                    .as_chunks::<ENTRY>()
                    .0
                    .iter()
                    .filter(|it| it[0] == b'O')
                    .count()
            };
            assert_eq!(others(&stick), others(&before));

            // The power is cut before the last write.
            assert!(stick.writes <= 2, "{used} {removed}");
            let mut half = before;
            half.writes_left = Some(stick.writes - 1);
            assert!(add_new(&mut half).is_err());
            half.writes_left = None;
            assert_eq!(look_up(&mut half, NAME), None, "{used} {removed}");
            assert_eq!(add_new(&mut half), Ok(()));
            assert!(look_up(&mut half, NAME).is_some());
        }
    }

    #[test]
    fn a_short_name_belongs_to_one_file() {
        let mut stick = stick(3000);
        stick.entry(block_of(3), 2, b"KEYS~1  KDB", 0x20, (9, 9));
        assert_eq!(add_new(&mut stick), Ok(()));
        let new = look_up(&mut stick, "keys.kdbx").unwrap();
        assert_eq!(look_up(&mut stick, "KEYS~2.KDB"), Some(new));
        assert_eq!(look_up(&mut stick, "KEYS~1.KDB").unwrap().cluster, 9);
        assert!(add_new(&mut stick).is_err(), "it is there");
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
