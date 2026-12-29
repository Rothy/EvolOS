use super::*;
use crate::{
    Disks, Storage,
    fat::{
        CLUSTER_BITS, LAST_CLUSTER,
        tests::{START, Stick},
    },
};
use alloc::{collections::BTreeSet, vec};
use core::mem;
use evolos_protocol::{BlockEvent, SavedFiles, SettingsEvent, SettingsRequest, StartProblem};
use evolos_saved::{Id, Record, SETTINGS};

const ID: Id = *b"0123456789abcdef";
pub const FILES: SavedFiles = SavedFiles {
    id: ID,
    start: START,
    partition: None,
};
const CLUSTERS: u32 = 66_000;
const RESERVED: u64 = 32;
const TABLE_BLOCKS: u64 = (CLUSTERS as u64 + 2).div_ceil(128);
const DATA: u64 = START + RESERVED + 2 * TABLE_BLOCKS;
pub const BLOCKS: u64 = DATA + CLUSTERS as u64;
const ENTRY: usize = 32;
const LONG: Duration = Duration::from_secs(3600);

pub struct One(pub Stick);

impl Disks for One {
    type Disk<'a> = &'a mut Stick;

    fn disk(&mut self, _: u32, _: u64) -> &mut Stick {
        &mut self.0
    }
}

pub fn put(stick: &mut Stick, block: u64, place: usize, bytes: &[u8]) {
    let data = stick.blocks.entry(block).or_insert(vec![0; BLOCK]);
    data[place..place + bytes.len()].copy_from_slice(bytes);
}

fn get(stick: &Stick, block: u64) -> Vec<u8> {
    stick.blocks.get(&block).cloned().unwrap_or(vec![0; BLOCK])
}

pub fn link(stick: &mut Stick, cluster: u32, next: u32) {
    for table in [0, TABLE_BLOCKS] {
        let block = START + RESERVED + table + u64::from(cluster / 128);
        put(
            stick,
            block,
            cluster as usize % 128 * 4,
            &next.to_le_bytes(),
        );
    }
}

/// One copy of the table.
fn table(stick: &Stick, copy: u64) -> Vec<u32> {
    let start = START + RESERVED + copy * TABLE_BLOCKS;
    let mut entries = vec![];
    for block in start..start + TABLE_BLOCKS {
        let data = get(stick, block);
        let block = data.as_chunks().0.iter();
        entries.extend(block.map(|entry| u32::from_le_bytes(*entry) & CLUSTER_BITS));
    }
    entries.truncate(CLUSTERS as usize + 2);
    entries
}

pub fn block_of(cluster: u32) -> u64 {
    DATA + u64::from(cluster) - 2
}

/// Puts a file or a folder into these clusters.
pub fn add(stick: &mut Stick, folder: u32, index: usize, name: &[u8; 11], bytes: u32, at: &[u32]) {
    let mut entry = [0; ENTRY];
    entry[..11].copy_from_slice(name);
    entry[11] = if bytes == 0 { 0x10 } else { 0x20 };
    entry[20..22].copy_from_slice(&((at[0] >> 16) as u16).to_le_bytes());
    entry[26..28].copy_from_slice(&(at[0] as u16).to_le_bytes());
    entry[28..].copy_from_slice(&bytes.to_le_bytes());
    put(stick, block_of(folder), index * ENTRY, &entry);
    for (index, cluster) in at.iter().enumerate() {
        link(stick, *cluster, *at.get(index + 1).unwrap_or(&u32::MAX));
    }
}

