use super::*;
use evolos_saved::{AUTOMATE, Layout, Record, SETTINGS, UNIT};
use evolos_storage::{
    clusters, fat,
    fat::{IS_FOLDER, IS_LONG_NAME, IS_VOLUME, LAST_CLUSTER},
    partitions,
};
use std::collections::BTreeMap;
use tree::{Entry, Name};

const RANDOM: Random = Random {
    id: [2; 16],
    disk: [3; 16],
    partition: [4; 16],
    serial: [5; 4],
};
/// 512 MiB.
const BLOCKS: u64 = 1 << 20;

/// A disk in memory. Blocks that nobody wrote are zero.
#[derive(Clone, Default)]
struct Fake {
    blocks: BTreeMap<u64, Vec<u8>>,
    size: u64,
    /// Blocks that are written until the power is cut.
    writes_left: Option<usize>,
    writes: usize,
    /// What was there before the writes since the last flush.
    unsure: Vec<(u64, Vec<u8>)>,
    /// Takes every write to this block and forgets it.
    broken: Option<u64>,
}

impl Fake {
    fn new(size: u64) -> Self {
        Fake {
            size,
            ..Fake::default()
        }
    }

    fn get(&self, block: u64) -> Vec<u8> {
        let data = self.blocks.get(&block).cloned();
        data.unwrap_or_else(|| vec![0; BLOCK])
    }

    fn set(&mut self, block: u64, data: &[u8]) {
        if data.iter().all(|byte| *byte == 0) {
            self.blocks.remove(&block);
        } else {
            self.blocks.insert(block, data.into());
        }
    }

    /// The power is back. Any of the last writes may be lost.
    fn restart(&mut self, mut seed: u32) {
        self.writes_left = None;
        while let Some((block, old)) = self.unsure.pop() {
            seed = seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
            if seed >> 16 & 1 != 0 {
                self.set(block, &old);
            }
        }
    }
}

impl Disk for Fake {
    fn read(&mut self, block: u64) -> Option<Vec<u8>> {
        let works = block < self.size && self.writes_left != Some(0);
        works.then(|| self.get(block))
    }

    fn write(&mut self, block: u64, data: &[u8]) -> Option<()> {
        assert!(block < self.size, "outside of the disk");
        assert_eq!(data.len(), BLOCK);
        if let Some(left) = &mut self.writes_left {
            *left = left.checked_sub(1)?;
        }
        self.writes += 1;
        if self.broken != Some(block) {
            self.unsure.push((block, self.get(block)));
            self.set(block, data);
        }
        Some(())
    }

    fn flush(&mut self) -> Option<()> {
        if self.writes_left == Some(0) {
            return None;
        }
        self.unsure.clear();
        Some(())
    }

    fn read_many(&mut self, block: u64, count: usize) -> Option<Vec<u8>> {
        assert!((1..=MANY).contains(&count), "a disk refuses {count} blocks");
        self.read_each(block, count)
    }

    fn write_many(&mut self, block: u64, data: &[u8]) -> Option<()> {
        let count = data.len() / BLOCK;
        assert!((1..=MANY).contains(&count), "a disk refuses {count} blocks");
        self.write_each(block, data)
    }
}

/// A stick whose files are in pieces.
struct Stick {
    disk: Fake,
    next: u32,
}

const TABLE: u64 = START + 32;
const TABLE_BLOCKS: u64 = 520;
const DATA: u64 = TABLE + 2 * TABLE_BLOCKS;
const PER_CLUSTER: usize = 2;

impl Stick {
    fn put(&mut self, block: u64, place: usize, bytes: &[u8]) {
        let mut data = self.disk.get(block);
        data[place..place + bytes.len()].copy_from_slice(bytes);
        self.disk.set(block, &data);
    }

    fn link(&mut self, cluster: u32, next: u32) {
        let place = cluster as usize * 4;
        let block = TABLE + (place / BLOCK) as u64;
        self.put(block, place % BLOCK, &next.to_le_bytes());
    }

