//! Works on a picture of a stick like the storage cell, for
//! `tests/fat32/files_test.py`.
//!
//! `pictures settings FILE` makes the file for the settings.
//! `pictures use PICTURE SEED WRITES` makes and removes models at random, with
//! seed 0 none, until the power is cut. Prints what is on the stick.

use std::{
    env,
    fs::{self, File},
    io::{Read, Seek, SeekFrom, Write},
    time::Duration,
};

use evolos_protocol::{
    BLOCK, BlockEvent, MAX_TEXT, ModelFilesEvent, ModelFilesRequest, SavedFiles, StickModel,
};
use evolos_saved::{Record, SETTINGS};
use evolos_storage::{Disks, Storage, fat::Disk};

const ID: [u8; 16] = *b"0123456789abcdef";
const START: u64 = 2048;

struct Picture {
    file: File,
    writes_left: u32,
}

impl Disk for &mut Picture {
    fn read(&mut self, block: u64) -> Option<Vec<u8>> {
        self.read_many(block, 1)
    }

    fn write(&mut self, block: u64, data: &[u8]) -> Option<()> {
        self.writes_left = self.writes_left.checked_sub(1)?;
        self.file.seek(SeekFrom::Start(block * 512)).ok()?;
        self.file.write_all(data).ok()
    }

    fn flush(&mut self) -> Option<()> {
        Some(())
    }

    fn read_many(&mut self, block: u64, count: usize) -> Option<Vec<u8>> {
        let mut data = vec![0; count * BLOCK];
        self.file.seek(SeekFrom::Start(block * 512)).ok()?;
        self.file.read_exact(&mut data).ok()?;
        Some(data)
    }
}

impl Disks for Picture {
    type Disk<'a> = &'a mut Picture;

    fn disk(&mut self, _: u32, _: u64) -> &mut Picture {
        self
    }
}

struct Pc {
    storage: Storage,
    picture: Picture,
    now: Duration,
    files: Vec<StickModel>,
    room: u64,
}

impl Pc {
    /// Returns what the library hears until there is nothing left to do.
    fn settle(&mut self) -> Vec<ModelFilesEvent> {
        while let Some(due) = self.storage.model_deadline(true) {
            self.now = self.now.max(due);
            self.storage
                .work_on_models(&mut self.picture, self.now, true);
        }
        let events = self.storage.take_model_events();
        for event in &events {
            match event {
                ModelFilesEvent::Files(files) => self.files = files.clone(),
                ModelFilesEvent::Room(room) => self.room = *room,
                _ => {}
            }
        }
        events
    }

    fn ask(&mut self, request: ModelFilesRequest) -> Vec<ModelFilesEvent> {
        self.storage.model_request(request, &mut self.picture);
        self.settle()
    }

    fn load(&mut self, seed: u32, bytes: u32) {
        let id = format!("m{seed}-{bytes}");
        let content: Vec<u8> = (0..bytes)
            .map(|index| (index * 7 + index / 251 + seed) as u8)
            .collect();
        self.ask(ModelFilesRequest::Create {
            id,
            bytes,
            memory_mib: 1,
        });
        for part in content.chunks(MAX_TEXT) {
            self.ask(ModelFilesRequest::Write(part.into()));
        }
        self.ask(ModelFilesRequest::ReadBack);
        self.ask(ModelFilesRequest::Keep);
    }
}

fn main() {
    let arguments: Vec<_> = env::args().skip(1).collect();
    let arguments: Vec<_> = arguments.iter().map(String::as_str).collect();
    match arguments[..] {
        ["settings", path] => {
            let record = Record {
                id: ID,
                counter: 1,
                content: vec![],
            };
            let mut data = record.write(SETTINGS.most).unwrap();
            data.resize(SETTINGS.bytes(), 0);
            fs::write(path, data).unwrap();
        }
        ["use", path, seed, writes] => play(path, seed.parse().unwrap(), writes.parse().unwrap()),
        _ => panic!("see the first lines of this file"),
    }
}

fn play(path: &str, seed: u32, writes_left: u32) {
    let file = File::options().read(true).write(true).open(path).unwrap();
    let blocks = file.metadata().unwrap().len() / BLOCK as u64;
    let mut pc = Pc {
        storage: Storage::default(),
        picture: Picture { file, writes_left },
        now: Duration::ZERO,
        files: vec![],
        room: 0,
    };
    pc.storage.files(Some(SavedFiles {
        id: ID,
        start: START,
        partition: None,
    }));
    pc.storage.disk(BlockEvent::Disk {
        disk: 1,
        blocks,
        name: "picture".into(),
        read_only: false,
        inside: None,
    });
    pc.storage.work(&mut pc.picture, pc.now);
    pc.settle();
    let mut state = seed;
    let mut random = |below: u32| {
        state = state.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
        (state >> 8) % below
    };
    for round in 0..if seed == 0 { 0 } else { 12 } {
        let place = random(8) as usize;
        if let Some(StickModel { id, .. }) = pc.files.get(place).cloned() {
            pc.ask(ModelFilesRequest::Remove { id });
        }
        let most = [1, 5000, 400_000, 5_000_000][random(4) as usize];
        pc.load(seed * 100 + round, 1 + random(most));
    }
    for StickModel { id, bytes, .. } in &pc.files {
        println!("{id} {bytes}");
    }
    println!("room {}", pc.room);
    for note in pc.storage.take_notes() {
        eprintln!("{note}");
    }
}