/// One FAT32 partition with the files of EvolOS and a large one of the user,
/// which leaves only these clusters free.
pub fn volume(free: impl Fn(u32) -> bool) -> Stick {
    let mut stick = Stick::default();
    let mut partition = [0; 16];
    partition[4] = 0x0C;
    partition[8..12].copy_from_slice(&(START as u32).to_le_bytes());
    partition[12..].copy_from_slice(&((BLOCKS - START) as u32).to_le_bytes());
    put(&mut stick, 0, 446, &partition);
    put(&mut stick, 0, 510, &[0x55, 0xAA]);
    for (place, bytes) in [
        (11, &[0, 2, 1, RESERVED as u8, 0, 2][..]),
        (21, &[0xF8]),
        (32, &((BLOCKS - START) as u32).to_le_bytes()),
        (36, &(TABLE_BLOCKS as u32).to_le_bytes()),
        (44, &2_u32.to_le_bytes()),
        (48, &[1]),
        (510, &[0x55, 0xAA]),
    ] {
        put(&mut stick, START, place, bytes);
    }
    for (place, value) in [
        (0, 0x4161_5252),
        (484, 0x6141_7272),
        (488, 60_000),
        (492, 77),
        (508, 0xAA55_0000_u32),
    ] {
        put(&mut stick, START + 1, place, &value.to_le_bytes());
    }
    link(&mut stick, 0, 0x0FFF_FFF8);
    link(&mut stick, 1, u32::MAX);
    link(&mut stick, 2, u32::MAX);
    add(&mut stick, 2, 0, b"EVOLOS     ", 0, &[3]);
    add(&mut stick, 3, 0, b"SAVED      ", 0, &[4]);
    let settings: Vec<u32> = (10..10 + SETTINGS.bytes() as u32 / BLOCK as u32).collect();
    let bytes = SETTINGS.bytes() as u32;
    add(&mut stick, 4, 0, b"SETTINGSDAT", bytes, &settings);
    let record = Record {
        id: ID,
        counter: 1,
        content: vec![],
    };
    stick
        .blocks
        .insert(block_of(10), record.write(SETTINGS.most).unwrap());

    let rest = (5..10).chain(3000..CLUSTERS + 2);
    let used: Vec<u32> = rest.filter(|cluster| !free(*cluster)).collect();
    let gap: Vec<u32> = (10 + settings.len() as u32..3000).collect();
    let used: Vec<u32> = gap.into_iter().chain(used).collect();
    let bytes = used.len() as u32 * BLOCK as u32;
    add(&mut stick, 2, 1, b"PRIVATE BIN", bytes, &used);
    for cluster in used.iter().step_by(1000) {
        put(&mut stick, block_of(*cluster), 0, &cluster.to_le_bytes());
    }
    stick.writes = 0;
    stick
}

/// Free clusters in pieces, in several parts of the table.
pub fn in_pieces(cluster: u32) -> bool {
    let pieces = [
        (5, 7),
        (8, 9),
        (3100, 3130),
        (16_380, 16_390),
        (40_000, 40_020),
    ];
    let mut pieces = pieces.iter();
    pieces.any(|(start, end)| (*start..*end).contains(&cluster))
        || (50_000..50_400).contains(&cluster) && cluster.is_multiple_of(3)
}
const FREE: u32 = 2 + 1 + 30 + 10 + 20 + 133;

pub fn in_one_piece(cluster: u32) -> bool {
    cluster >= 5000
}

#[derive(Debug, PartialEq, Eq)]
pub struct File {
    pub name: String,
    pub content: Vec<u8>,
}

/// Follows all files and folders and checks that every used cluster belongs to
/// exactly one of them.
fn read_all(stick: &Stick) -> Vec<File> {
    let entries = table(stick, 0);
    assert_eq!(entries, table(stick, 1));
    let mut used = vec![false; entries.len()];
    used[..2].fill(true);
    let mut files = vec![];
    let mut folders = vec![(2, String::new())];
    let mut follow = |first: u32| {
        let (mut chain, mut cluster) = (vec![], first);
        while cluster < LAST_CLUSTER {
            assert!((2..CLUSTERS + 2).contains(&cluster), "{first}: {cluster}");
            let is_used = mem::replace(&mut used[cluster as usize], true);
            assert!(!is_used, "{cluster} is used twice");
            chain.push(cluster);
            cluster = entries[cluster as usize];
        }
        chain
    };
    while let Some((first, path)) = folders.pop() {
        for cluster in follow(first) {
            for entry in get(stick, block_of(cluster)).as_chunks::<ENTRY>().0 {
                if entry[0] == 0 || entry[0] == 0xE5 || entry[11] == 0x0F {
                    continue;
                }
                let name = format!("{path}/{}", String::from_utf8_lossy(&entry[..11]));
                let word = |place| u16::from_le_bytes([entry[place], entry[place + 1]]);
                let first = u32::from(word(20)) << 16 | u32::from(word(26));
                if entry[11] & 0x10 != 0 {
                    folders.push((first, name));
                    continue;
                }
                let bytes = u32::from_le_bytes(entry[28..].try_into().unwrap()) as usize;
                let chain = follow(first);
                assert_eq!(chain.len(), bytes.div_ceil(BLOCK), "{name}");
                let mut content = Vec::with_capacity(chain.len() * BLOCK);
                for cluster in chain {
                    match stick.blocks.get(&block_of(cluster)) {
                        Some(data) => content.extend_from_slice(data),
                        None => content.resize(content.len() + BLOCK, 0),
                    }
                }
                content.truncate(bytes);
                files.push(File { name, content });
            }
        }
    }
    let taken = entries.iter().map(|entry| *entry != 0);
    assert!(taken.eq(used), "some are lost");
    files.sort_by(|one, other| one.name.cmp(&other.name));
    files
}