    fn add(&mut self, content: &[u8]) -> u32 {
        let first = self.next;
        let mut parts = content.chunks(PER_CLUSTER * BLOCK).peekable();
        while let Some(part) = parts.next() {
            let cluster = self.next;
            self.next += if cluster.is_multiple_of(100) { 7 } else { 1 };
            let next = parts.peek().map_or(LAST_CLUSTER, |_| self.next);
            self.link(cluster, next);
            let start = DATA + u64::from(cluster - 2) * PER_CLUSTER as u64;
            for (index, data) in part.chunks(BLOCK).enumerate() {
                self.put(start + index as u64, 0, data);
            }
        }
        first
    }

    fn file(&mut self, name: &Name, content: &[u8]) -> Entry {
        let cluster = if content.is_empty() {
            0
        } else {
            self.add(content)
        };
        entry(name, 0x20, cluster, content.len() as u32)
    }

    fn folder(&mut self, name: &Name, entries: &[Entry]) -> Entry {
        let links = [
            entry(b".          ", IS_FOLDER, 9, 0),
            entry(b"..         ", IS_FOLDER, 9, 0),
        ];
        let content = [&links, entries].concat().concat();
        let cluster = self.add(&content);
        entry(name, IS_FOLDER, cluster, 0)
    }
}

fn entry(name: &Name, kind: u8, cluster: u32, bytes: u32) -> Entry {
    let mut entry = [0; 32];
    entry[..11].copy_from_slice(name);
    entry[11] = kind;
    entry[20..22].copy_from_slice(&((cluster >> 16) as u16).to_le_bytes());
    entry[26..28].copy_from_slice(&(cluster as u16).to_le_bytes());
    entry[28..].copy_from_slice(&bytes.to_le_bytes());
    entry
}

fn bytes(count: usize, seed: u8) -> Vec<u8> {
    let bytes = (0..count).map(|index| (index * 7 + index / 251) as u8 ^ seed);
    bytes.collect()
}

fn settings(id: u8) -> Vec<u8> {
    let record = Record {
        id: [id; 16],
        counter: 3,
        content: b"keyboard.layout german\n".into(),
    };
    let mut data = record.write(SETTINGS.most).unwrap();
    data.resize(SETTINGS.bytes(), 0);
    data
}

/// Both halves are full, and the second one is newer.
fn full(layout: Layout, id: u8) -> Vec<u8> {
    let half = |counter: u64| {
        let record = Record {
            id: [id; 16],
            counter,
            content: vec![counter as u8; layout.most],
        };
        let mut data = record.write(layout.most).unwrap();
        data.resize(layout.half, 0);
        data
    };
    [half(8), half(9)].concat()
}

