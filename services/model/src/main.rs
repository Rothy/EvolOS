//! Runs the language model.
#![no_std]
#![no_main]

extern crate alloc;

use alloc::{boxed::Box, string::String};
use core::{fmt::Debug, time::Duration};
use evolos_cell::{
    Handle, Registers,
    api::Error,
    log, now, sleep, spawn_thread,
    sync::{futex_wait, futex_wake},
    wait,
};
use evolos_model::{
    engine::{DAMAGED, LanguageModel, reason},
    session::Session,
};
use evolos_protocol::{
    FromManager, Link, MANAGER, ModelEvent, ModelFileEvent, ModelFileRequest, ModelRequest, ROUND,
    Service, StartProblem, ToManager, VERSION,
};
use nr_model::format::Model;
use nr_tensor::parallel::{POOL, Sleep};

evolos_cell::main!(main, heap: 16 << 20);

/// Tokens of a conversation, and whether there is room to understand more orders. The first
/// that fits into memory wins.
const WAYS: [(usize, bool); 4] = [(4096, true), (4096, false), (2048, false), (1024, false)];

/// Stays free, so that other cells can still start again.
const SPARE: u64 = 128 << 20;

/// If the stick says nothing for this long, the model counts as unreadable.
const PATIENCE: Duration = Duration::from_secs(60);

/// How much of the loading is over when the file is in the memory.
const READ: usize = 60;

/// More threads would only wait for the memory of the PC.
const MAX_THREADS: u32 = 8;

static SLEEP: Sleep = Sleep {
    wait: |value, expected| {
        let _ = futex_wait(value, expected, None);
    },
    wake: |value| futex_wake(value, u32::MAX),
};

struct File {
    /// Nothing if it still has to come from the stick.
    memory: Option<Handle>,
    cores: u32,
}

struct Refusal {
    /// Lets the manager start the model that came with EvolOS instead.
    problem: Option<StartProblem>,
    reason: String,
}

struct Server {
    manager: Link<ToManager, FromManager>,
    /// Whoever asks, on behalf of the chat.
    chat: Option<Link<ModelEvent, ModelRequest>>,
    storage: Option<Link<ModelFileRequest, ModelFileEvent>>,
    /// It knows nothing of what was asked before.
    storage_is_new: bool,
    file: Option<Result<File, String>>,
}

fn main() {
    let mut server = Server {
        manager: Link::new(Handle::given(MANAGER)),
        chat: None,
        storage: None,
        storage_is_new: false,
        file: None,
    };
    let file = loop {
        server.serve_manager();
        match server.file.take() {
            Some(file) => break file,
            None => server.sleep(),
        }
    };
    let file = file.map_err(|reason| Refusal {
        problem: None,
        reason,
    });
    match file.and_then(|file| load(&mut server, &file)) {
        Ok(model) => talk(&mut server, Session::new(model, now)),
        Err(Refusal { problem, reason }) => {
            log!("{reason}");
            if let Some(problem) = problem {
                let _ = server.manager.send(&ToManager::ModelFailed(problem));
            }
            refuse(&mut server, reason)
        }
    }
}

fn load(server: &mut Server, file: &File) -> Result<LanguageModel<'static>, Refusal> {
    server.tell(&ModelEvent::Loading(0));
    let (blob, read) = match &file.memory {
        // SAFETY: Boot modules never change.
        Some(memory) => (unsafe { memory.map_constant() }.map_err(damaged)?, 0),
        None => (fetch(server)?, READ),
    };
    let model = Model::parse(blob).map_err(|error| {
        log!("{error:?}");
        unreadable(reason(error))
    })?;
    let model = Box::leak(Box::new(model));
    let intact = model.verify_data(|_, _| {
        server.serve_manager();
    });
    if !intact {
        return Err(unreadable(DAMAGED));
    }
    start_threads(file.cores);
    let ((tokens, has_tree), memory) = WAYS
        .into_iter()
        .find_map(|(tokens, has_tree)| {
            let bytes = LanguageModel::memory_needed(model, tokens, has_tree);
            Some(((tokens, has_tree), zeroed(bytes).ok()?))
        })
        .ok_or_else(too_large)?;
    let seed = now().as_nanos() as u64;
    let progress = |percent| {
        server.serve_manager();
        let percent = read + usize::from(percent) * (100 - read) / 100;
        server.tell(&ModelEvent::Loading(percent as u8));
    };
    let model =
        LanguageModel::new(model, tokens, has_tree, memory, seed, progress).map_err(damaged)?;
    let orders = if has_tree { "" } else { ", few orders" };
    log!("model ready, {tokens} tokens{orders}");
    Ok(model)
}