/// Everything but the files of EvolOS.
pub fn others(stick: &Stick) -> Vec<File> {
    let mut files = read_all(stick);
    files.retain(|file| !file.name.starts_with("/EVOLOS     /SAVED"));
    files
}

fn models(stick: &Stick) -> Vec<Vec<u8>> {
    let files = read_all(stick).into_iter();
    let files = files.filter(|file| file.name.contains("/MODEL"));
    files.map(|file| file.content).collect()
}

pub struct Pc {
    pub storage: Storage,
    pub disks: One,
    pub time: Duration,
    heard: Vec<ModelFilesEvent>,
}

impl Pc {
    pub fn new(stick: Stick) -> Pc {
        let mut pc = Pc {
            storage: Storage::default(),
            disks: One(stick),
            time: Duration::ZERO,
            heard: vec![],
        };
        pc.storage.library_connected();
        pc.storage.files(Some(FILES));
        pc.plug();
        pc.settle();
        pc
    }

    pub fn plug(&mut self) {
        self.storage.disk(BlockEvent::Disk {
            disk: 1,
            blocks: BLOCKS,
            name: "stick".into(),
            read_only: false,
            inside: None,
        });
        self.storage.work(&mut self.disks, self.time);
    }

    /// Until there is nothing left to do.
    pub fn settle(&mut self) {
        for _ in 0..10_000 {
            let steps = [
                self.storage.model_deadline(true),
                self.storage.unsaved_since.map(|_| self.time + LONG),
            ];
            let Some(due) = steps.into_iter().flatten().min() else {
                return self.hear();
            };
            self.time = self.time.max(due);
            self.storage.work(&mut self.disks, self.time);
            self.storage
                .work_on_models(&mut self.disks, self.time, true);
        }
        panic!("it never ends");
    }

    /// Returns whether new keys are on the disk.
    pub fn settle_keys(&mut self) -> bool {
        self.settle_wishes();
        let events = self.storage.take_events().into_iter();
        let answers = events.filter_map(|event| match event {
            SettingsEvent::KeysCopied(are_copied) => Some(are_copied),
            _ => None,
        });
        let answers: Vec<_> = answers.collect();
        assert_eq!(answers.len(), 1);
        answers[0]
    }

    pub fn settle_wishes(&mut self) {
        for _ in 0..2 {
            self.settle();
            self.storage
                .work_on_models(&mut self.disks, self.time, true);
        }
    }

    /// A model that the library does not finish.
    pub fn begin_model(&mut self, id: &str, bytes: u32) {
        self.ask(create(id, bytes));
    }

    fn hear(&mut self) {
        self.heard.extend(self.storage.take_model_events());
    }

    fn ask(&mut self, request: ModelFilesRequest) {
        assert!(self.storage.takes_model_requests());
        self.storage.model_request(request, &mut self.disks);
        self.settle();
    }

    /// Returns whether it was kept.
    pub fn load(&mut self, id: &str, content: &[u8]) -> bool {
        self.heard.clear();
        self.ask(create(id, content.len() as u32));
        for part in content.chunks(MAX_TEXT) {
            self.ask(ModelFilesRequest::Write(part.into()));
        }
        self.ask(ModelFilesRequest::ReadBack);
        let data = self.heard.iter().filter_map(|event| match event {
            ModelFilesEvent::Data(data) => Some(data.clone()),
            _ => None,
        });
        if data.flatten().ne(content.iter().copied()) {
            self.ask(ModelFilesRequest::Drop);
            return false;
        }
        self.ask(ModelFilesRequest::Keep);
        self.heard.contains(&ModelFilesEvent::Kept)
    }

    fn remove(&mut self, id: &str) {
        self.ask(ModelFilesRequest::Remove { id: id.into() });
    }