fn stick_with(model: usize) -> Fake {
    let mut stick = Stick {
        disk: Fake::new(BLOCKS),
        next: 3,
    };
    stick.put(START, 11, &(BLOCK as u16).to_le_bytes());
    stick.put(START, 13, &[PER_CLUSTER as u8]);
    stick.put(START, 14, &32_u16.to_le_bytes());
    stick.put(START, 16, &[2]);
    let blocks = DATA - START + 66_000 * PER_CLUSTER as u64;
    stick.put(START, 32, &(blocks as u32).to_le_bytes());
    stick.put(START, 36, &(TABLE_BLOCKS as u32).to_le_bytes());
    stick.put(START, 510, &[0x55, 0xAA]);

    let boot = stick.file(b"BOOTX64 EFI", &bytes(3000, 1));
    let boot = stick.folder(b"BOOT       ", &[boot]);
    let efi = stick.folder(b"EFI        ", &[boot]);
    let saved = [
        stick.file(b"SETTINGSDAT", &settings(1)),
        stick.file(b"HARDWARETXT", &bytes(32 << 10, 2)),
        stick.file(b"AUTOMATEDAT", &full(AUTOMATE, 1)),
        stick.file(b"UNIT    DAT", &full(UNIT, 1)),
    ];
    let versions = [
        stick.file(b"A       EVO", &bytes(200_000, 6)),
        stick.file(b"B       EVO", &bytes(200_000, 7)),
        stick.file(b"CHOICE  DAT", &bytes(8192, 8)),
    ];
    let long = entry(b"\x41k\0e\0y\0s\0.\0", IS_LONG_NAME, 0, 0);
    let evolos = [
        stick.file(b"CHAT    ELF", &bytes(300_000, 3)),
        entry(b"\xE5LD     ELF", 0x20, 7, 7),
        stick.file(b"EMPTY   TXT", &[]),
        long,
        stick.file(b"KEYS~1  KDB", &bytes(1500, 4)),
        stick.file(b"MODEL   GGU", &bytes(model, 5)),
        stick.folder(b"SAVED      ", &saved),
        stick.folder(b"SYSTEM     ", &versions),
    ];
    let evolos = stick.folder(b"EVOLOS     ", &evolos);
    let photo = stick.file(b"PHOTO   JPG", b"private");
    let private = stick.folder(b"PRIVATE    ", &[photo]);
    let label = entry(b"EVOLOS     ", IS_VOLUME, 0, 0);
    let top = stick.add(&[label, private, photo, efi, evolos].concat());
    stick.put(START, 44, &top.to_le_bytes());
    stick.disk
}

fn stick() -> Fake {
    stick_with(500_000)
}

/// Every file with its path.
fn contents(disk: &mut Fake) -> Option<Vec<(Vec<Name>, Vec<u8>)>> {
    fn walk(
        disk: &mut Fake,
        shape: Shape,
        nodes: &[Node],
        path: &mut Vec<Name>,
        found: &mut Vec<(Vec<Name>, Vec<u8>)>,
    ) -> Option<()> {
        for node in nodes {
            path.push(node.name());
            match &node.content {
                Content::Folder(nodes) => walk(disk, shape, nodes, path, found)?,
                Content::File { cluster, bytes } => {
                    let mut read = Reader::new(shape, *cluster, *bytes);
                    let mut data = Vec::new();
                    while let Some(part) = read.next(disk).ok()? {
                        data.extend(part);
                    }
                    found.push((path.clone(), data));
                }
            }
            path.pop();
        }
        Some(())
    }
    let shape = Shape::read(disk, START)?;
    let nodes = tree::read(disk, &shape)?;
    let mut found = Vec::new();
    walk(disk, shape, &nodes, &mut Vec::new(), &mut found)?;
    Some(found)
}

fn expected() -> Vec<(Vec<Name>, Vec<u8>)> {
    let mut files = contents(&mut stick()).unwrap();
    for (name, content) in [
        (b"SETTINGSDAT", settings(2)),
        (b"AUTOMATEDAT", full(AUTOMATE, 2)),
        (b"UNIT    DAT", full(UNIT, 2)),
    ] {
        let file = files.iter_mut().find(|(path, _)| path.last() == Some(name));
        file.unwrap().1 = content;
    }
    files
}

fn run(from: &mut Fake, to: &mut Fake) -> Result<(), InstallProblem> {
    let blocks = to.size;
    install(from, START, to, blocks, RANDOM, |_| {})
}

/// Anything that a firmware could take for a disk to start from.
fn could_start(disk: &Fake) -> bool {
    let is_header = |block| partitions::gpt_header(&disk.get(block), block).is_some();
    disk.get(0)[510..] == [0x55, 0xAA] || is_header(1) || is_header(disk.size - 1)
}

/// A disk with old content everywhere that counts.
fn used_disk(size: u64) -> Fake {
    let mut disk = Fake::new(size);
    for block in (0..20_000).chain(size - 100..size) {
        disk.set(block, &[0xA5; BLOCK]);
    }
    disk
}

