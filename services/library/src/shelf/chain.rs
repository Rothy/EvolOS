//! The library with the real fetcher and the real storage, between a server and
//! a stick that both exist only here.

use super::*;
use crate::list::tests::{entry, list};
use alloc::{format, sync::Arc, vec};
use evolos_fetcher::{Fetcher, Input as ToFetcher, Output as FromFetcher};
use evolos_protocol::{BLOCK, BlockEvent, ConnectionEvent, InternetRequest, SavedFiles};
use evolos_saved::{CHOICE, Record, SETTINGS, chosen, model_name};
use evolos_storage::{
    Disks, Storage,
    fat::{self, Disk},
};
use rustls::{
    RootCertStore, ServerConfig, ServerConnection,
    pki_types::{CertificateDer, PrivateKeyDer, pem::PemObject},
};
use serde_json::json;
use std::io::{Read, Write};

const ROOT: &[u8] = include_bytes!("../../../../tests/certificates/root.pem");
const CERTIFICATE: &[u8] = include_bytes!("../../../../tests/certificates/server.pem");
const KEY: &[u8] = include_bytes!("../../../../tests/certificates/server.key");
/// In January 2027, when the certificates are valid.
const DATE: u64 = 1_800_000_000;
const MODEL: &str = "small";

const ID: [u8; 16] = *b"0123456789abcdef";
const START: u64 = 2048;
const RESERVED: u64 = 32;
const CLUSTERS: u32 = 66_000;
const TABLE_BLOCKS: u64 = (CLUSTERS as u64 + 2).div_ceil(128);
const DATA: u64 = START + RESERVED + 2 * TABLE_BLOCKS;
const BLOCKS: u64 = DATA + CLUSTERS as u64;

#[derive(Default)]
struct Stick {
    blocks: BTreeMap<u64, Vec<u8>>,
    /// Forgets what is written to this block.
    broken: Option<u64>,
}

impl Stick {
    fn put(&mut self, block: u64, place: usize, bytes: &[u8]) {
        let data = self.blocks.entry(block).or_insert(vec![0; BLOCK]);
        data[place..place + bytes.len()].copy_from_slice(bytes);
    }

    fn link(&mut self, cluster: u32, next: u32) {
        for table in [START + RESERVED, START + RESERVED + TABLE_BLOCKS] {
            let place = cluster as usize % 128 * 4;
            self.put(table + u64::from(cluster / 128), place, &next.to_le_bytes());
        }
    }

    fn add(&mut self, folder: u32, name: &[u8; 11], bytes: u32, first: u32) {
        let mut entry = [0; 32];
        entry[..11].copy_from_slice(name);
        entry[11] = if bytes == 0 { 0x10 } else { 0x20 };
        entry[26..28].copy_from_slice(&(first as u16).to_le_bytes());
        entry[28..].copy_from_slice(&bytes.to_le_bytes());
        self.put(block_of(folder), 0, &entry);
        let last = first + bytes.div_ceil(BLOCK as u32).max(1) - 1;
        for cluster in first..last {
            self.link(cluster, cluster + 1);
        }
        self.link(last, u32::MAX);
    }

    /// A partition as in the FAT32 specification, with one block per cluster.
    fn new() -> Stick {
        let mut stick = Stick::default();
        let blocks = ((BLOCKS - START) as u32).to_le_bytes();
        let end = [0x55, 0xAA];
        stick.put(0, 450, &[0x0C]);
        stick.put(0, 454, &(START as u32).to_le_bytes());
        stick.put(0, 458, &blocks);
        stick.put(0, 510, &end);
        stick.put(START, 11, &[0, 2, 1, RESERVED as u8, 0, 2]);
        stick.put(START, 21, &[0xF8]);
        stick.put(START, 32, &blocks);
        stick.put(START, 36, &(TABLE_BLOCKS as u32).to_le_bytes());
        stick.put(START, 44, &[2]);
        stick.put(START, 48, &[1]);
        stick.put(START, 510, &end);
        stick.put(START + 1, 0, b"RRaA");
        stick.put(START + 1, 484, b"rrAa");
        stick.put(START + 1, 488, &[0xFF; 8]);
        stick.put(START + 1, 510, &end);
        stick.link(0, 0x0FFF_FFF8);
        stick.link(1, u32::MAX);
        stick.link(2, u32::MAX);
        stick.add(2, b"EVOLOS     ", 0, 3);
        stick.add(3, b"SAVED      ", 0, 4);
        stick.add(4, b"SETTINGSDAT", SETTINGS.bytes() as u32, 10);
        let record = Record {
            id: ID,
            counter: 1,
            content: vec![],
        };
        stick
            .blocks
            .insert(block_of(10), record.write(SETTINGS.most).unwrap());
        stick
    }