    pub fn choose(&mut self, id: &str) {
        self.ask(ModelFilesRequest::Use { id: id.into() });
    }

    fn files(&self) -> Vec<(String, u32)> {
        let files = self.storage.models.files.iter().flatten();
        files.map(|file| (file.id.clone(), file.bytes)).collect()
    }

    pub fn room(&self) -> u64 {
        self.storage.models.room.unwrap()
    }

    pub fn stick(&mut self) -> &mut Stick {
        &mut self.disks.0
    }
}

fn create(id: &str, bytes: u32) -> ModelFilesRequest {
    ModelFilesRequest::Create {
        id: id.into(),
        bytes,
        memory_mib: 2048,
    }
}

fn failed(id: &str, no_room: bool) -> ModelFilesEvent {
    ModelFilesEvent::Failed {
        id: id.into(),
        no_room,
    }
}

pub fn content(bytes: usize, seed: u8) -> Vec<u8> {
    let numbers = 0..bytes;
    numbers
        .map(|index| (index * 7 + index / 251) as u8 ^ seed)
        .collect()
}

#[test]
fn a_model_is_kept_until_it_is_removed() {
    for free in [in_pieces, in_one_piece] {
        let before = volume(free);
        let mut pc = Pc::new(before.clone());
        let room = pc.room();
        assert_eq!(pc.stick().writes, 0, "looking changes nothing");
        let (one, other) = (content(60_001, 1), content(512, 2));
        assert!(pc.load("one", &one));
        assert!(pc.load("other", &other));
        let files = [("one".into(), 60_001), ("other".into(), 512)];
        assert_eq!(pc.files(), files);
        assert_eq!(pc.room(), room - 119 * 512);
        assert_eq!(others(pc.stick()), others(&before));
        assert_eq!(models(pc.stick()), [one, other.clone()]);

        let mut pc = Pc::new(pc.disks.0);
        assert_eq!(pc.files(), files);
        pc.remove("one");
        assert_eq!(pc.files(), files[1..]);
        assert_eq!(models(pc.stick()), [other]);
        pc.remove("other");
        assert_eq!((pc.files().len(), pc.room()), (0, room));
        assert_eq!(others(pc.stick()), others(&before));
    }
}

#[test]
fn a_power_cut_at_any_moment_harms_no_file() {
    let before = volume(in_pieces);
    let kept = others(&before);
    let (one, other) = (content(20_000, 1), content(9000, 2));
    let life = |stick| {
        let mut pc = Pc::new(stick);
        pc.load("one", &one);
        pc.choose("one");
        pc.load("other", &other);
        pc.remove("one");
        pc.disks.0
    };
    let check = |round: usize| {
        let (cut, is_lossy) = (round / 2, round % 2 == 1);
        let mut stick = before.clone();
        stick.writes_left = Some(cut);
        let mut stick = life(stick);
        // The power also goes while EvolOS puts things in order.
        for again in [cut % 7, cut % 23, usize::MAX] {
            if is_lossy {
                stick.restart(cut as u32);
            }
            stick.writes_left = Some(again);
            stick = Pc::new(stick).disks.0;
        }
        assert_eq!(others(&stick), kept, "after {cut}");
        let mut pc = Pc::new(stick);
        assert!(!pc.storage.own.contains_key(NOTE));
        let found = models(pc.stick());
        assert!(found.iter().all(|it| *it == one || *it == other));
        let bytes: Vec<_> = pc.files().iter().map(|(_, bytes)| *bytes).collect();
        let on_stick: Vec<_> = found.iter().map(|it| it.len() as u32).collect();
        assert_eq!(bytes, on_stick, "after {cut}");
        assert!(pc.load("next", &content(9000, 3)), "after {cut}");
        bytes
    };
    let writes = life(before.clone()).writes;
    let seen: BTreeSet<_> = std::thread::scope(|scope| {
        let part = |first| {
            (first..2 * writes + 2)
                .step_by(8)
                .map(check)
                .collect::<Vec<_>>()
        };
        let parts: Vec<_> = (0..8)
            .map(|first| scope.spawn(move || part(first)))
            .collect();
        let parts = parts.into_iter();
        parts.flat_map(|part| part.join().unwrap()).collect()
    });
    assert_eq!(seen.len(), 4, "every state: {seen:?}");
}