#[test]
fn everything_arrives_and_nothing_private() {
    let mut from = stick();
    let before = from.blocks.clone();
    let mut to = used_disk(BLOCKS);
    let mut heard = Vec::new();
    let tell = |percent| heard.push(percent);
    install(&mut from, START, &mut to, BLOCKS, RANDOM, tell).unwrap();
    assert!(from.blocks == before && from.writes == 0);
    assert!(heard.is_sorted() && heard.first() == Some(&0) && heard.last() == Some(&99));

    let files = contents(&mut to).unwrap();
    assert_eq!(files.len(), 12);
    assert!(files == expected());
    let choice = [b"EVOLOS     ", b"SYSTEM     ", b"CHOICE  DAT"];
    let choice = files.iter().find(|(path, _)| path.iter().eq(choice));
    assert_eq!(choice.unwrap().1, bytes(8192, 8), "another version starts");
    let shape = Shape::read(&mut to, START).unwrap();
    let top = tree::read(&mut to, &shape).unwrap();
    let Content::Folder(evolos) = &top[1].content else {
        panic!("not a folder");
    };
    assert_eq!(evolos[2].entries.len(), 2, "the long name is lost");
}

#[test]
fn others_understand_the_disk() {
    let mut to = used_disk(BLOCKS);
    run(&mut stick(), &mut to).unwrap();
    let layout = partitions::read(&mut to, BLOCKS).unwrap();
    assert!(matches!(layout.table, partitions::Table::Gpt([1, last]) if last == BLOCKS - 1));
    let [partition] = &layout.partitions[..] else {
        panic!("not one partition");
    };
    assert!(partition.kind == partitions::Kind::Efi);
    assert_eq!(partition.start, START);
    let copy = partitions::gpt_header(&to.get(BLOCKS - 1), BLOCKS - 1);
    assert_eq!(copy.map(|(entries, ..)| entries), Some(BLOCKS - 33));

    let shape = Shape::read(&mut to, START).unwrap();
    let verdict = clusters::check(&mut to, START, &shape, partition.blocks);
    assert_eq!(verdict, Some(Ok(())));
    let place = fat::find(&mut to, START, &["EVOLOS", "SAVED"], "SETTINGS.DAT").unwrap();
    assert_eq!(place.bytes as usize, SETTINGS.bytes());
    assert!(fat::find(&mut to, START, &["EFI", "BOOT"], "BOOTX64.EFI").is_some());

    let count = |block: u64| u32::from_le_bytes(to.get(block)[488..492].try_into().unwrap());
    let used = (0..TABLE_BLOCKS * 8).flat_map(|block| {
        let data = to.get(shape.table + block);
        let entries = data.as_chunks().0.iter().map(|it| u32::from_le_bytes(*it));
        entries.collect::<Vec<_>>()
    });
    let used = used.take(shape.clusters as usize + 2);
    let free = used.filter(|entry| *entry == 0).count();
    assert_eq!(count(START + 1), free as u32);
    let second = shape.table + shape.table_blocks;
    let same = |block| to.get(shape.table + block) == to.get(second + block);
    assert!((0..shape.table_blocks).all(same));
}

#[test]
fn a_power_cut_never_leaves_half_a_system() {
    let mut whole = used_disk(BLOCKS);
    run(&mut stick(), &mut whole).unwrap();
    let writes = whole.writes;
    let expected = expected();
    let mut complete = 0;
    let cuts = (0..writes).step_by(writes / 30).chain(writes - 40..writes);
    for cut in cuts {
        let mut to = used_disk(BLOCKS);
        to.writes_left = Some(cut);
        let result = run(&mut stick(), &mut to);
        assert_eq!(result, Err(InstallProblem::Disk), "{cut}");
        to.restart(cut as u32);
        if could_start(&to) {
            complete += 1;
            assert!(
                contents(&mut to).is_some_and(|files| files == expected),
                "{cut}"
            );
        }
        if cut % 10 == 0 {
            run(&mut stick(), &mut to).unwrap();
            assert!(
                contents(&mut to).is_some_and(|files| files == expected),
                "{cut}"
            );
        }
    }
    assert!(complete > 0);
}