    /// What the next start finds, with its content.
    fn chosen(&mut self) -> Option<(String, Vec<u8>)> {
        let halves = [0, SETTINGS.bytes() / 2 / BLOCK].map(|index| {
            let place = fat::find(&mut &mut *self, START, &["EVOLOS", "SAVED"], "SETTINGS.DAT");
            let first = place.unwrap().block(index).unwrap();
            let blocks: Vec<u8> = (first..first + 40)
                .flat_map(|block| Disk::read(&mut &mut *self, block).unwrap())
                .collect();
            Record::read(&blocks, SETTINGS.most)
        });
        let newest = halves.into_iter().flatten().max_by_key(|half| half.counter);
        let (id, file) = chosen(&newest.unwrap().content)?;
        let file = file.expect("a choice without a file");
        let name = model_name(file.slot);
        let place = fat::find(&mut &mut *self, START, &["EVOLOS", "SAVED"], &name)?;
        assert_eq!(place.bytes, file.bytes);
        let blocks = 0..(file.bytes as usize).div_ceil(BLOCK);
        let mut content: Vec<u8> = blocks
            .flat_map(|index| Disk::read(&mut &mut *self, place.block(index).unwrap()).unwrap())
            .collect();
        content.truncate(file.bytes as usize);
        Some((id, content))
    }
}

fn block_of(cluster: u32) -> u64 {
    DATA + u64::from(cluster) - 2
}

impl Disk for &mut Stick {
    fn read(&mut self, block: u64) -> Option<Vec<u8>> {
        Some(self.blocks.get(&block).cloned().unwrap_or(vec![0; BLOCK]))
    }

    fn write(&mut self, block: u64, data: &[u8]) -> Option<()> {
        if self.broken != Some(block) {
            self.blocks.insert(block, data.into());
        }
        Some(())
    }

    fn flush(&mut self) -> Option<()> {
        Some(())
    }
}

impl Disks for Stick {
    type Disk<'a> = &'a mut Stick;

    fn disk(&mut self, _: u32, _: u64) -> &mut Stick {
        self
    }
}

/// Everything that is lost when the PC restarts.
struct Pc {
    library: Library,
    fetcher: Fetcher,
    storage: Storage,
    to_library: VecDeque<Input>,
    to_fetcher: VecDeque<ToFetcher>,
    to_storage: VecDeque<ModelFilesRequest>,
    connection: Option<(u32, ServerConnection)>,
    chat: Vec<LibraryEvent>,
    now: Duration,
}

struct World {
    pc: Pc,
    stick: Stick,
    list: Vec<u8>,
    model: Vec<u8>,
    /// After so many bytes of the model the connection breaks, each time.
    breaks_after: usize,
    requests: Vec<String>,
}

fn list_with(model: &[u8]) -> Vec<u8> {
    let mut small = entry(MODEL, model.len() as u64);
    let hash = Sha256::digest(model);
    let hash: String = hash.iter().map(|byte| format!("{byte:02x}")).collect();
    small["sha256"] = json!(hash);
    list(&[small])
}

fn roots() -> RootCertStore {
    let mut roots = RootCertStore::empty();
    let root = CertificateDer::from_pem_slice(ROOT).unwrap();
    roots.add(root).unwrap();
    roots
}