#[test]
fn a_full_stick_takes_nothing() {
    let mut pc = Pc::new(volume(in_pieces));
    assert_eq!(pc.room(), u64::from(FREE) * 512);
    let writes = pc.stick().writes;
    pc.ask(create("a", FREE * 512 + 1));
    assert_eq!(pc.heard.pop(), Some(failed("a", true)));
    assert_eq!(pc.stick().writes, writes);
    let all = content(FREE as usize * 512, 1);
    assert!(pc.load("a", &all));
    assert_eq!(pc.room(), 0);
    pc.ask(create("b", 1));
    assert_eq!(pc.heard.pop(), Some(failed("b", true)));
    pc.remove("a");
    for number in 0..MAX_MODELS {
        assert!(pc.load(&format!("m{number}"), &[number]));
    }
    pc.ask(create("b", 1));
    assert_eq!(
        pc.heard.pop(),
        Some(failed("b", true)),
        "every name is used"
    );
    read_all(pc.stick());
}

#[test]
fn a_stick_that_fails_loses_only_the_new_model() {
    let one = content(20_000, 1);
    let mut pc = Pc::new(volume(in_pieces));
    assert!(pc.load("one", &one));
    let start = pc.disks.0;
    for fault in 0..200 {
        let mut stick = start.clone();
        stick.writes_left = Some(fault);
        let mut pc = Pc::new(stick);
        let is_kept = pc.load("two", &content(5000, 2));
        assert!(
            is_kept || pc.heard.contains(&failed("two", false)),
            "{fault}"
        );
        // The stick works again, but the storage has given up by now.
        pc.stick().writes_left = None;
        pc.storage.disk(BlockEvent::Gone { disk: 1 });
        pc.settle();
        pc.storage.work_on_models(&mut pc.disks, pc.time, true);
        pc.hear();
        assert_eq!((pc.files().len(), pc.room()), (0, 0));
        pc.plug();
        pc.settle();
        assert_eq!(pc.files().len(), models(pc.stick()).len());
        assert_eq!(models(pc.stick())[0], one);
        assert!(pc.room() > 0);
        if is_kept {
            return;
        }
        assert!(pc.load("two", &content(5000, 2)));
    }
    panic!("it never works");
}

#[test]
fn a_fault_that_passes_is_forgotten() {
    let mut pc = Pc::new(volume(in_pieces));
    let whole = pc.disks.0.clone();
    for reads in 0..1100 {
        let mut pc = Pc {
            storage: Storage::default(),
            disks: One(whole.clone()),
            time: Duration::ZERO,
            heard: vec![],
        };
        pc.storage.files(Some(FILES));
        pc.plug();
        pc.stick().fails_after = Some(reads);
        pc.storage.work_on_models(&mut pc.disks, pc.time, true);
        pc.stick().fails_after = None;
        pc.settle();
        assert_eq!(pc.room(), u64::from(FREE) * 512, "{reads}");
    }
    pc.stick().fails_after = Some(0);
    pc.ask(create("a", 1));
    assert_eq!(pc.heard.last(), Some(&failed("a", false)));
}

#[test]
fn an_unusual_stick_is_never_changed() {
    let good = volume(in_one_piece);
    let table = START + RESERVED;
    for (block, place, bytes) in [
        (START, 16, &[1][..]),
        (START, 16, &[3]),
        (START, 21, &[0xF0]),
        (START, 32, &(BLOCKS as u32).to_le_bytes()),
        (START, 40, &[0x80]),
        (START, 42, &[1]),
        (START, 48, &[0]),
        (START, 48, &[RESERVED as u8]),
        (START + 1, 0, &[0]),
        (START + 1, 484, &[0]),
        (START + 1, 510, &[0]),
        // An error, and a volume in use.
        (table, 4, &0xF7FF_FFFF_u32.to_le_bytes()),
        (table, 4, &0xFBFF_FFFF_u32.to_le_bytes()),
        (table, 0, &[0xF0]),
        (table + 3, 0, &[9]),
        (table + TABLE_BLOCKS + 3, 0, &[9]),
        (0, 454, &[1]),
        (0, 458, &[0; 4]),
        (0, 510, &[0]),
    ] {
        let mut stick = good.clone();
        put(&mut stick, block, place, bytes);
        let mut pc = Pc::new(stick);
        if pc.storage.open.is_none() {
            continue;
        }
        assert_eq!(pc.room(), 0, "{block} {place}");
        pc.ask(create("a", 1));
        assert_eq!(pc.heard.last(), Some(&failed("a", false)));
        pc.choose("");
        assert_eq!(pc.heard.last(), Some(&ModelFilesEvent::Chosen("".into())));
        assert_eq!(pc.stick().writes, 0, "{block} {place}");
    }
}

