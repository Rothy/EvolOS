//! Runs the language model.
#![no_std]
#![no_main]

extern crate alloc;

use alloc::{boxed::Box, string::String};
use core::{fmt::Debug, time::Duration};
use evolos_cell::{
    Handle,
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
    FromManager, Link, MANAGER, ModelEvent, ModelRequest, ROUND, Service, ToManager, VERSION,
};
use nr_model::format::Model;
use nr_tensor::parallel::{POOL, Sleep};

evolos_cell::main!(main, heap: 16 << 20);

/// Tokens of a conversation. The largest that fits into memory wins.
const SIZES: [usize; 3] = [4096, 2048, 1024];

/// Stays free, so that other cells can still start again.
const SPARE: u64 = 128 << 20;

/// More threads would only wait for the memory of the PC.
const MAX_THREADS: u32 = 8;

static SLEEP: Sleep = Sleep {
    wait: |value, expected| {
        let _ = futex_wait(value, expected, None);
    },
    wake: |value| futex_wake(value, u32::MAX),
};

struct File {
    memory: Handle,
    cores: u32,
}

struct Server {
    manager: Link<ToManager, FromManager>,
    /// Whoever asks, on behalf of the chat.
    chat: Option<Link<ModelEvent, ModelRequest>>,
    file: Option<Result<File, String>>,
}

fn main() {
    let mut server = Server {
        manager: Link::new(Handle::given(MANAGER)),
        chat: None,
        file: None,
    };
    let file = loop {
        server.serve_manager();
        match server.file.take() {
            Some(file) => break file,
            None => server.sleep(),
        }
    };
    match file.and_then(|file| load(&mut server, &file)) {
        Ok(model) => talk(&mut server, Session::new(model, now)),
        Err(reason) => {
            log!("{reason}");
            refuse(&mut server, reason)
        }
    }
}

fn load(server: &mut Server, file: &File) -> Result<LanguageModel<'static>, String> {
    server.tell(&ModelEvent::Loading(0));
    // SAFETY: Boot modules never change.
    let blob = unsafe { file.memory.map_constant() }.map_err(damaged)?;
    let model = Model::parse(blob).map_err(|error| {
        log!("{error:?}");
        reason(error)
    })?;
    let model = Box::leak(Box::new(model));
    let intact = model.verify_data(|_, _| {
        server.serve_manager();
    });
    if !intact {
        return Err(DAMAGED.into());
    }
    start_threads(file.cores);
    let (tokens, memory) = SIZES
        .into_iter()
        .find_map(|tokens| {
            let bytes = LanguageModel::memory_needed(model, tokens);
            Some((tokens, zeroed(bytes).ok()?))
        })
        .ok_or("this PC has too little memory for the model")?;
    let seed = now().as_nanos() as u64;
    let progress = |percent| {
        server.serve_manager();
        server.tell(&ModelEvent::Loading(percent));
    };
    let model = LanguageModel::new(model, tokens, memory, seed, progress).map_err(damaged)?;
    log!("model ready, {tokens} tokens");
    Ok(model)
}

fn damaged(error: impl Debug) -> String {
    log!("{error:?}");
    DAMAGED.into()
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
    /// Returns whether a new program connected.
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
                (FromManager::ModelFile { cores, .. }, Some(memory)) => {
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
        match result {
            Ok(_) | Err(Error::TimedOut) => {}
            Err(error) => panic!("cannot wait: {error:?}"),
        }
    }
}