fn server() -> ServerConnection {
    let provider = Arc::new(rustls_rustcrypto::provider());
    let settings = ServerConfig::builder_with_provider(provider)
        .with_safe_default_protocol_versions()
        .unwrap()
        .with_no_client_auth()
        .with_single_cert(
            vec![CertificateDer::from_pem_slice(CERTIFICATE).unwrap()],
            PrivateKeyDer::from_pem_slice(KEY).unwrap(),
        )
        .unwrap();
    let mut server = ServerConnection::new(Arc::new(settings)).unwrap();
    server.set_buffer_limit(None);
    server
}

impl Pc {
    fn start() -> Pc {
        let mut storage = Storage::default();
        storage.running_model(RunningModel {
            id: Some(String::new()),
            problem: None,
            has_included: true,
        });
        storage.files(Some(SavedFiles {
            id: ID,
            start: START,
            partition: None,
        }));
        storage.disk(BlockEvent::Disk {
            disk: 1,
            blocks: BLOCKS,
            name: "stick".into(),
            read_only: false,
            inside: None,
        });
        let connected = [
            Input::ChatConnected,
            Input::FetcherConnected,
            Input::StorageConnected,
        ];
        Pc {
            library: Library::default(),
            fetcher: Fetcher::new(roots(), true, 1),
            storage,
            to_library: connected.into(),
            to_fetcher: [ToFetcher::Date(DATE), ToFetcher::NetworkConnected].into(),
            to_storage: VecDeque::new(),
            connection: None,
            chat: vec![],
            now: Duration::from_secs(5),
        }
    }
}

impl World {
    fn new(model: Vec<u8>) -> World {
        let mut world = World {
            pc: Pc::start(),
            stick: Stick::new(),
            list: list_with(&model),
            model,
            breaks_after: usize::MAX,
            requests: vec![],
        };
        world.ask(LibraryRequest::Refresh);
        world
    }

    fn restart(&mut self) {
        self.pc = Pc::start();
        self.ask(LibraryRequest::Refresh);
    }

    fn ask(&mut self, request: LibraryRequest) {
        self.pc.to_library.push_back(Input::Chat(request));
        while self.step() {}
    }

    fn state(&self) -> ModelState {
        let mut states = self.pc.chat.iter().filter_map(|event| match event {
            LibraryEvent::State { id, state } if id == MODEL => Some(*state),
            LibraryEvent::Offer(offer) if offer.id == MODEL => Some(offer.state),
            _ => None,
        });
        states.next_back().expect("nobody offers it")
    }

    /// Lets every cell do a little. Returns whether there was something to do.
    fn step(&mut self) -> bool {
        let pc = &mut self.pc;
        pc.storage.work(&mut self.stick, pc.now);
        let mut has_worked = false;
        if pc.storage.takes_model_requests()
            && let Some(request) = pc.to_storage.pop_front()
        {
            pc.storage.model_request(request, &mut self.stick);
            has_worked = true;
        }
        has_worked |= pc
            .storage
            .model_deadline(true)
            .is_some_and(|due| due <= pc.now);
        pc.storage.work_on_models(&mut self.stick, pc.now, true);
        let events = pc.storage.take_model_events();
        pc.to_library.extend(events.into_iter().map(Input::Storage));

        if let Some(input) = pc.to_fetcher.pop_front() {
            has_worked = true;
            for output in pc.fetcher.handle(input, pc.now) {
                match output {
                    FromFetcher::Program(event) => {
                        self.pc.to_library.push_back(Input::Fetcher(event));
                    }
                    FromFetcher::Network(request) => self.serve(request),
                }
            }
        }
        let pc = &mut self.pc;
        let mut input = pc.to_library.pop_front();
        if input.is_none()
            && !has_worked
            && let Some(due) = pc.library.deadline()
        {
            pc.now = pc.now.max(due);
            input = Some(Input::Nothing);
        }
        let Some(input) = input else {
            return has_worked;
        };
        for output in pc.library.handle(input, pc.now) {
            match output {
                Output::Chat(event) => pc.chat.push(event),
                Output::Storage(request) => pc.to_storage.push_back(request),
                Output::Fetcher(request) => {
                    let request = as_github(request);
                    pc.to_fetcher.push_back(ToFetcher::Program(request));
                }
            }
        }
        true
    }