/// Reads the file from the stick. If the storage starts again, so does this.
fn fetch(server: &mut Server) -> Result<&'static [u8], Refusal> {
    let mut memory: &'static mut [u8] = &mut [];
    let mut window = None;
    let mut done = 0;
    let mut told = 0;
    let mut end = now() + PATIENCE;
    loop {
        if server.serve_manager() {
            server.tell(&ModelEvent::Loading(told));
        }
        if core::mem::take(&mut server.storage_is_new) {
            window = None;
            server.ask(ModelFileRequest::Open);
        }
        let Some((event, handle)) = server.answer() else {
            let limit = end.saturating_sub(now());
            if limit.is_zero() {
                return Err(unreadable("nobody hands out the model"));
            }
            server.wait_for_file(limit);
            continue;
        };
        end = now() + PATIENCE;
        match event {
            ModelFileEvent::File { bytes } => {
                let bytes = bytes as usize;
                let handle = handle.ok_or_else(|| unreadable(DAMAGED))?;
                window = Some(Registers::map_to_read(&handle).map_err(damaged)?);
                if memory.len() != bytes {
                    memory = zeroed(bytes).map_err(|_| too_large())?;
                }
                done = 0;
            }
            ModelFileEvent::Part(bytes) => {
                let Some(window) = &window else {
                    continue;
                };
                let rest = &mut memory[done..];
                let bytes = bytes as usize;
                if bytes == 0 || bytes > rest.len().min(window.bytes()) {
                    return Err(unreadable(DAMAGED));
                }
                copy(window, &mut rest[..bytes]);
                done += bytes;
                if done == memory.len() {
                    return Ok(memory);
                }
                let percent = (done as u64 * READ as u64 / memory.len() as u64) as u8;
                if percent != told {
                    told = percent;
                    server.tell(&ModelEvent::Loading(told));
                }
            }
            ModelFileEvent::Failed(problem) => {
                return Err(Refusal {
                    problem: Some(problem),
                    reason: "the model cannot be read".into(),
                });
            }
        }
        server.ask(ModelFileRequest::Next);
    }
}

fn copy(window: &Registers, to: &mut [u8]) {
    let (words, rest) = to.as_chunks_mut();
    for (index, word) in words.iter_mut().enumerate() {
        *word = window.read::<u64>(index * 8).to_le_bytes();
    }
    for (index, byte) in rest.iter_mut().enumerate() {
        *byte = window.read(words.len() * 8 + index);
    }
}

fn unreadable(reason: &str) -> Refusal {
    Refusal {
        problem: Some(StartProblem::Unreadable),
        reason: reason.into(),
    }
}

fn damaged(error: impl Debug) -> Refusal {
    log!("{error:?}");
    unreadable(DAMAGED)
}

fn too_large() -> Refusal {
    Refusal {
        problem: Some(StartProblem::Memory),
        reason: "this PC has too little memory for the model".into(),
    }
}

fn zeroed(bytes: usize) -> Result<&'static mut [u8], Error> {
    let memory = Handle::memory(bytes as u64)?;
    Handle::memory(SPARE)?;
    let start = memory.map(true)?;
    // SAFETY: New memory that nobody else knows, mapped until the cell ends.
    Ok(unsafe { core::slice::from_raw_parts_mut(start, bytes) })
}

fn start_threads(cores: u32) {
    const STACK: u64 = 256 << 10;
    POOL.set_sleep(&SLEEP);
    let helpers = cores.clamp(1, MAX_THREADS) - 1;
    let started = (0..helpers)
        .take_while(|_| spawn_thread(STACK, || POOL.worker_loop()).is_ok())
        .count();
    while POOL.ready_workers() < started {
        sleep(Duration::from_millis(1));
    }
    POOL.activate(started);
}