/// Two clusters are one step there, so only one of both ends with a full step.
#[test]
fn it_does_not_matter_where_the_last_step_ends() {
    for model in [32 << 10, 64 << 10] {
        let mut to = Fake::new((40 << 30) / BLOCK as u64);
        run(&mut stick_with(model), &mut to).unwrap();
        assert!(could_start(&to), "{model}");
    }
}

#[test]
fn a_disk_that_is_too_small_stays_as_it_is() {
    let smallest = (0..BLOCKS).find(|blocks| Volume::new(*blocks).is_some());
    let smallest = smallest.unwrap();
    for size in [0, 1, 33, 2048, 100_000, smallest - 1] {
        let mut to = Fake::new(size);
        assert_eq!(run(&mut stick(), &mut to), Err(InstallProblem::TooSmall));
        assert_eq!(to.writes, 0);
    }
    run(&mut stick(), &mut Fake::new(smallest)).unwrap();
}

#[test]
fn a_model_that_does_not_fit_changes_nothing() {
    let volume = Volume::new(BLOCKS).unwrap();
    let room = volume.clusters as usize * volume.cluster_bytes();
    let mut from = stick();
    // The size in the folder is enough for the decision.
    let entry = b"MODEL   GGU";
    let place = from.blocks.iter_mut().find_map(|(_, data)| {
        let mut entries = data.chunks_mut(32);
        entries.find(|it| it.starts_with(entry))
    });
    place.unwrap()[28..32].copy_from_slice(&(room as u32).to_le_bytes());
    let mut to = Fake::new(BLOCKS);
    assert_eq!(run(&mut from, &mut to), Err(InstallProblem::TooSmall));
    assert_eq!(to.writes, 0);
}

#[test]
fn a_broken_source_never_makes_a_disk_that_starts() {
    let good = stick();
    let used: Vec<u64> = good.blocks.keys().copied().collect();
    let heads = used.iter().filter(|block| **block < DATA);
    for block in heads.copied().chain([DATA]) {
        let mut from = good.clone();
        from.set(block, &[0xFF; BLOCK]);
        let mut to = used_disk(BLOCKS);
        if run(&mut from, &mut to).is_err() {
            assert!(!could_start(&to), "{block}");
        }
    }
    let mut from = good;
    from.size = START + 100;
    let mut to = Fake::new(BLOCKS);
    assert_eq!(run(&mut from, &mut to), Err(InstallProblem::Source));
    assert_eq!(to.writes, 0);
}

#[test]
fn a_disk_that_forgets_is_noticed() {
    let used = {
        let mut to = Fake::new(BLOCKS);
        run(&mut stick(), &mut to).unwrap();
        to
    };
    let blocks: Vec<u64> = used.blocks.keys().copied().collect();
    let first_and_last = [0, 1, 2, BLOCKS - 33, BLOCKS - 1];
    let some = blocks.iter().copied().step_by(blocks.len() / 40);
    for block in some.chain(first_and_last) {
        let mut to = Fake::new(BLOCKS);
        to.broken = Some(block);
        assert_eq!(
            run(&mut stick(), &mut to),
            Err(InstallProblem::Disk),
            "{block}"
        );
    }
}

#[test]
fn volumes_of_all_sizes_are_sound() {
    let sizes = (0..64).map(|step| 600_000 + step * 12_345_678);
    for blocks in sizes.chain([4_000_000_000, 1 << 40]) {
        let volume = Volume::new(blocks).unwrap();
        let end = START + u64::from(volume.blocks);
        assert!(end <= blocks - COPY_BLOCKS && volume.blocks <= 125_000_000);
        let data = volume.used_blocks(0);
        assert!((START + data).is_multiple_of(START));
        assert!(volume.used_blocks(volume.clusters) <= volume.blocks.into());
        assert!(volume.table_blocks * 128 >= volume.clusters + 2);
        assert!((32..=65_535).contains(&volume.reserved));
        assert!((65_525..0x0FFF_FFF5).contains(&volume.clusters));
    }
}