    fn serve(&mut self, request: InternetRequest) {
        let events = match request {
            InternetRequest::Open { id, .. } => {
                self.pc.connection = Some((id, server()));
                vec![ConnectionEvent::Opened { id }]
            }
            InternetRequest::Close { id } => {
                self.pc.connection.take_if(|(open, _)| *open == id);
                vec![]
            }
            InternetRequest::Send { id, data } => self.answer(id, &data),
        };
        let events = events.into_iter().map(ToFetcher::Network);
        self.pc.to_fetcher.extend(events);
    }

    fn answer(&mut self, id: u32, mut data: &[u8]) -> Vec<ConnectionEvent> {
        let connection = self.pc.connection.as_mut();
        let Some((_, server)) = connection.filter(|(open, _)| *open == id) else {
            return vec![];
        };
        while !data.is_empty() {
            server.read_tls(&mut data).unwrap();
            server.process_new_packets().unwrap();
        }
        let mut request = [0; 1024];
        let mut is_over = false;
        if let Ok(size @ 1..) = server.reader().read(&mut request) {
            let request = str::from_utf8(&request[..size]).unwrap();
            self.requests.push(request.into());
            let is_list =
                request.starts_with("GET /Rothy/EvolOS/main/services/library/models.json ");
            let (file, most) = match is_list {
                true => (&self.list, usize::MAX),
                false => (&self.model, self.breaks_after),
            };
            let start = request.split("Range: bytes=").nth(1);
            let start = start.map(|rest| rest.split('-').next().unwrap().parse().unwrap());
            let rest = &file[start.unwrap_or(0)..];
            let mut head = match start {
                None => "HTTP/1.1 200 OK\r\n".into(),
                Some(start) => format!(
                    "HTTP/1.1 206 Partial Content\r\nContent-Range: bytes {start}-{}/{}\r\n",
                    file.len() - 1,
                    file.len()
                ),
            };
            head += &format!("Content-Length: {}\r\n\r\n", rest.len());
            server.writer().write_all(head.as_bytes()).unwrap();
            let part = &rest[..rest.len().min(most)];
            server.writer().write_all(part).unwrap();
            is_over = true;
        }
        let mut sent = vec![];
        while server.wants_write() {
            server.write_tls(&mut sent).unwrap();
        }
        let mut events: Vec<_> = sent
            .chunks(MAX_TEXT)
            .map(|part| ConnectionEvent::Data {
                id,
                data: part.into(),
            })
            .collect();
        if is_over {
            events.push(ConnectionEvent::Closed { id });
        }
        events
    }
}

/// The certificate for tests names no other server.
fn as_github(mut request: FetchRequest) -> FetchRequest {
    if let FetchRequest::Get { address, .. } | FetchRequest::GetRest { address, .. } = &mut request
    {
        let path = address.strip_prefix("https://").unwrap();
        let (_, path) = path.split_once('/').unwrap();
        *address = format!("https://github.com/{path}");
    }
    request
}

fn content(bytes: usize) -> Vec<u8> {
    (0..bytes)
        .map(|index| (index * 7 + index / 251) as u8)
        .collect()
}

fn load() -> LibraryRequest {
    LibraryRequest::Get { id: MODEL.into() }
}

fn choose() -> LibraryRequest {
    LibraryRequest::Use { id: MODEL.into() }
}

#[test]
fn a_model_from_the_internet_runs_at_the_next_start() {
    let model = content(1_300_001);
    let mut world = World::new(model.clone());
    assert_eq!(world.state(), ModelState::Offered);
    world.ask(load());
    assert_eq!(world.state(), ModelState::OnStick);
    assert_eq!(world.stick.chosen(), None, "nobody chose it");
    world.ask(choose());
    assert_eq!(world.state(), ModelState::Next);
    assert!(world.stick.chosen() == Some((MODEL.into(), model)));

    world.restart();
    assert_eq!(world.state(), ModelState::Next);
    world.ask(LibraryRequest::Remove { id: MODEL.into() });
    assert_eq!(world.state(), ModelState::Offered);
    assert_eq!(world.stick.chosen(), None);
    let names = |world: &World| world.stick.blocks[&block_of(4)][32];
    assert_eq!(names(&world), 0xE5, "the file is gone as well");
}