#[test]
fn files_of_others_are_never_removed() {
    let mut pc = Pc::new(volume(in_one_piece));
    pc.ask(create("a", 3000));
    let mut stick = pc.disks.0;
    let first = 5000;
    assert_eq!(table(&stick, 0)[first], 5001);

    // Another system gives the clusters to a file that looks the same.
    add(
        &mut stick,
        2,
        2,
        b"NEW     BIN",
        3000,
        &[5000, 5001, 5002, 5003, 5004, 5005],
    );
    put(&mut stick, START + 1, 488, &50_000_u32.to_le_bytes());
    let mut pc = Pc::new(stick.clone());
    assert!(pc.storage.own.is_empty());
    assert_eq!(others(pc.stick()).len(), 2);

    // Or to a shorter one.
    put(&mut stick, START + 1, 488, &[0xFF; 4]);
    add(&mut stick, 2, 2, b"NEW     BIN", 1000, &[5000, 5001]);
    for cluster in 5002..5006 {
        link(&mut stick, cluster, 0);
    }
    let mut pc = Pc::new(stick);
    assert_eq!(others(pc.stick()).len(), 2);
    assert!(pc.load("b", &content(9000, 1)));
    assert_eq!(others(pc.stick()).len(), 2);

    // A file with the name of a model, but not made by EvolOS.
    let mut stick = volume(in_one_piece);
    add(&mut stick, 4, 1, b"MODEL1  GGU", 1000, &[6000, 6001]);
    let mut pc = Pc::new(stick);
    assert_eq!(pc.files(), []);
    assert!(pc.load("a", &[1; 10]));
    pc.remove("a");
    assert_eq!(models(pc.stick()).len(), 1);
}

#[test]
fn a_cluster_that_is_not_free_is_never_taken() {
    let mut pc = Pc::new(volume(in_one_piece));
    link(pc.stick(), 5003, 9);
    let writes = pc.stick().writes;
    pc.ask(create("a", 3000));
    assert!(pc.heard.contains(&failed("a", false)));
    assert_eq!(table(pc.stick(), 0)[5000..5005], [0, 0, 0, 9, 0]);
    assert!(pc.stick().writes < writes + 30);
}

#[test]
fn a_model_that_was_changed_elsewhere_is_no_model() {
    let mut pc = Pc::new(volume(in_one_piece));
    assert!(pc.load("a", &content(3000, 1)));
    pc.choose("a");
    let good = pc.disks.0;
    let mut stick = good.clone();
    put(&mut stick, block_of(4), ENTRY + 28, &[1]);
    let mut pc = Pc::new(stick);
    assert_eq!(pc.files(), []);
    assert!(pc.storage.own.is_empty(), "nor is it chosen");
    pc.remove("a");
    assert_eq!(pc.heard.last(), Some(&failed("a", false)));

    // The same size, but backwards on the stick.
    let mut stick = good;
    add(
        &mut stick,
        4,
        1,
        b"MODEL1  GGU",
        3000,
        &[5005, 5004, 5003, 5002, 5001, 5000],
    );
    let mut pc = Pc::new(stick);
    assert_eq!(pc.files().len(), 1);
    pc.remove("a");
    assert_eq!(pc.heard.last(), Some(&failed("a", false)));
    assert_eq!(models(pc.stick()).len(), 1);
}