fn talk(server: &mut Server, mut session: Session<LanguageModel<'static>>) {
    session.connected();
    loop {
        if server.serve_manager() {
            session.connected();
        }
        for _ in 0..ROUND {
            let Some(request) = server.request() else {
                break;
            };
            session.request(request);
        }
        if server.chat.is_none() {
            session.disconnected();
        }
        let behind = server.is_behind();
        if !behind {
            session.step();
        }
        for event in session.take_events() {
            server.tell(&event);
        }
        if behind || !session.is_busy() && !session.prepare() {
            server.sleep();
        }
    }
}

/// Tells everyone who connects that there is no model.
fn refuse(server: &mut Server, reason: String) {
    let answer = ModelEvent::Unavailable(reason);
    server.tell(&answer);
    loop {
        if server.serve_manager() {
            server.tell(&answer);
        }
        let _ = (0..ROUND).all(|_| server.request().is_some());
        server.sleep();
    }
}

impl Server {
    /// Returns whether the chat connected again.
    fn serve_manager(&mut self) -> bool {
        let mut connected = false;
        for _ in 0..ROUND {
            let Some((message, handle)) = self.manager.receive().expect("the manager is gone")
            else {
                break;
            };
            match (message, handle) {
                (
                    FromManager::Connect {
                        service: Service::LocalModel,
                        version: VERSION,
                    },
                    Some(channel),
                ) => {
                    self.chat = Some(Link::new(channel));
                    connected = true;
                }
                (
                    FromManager::Connect {
                        service: Service::ModelFile,
                        version: VERSION,
                    },
                    Some(channel),
                ) => {
                    self.storage = Some(Link::new(channel));
                    self.storage_is_new = true;
                }
                (FromManager::ModelFile { cores, .. }, Some(memory)) => {
                    let memory = Some(memory);
                    self.file = Some(Ok(File { memory, cores }));
                }
                (FromManager::ModelOnStick { cores }, _) => {
                    let memory = None;
                    self.file = Some(Ok(File { memory, cores }));
                }
                (FromManager::NoModelFile(reason), _) => self.file = Some(Err(reason)),
                _ => {}
            }
        }
        connected
    }

    fn request(&mut self) -> Option<ModelRequest> {
        let chat = self.chat.as_mut()?;
        match chat.flush().and_then(|()| chat.receive()) {
            Ok(message) => message.map(|(request, _)| request),
            Err(_) => {
                self.chat = None;
                None
            }
        }
    }

    fn ask(&mut self, request: ModelFileRequest) {
        self.storage
            .take_if(|storage| storage.send(&request).is_err());
    }

    fn answer(&mut self) -> Option<(ModelFileEvent, Option<Handle>)> {
        let answer = self.storage.as_mut()?.receive();
        if answer.is_err() {
            self.storage = None;
        }
        answer.ok().flatten()
    }

    fn tell(&mut self, event: &ModelEvent) {
        if self
            .chat
            .as_mut()
            .is_some_and(|chat| chat.send(event).is_err())
        {
            self.chat = None;
        }
    }

    fn is_behind(&self) -> bool {
        self.chat.as_ref().is_some_and(Link::is_behind)
    }

    fn sleep(&self) {
        let limit = self.is_behind().then_some(Duration::from_millis(10));
        let result = match &self.chat {
            Some(chat) => wait(&[self.manager.handle(), chat.handle()], limit),
            None => wait(&[self.manager.handle()], limit),
        };
        check(result);
    }

    /// Requests of the chat wait until the model is there.
    fn wait_for_file(&self, limit: Duration) {
        check(match &self.storage {
            Some(storage) => wait(&[self.manager.handle(), storage.handle()], Some(limit)),
            None => wait(&[self.manager.handle()], Some(limit)),
        });
    }
}

fn check(waited: Result<usize, Error>) {
    match waited {
        Ok(_) | Err(Error::TimedOut) => {}
        Err(error) => panic!("cannot wait: {error:?}"),
    }
}