#[test]
fn a_connection_that_breaks_costs_only_the_rest() {
    let model = content(2_000_000);
    let mut world = World::new(model.clone());
    world.breaks_after = 800_000;
    world.requests.clear();
    world.ask(load());
    assert_eq!(world.state(), ModelState::OnStick, "{:?}", world.requests);
    world.ask(choose());
    assert!(world.stick.chosen() == Some((MODEL.into(), model)));
    assert_eq!(world.requests.len(), 3);
    assert!(world.requests[2].contains("Range: bytes=1"));
}

#[test]
fn a_newer_file_replaces_the_old_one() {
    let mut world = World::new(content(100_000));
    world.ask(load());
    world.ask(choose());
    world.model = content(120_000);
    world.list = list_with(&world.model);
    world.ask(LibraryRequest::Refresh);
    assert_eq!(world.state(), ModelState::Next, "the old one still works");
    let id = String::from("qwen3-1.7b");
    world.ask(LibraryRequest::Use { id });
    assert_eq!(world.state(), ModelState::Outdated { bytes: 100_000 });
    world.ask(load());
    assert_eq!(world.state(), ModelState::OnStick);
    world.ask(choose());
    assert!(world.stick.chosen() == Some((MODEL.into(), content(120_000))));
}

#[test]
fn a_wrong_file_never_counts() {
    let mut world = World::new(content(100_000));
    world.model[99_999] ^= 1;
    world.ask(load());
    assert_eq!(world.state(), ModelState::Failed(LibraryProblem::WrongFile));
    world.ask(choose());
    assert_eq!(world.stick.chosen(), None);
    world.model[99_999] ^= 1;
    world.ask(load());
    assert_eq!(world.state(), ModelState::OnStick);
}

#[test]
fn a_block_that_the_stick_loses_is_noticed() {
    let mut world = World::new(content(100_000));
    world.stick.broken = Some(block_of(10 + SETTINGS.bytes() as u32 / BLOCK as u32 + 50));
    world.ask(load());
    assert_eq!(world.state(), ModelState::Failed(LibraryProblem::Stick));
    world.ask(choose());
    assert_eq!(world.stick.chosen(), None);
}

#[test]
fn a_restart_in_between_leaves_nothing() {
    for steps in [1, 10, 200, 400, 600, 900, 1200] {
        let mut world = World::new(content(300_000));
        let free = world.pc.chat.iter().rev().find_map(room);
        world.pc.to_library.push_back(Input::Chat(load()));
        for _ in 0..steps {
            world.step();
        }
        let was_kept =
            world.pc.to_library.iter().any(is_kept) || world.state() == ModelState::OnStick;
        world.restart();
        if !was_kept {
            assert_eq!(world.state(), ModelState::Offered, "{steps}");
            assert_eq!(world.pc.chat.iter().rev().find_map(room), free);
        }
        world.ask(load());
        assert_eq!(world.state(), ModelState::OnStick);
    }
}

fn room(event: &LibraryEvent) -> Option<u64> {
    match event {
        LibraryEvent::Room(room) => Some(*room),
        _ => None,
    }
}

fn is_kept(input: &Input) -> bool {
    matches!(input, Input::Storage(ModelFilesEvent::Kept))
}

#[test]
fn nobody_else_can_choose_a_model() {
    use evolos_protocol::SettingsRequest;
    let mut world = World::new(content(1000));
    let request = SettingsRequest::Set {
        name: CHOICE.into(),
        value: MODEL.into(),
    };
    world.pc.storage.request(request, world.pc.now);
    world.pc.now += Duration::from_secs(60);
    while world.step() {}
    assert_eq!(world.stick.chosen(), None);
}