#[test]
fn the_choice_is_saved_and_no_program_can_set_it() {
    let mut pc = Pc::new(volume(in_one_piece));
    assert!(pc.load("a", &content(3000, 1)));
    pc.choose("other");
    assert_eq!(pc.heard.last(), Some(&failed("other", false)));
    pc.choose("a");
    for name in [CHOICE, NOTE, "storage.file.1", "storage.x"] {
        for value in ["", "1 2 3"] {
            let (name, value) = (name.into(), value.into());
            let request = SettingsRequest::Set { name, value };
            pc.storage.request(request, pc.time);
        }
    }
    pc.settle();
    let own = pc.storage.own.clone();
    let mut pc = Pc::new(pc.disks.0);
    assert_eq!((pc.storage.own.len(), &pc.storage.own), (2, &own));
    pc.storage.user_connected();
    let events = pc.storage.take_events();
    let told = |event: &_| matches!(event, evolos_protocol::SettingsEvent::Value { .. });
    assert!(!events.iter().any(told), "{events:?}");

    pc.storage.running_model(RunningModel {
        id: Some("a".into()),
        problem: Some(("b".into(), StartProblem::Memory)),
        has_included: true,
    });
    pc.remove("a");
    assert_eq!(pc.heard.last(), Some(&failed("a", false)), "it runs");
    let chosen = ModelFilesEvent::Chosen("a".into());
    pc.storage.library_connected();
    pc.hear();
    assert!(pc.heard.contains(&chosen));

    pc.storage.running_model(RunningModel::default());
    pc.remove("a");
    assert_eq!(pc.storage.own.len(), 0);
    assert!(pc.heard.contains(&ModelFilesEvent::Chosen("".into())));
}

#[test]
fn all_settings_fit_together() {
    let mut pc = Pc::new(volume(in_one_piece));
    for number in 0..100 {
        let request = SettingsRequest::Set {
            name: format!("{number:032}"),
            value: "x".repeat(200),
        };
        pc.storage.request(request, pc.time);
    }
    for slot in 1..=MAX_MODELS {
        let file = ModelFile {
            slot,
            id: "x".repeat(32),
            bytes: u32::MAX,
            memory_mib: u32::MAX,
        };
        let (name, value) = file.setting();
        pc.storage.own.insert(name, value);
    }
    let note = Note {
        slot: u8::MAX,
        first: u32::MAX,
        count: u32::MAX,
        sum: u32::MAX,
    };
    assert_eq!(Note::read(&note.write()), Some(note));
    pc.storage.own.insert(NOTE.into(), note.write());
    pc.storage.own.insert(OLD_KEYS.into(), note.write());
    pc.storage.own.insert(CHOICE.into(), "x".repeat(32));
    let content = write(&pc.storage.settings, &pc.storage.own);
    assert!(content.len() <= SETTINGS.most);
    assert_eq!(crate::read(&content), pc.storage.settings);
    assert_eq!(crate::read_own(&content), pc.storage.own);
}

#[test]
fn requests_in_any_order_do_no_harm() {
    let before = volume(in_pieces);
    let mut pc = Pc::new(before.clone());
    let mut seed = 1_u32;
    let mut random = |below: u32| {
        seed = seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
        (seed >> 8) % below
    };
    let ids = ["a", "b", "c", "", "A", "a b"];
    for _ in 0..3000 {
        let id = ids[random(6) as usize];
        let bytes = [0, 1, 512, 800, 5000, 80_000, u32::MAX][random(7) as usize];
        match random(12) {
            0..2 => pc.ask(create(id, bytes)),
            2..5 => pc.ask(ModelFilesRequest::Write(vec![1; random(801) as usize])),
            5 => pc.ask(ModelFilesRequest::ReadBack),
            6 => pc.ask(ModelFilesRequest::Keep),
            7 => pc.ask(ModelFilesRequest::Drop),
            8 => pc.choose(id),
            9 => pc.remove(id),
            10 => _ = pc.load(id, &content(bytes.min(20_000) as usize, 5)),
            _ => {
                pc.storage.library_connected();
                pc.settle();
            }
        }
    }
    pc.ask(ModelFilesRequest::Drop);
    assert_eq!(others(pc.stick()), others(&before));
    assert_eq!(pc.files().len(), models(pc.stick()).len());
}

#[test]
fn without_a_stick_every_wish_is_answered() {
    let mut pc = Pc {
        storage: Storage::default(),
        disks: One(Stick::default()),
        time: Duration::ZERO,
        heard: vec![],
    };
    pc.storage.files(Some(FILES));
    pc.storage.work(&mut pc.disks, pc.time);
    assert!(!pc.storage.takes_model_requests(), "the stick may come");
    pc.time = LONG;
    pc.storage.work(&mut pc.disks, pc.time);
    pc.ask(create("a", 1));
    pc.choose("a");
    pc.remove("a");
    pc.ask(ModelFilesRequest::Write(vec![1]));
    pc.ask(ModelFilesRequest::Drop);
    let failed = || failed("a", false);
    let expected = [failed(), failed(), failed(), ModelFilesEvent::Dropped];
    assert_eq!(pc.heard, expected);
}
