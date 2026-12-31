//! Has no right to anything. The storage lends it the file that a person opens,
//! and the cell `sound` plays what comes out of it.
#![no_main]

use evolos_cell::{Handle, Registers, api::Rights, log, sync::Mutex, wait};
use evolos_player::{Deck, File, Gone, Parts};
use evolos_protocol::{
    FromManager, Link, MANAGER, OpenFileEvent, OpenFileRequest, PIECE, PROGRAM_FRAMES,
    PlayerRequest, PlayerState, Playing, ROUND, Service, SoundEvent, SoundRequest, ToManager,
    VERSION,
};
use std::{collections::VecDeque, sync::Arc, time::Duration};

evolos_std::main!(play, stack: 1 << 20);

const RETRY: Duration = Duration::from_millis(5);
/// Progress in milliseconds that a person sees.
const NEWS: u64 = 250;

/// The storage, for the main loop and for the decoders, which wait for a part.
#[derive(Default)]
struct Storage {
    link: Option<Link<OpenFileRequest, OpenFileEvent>>,
    /// The storage lends the same memory for each file.
    window: Option<Registers<'static>>,
    /// Came while a decoder waited for something else.
    news: VecDeque<OpenFileEvent>,
}

/// One file of the storage.
struct Lent {
    storage: Arc<Mutex<Storage>>,
    file: u32,
}

impl Storage {
    fn receive(&mut self) -> Option<OpenFileEvent> {
        match self.link.as_mut()?.receive() {
            Ok(Some((event, handle))) => {
                if let Some(memory) = handle
                    && self.window.is_none()
                {
                    let window = Registers::map_to_read(&memory).ok();
                    self.window = window.filter(|window| window.bytes() >= PIECE);
                }
                Some(event)
            }
            Ok(None) => None,
            Err(_) => {
                self.link = None;
                None
            }
        }
    }

    /// Waits for the answer. Whatever else comes ends this file.
    fn read(&mut self, file: u32, at: u64) -> Result<Vec<u8>, Gone> {
        let request = OpenFileRequest::Read { file, at };
        if !self.news.is_empty() {
            return Err(Gone);
        }
        let link = self.link.as_mut().ok_or(Gone)?;
        link.send(&request).map_err(|_| Gone)?;
        loop {
            match self.receive() {
                Some(OpenFileEvent::Part {
                    file: its,
                    at: place,
                    bytes,
                }) => {
                    if (its, place) == (file, at) {
                        return self.copy(bytes as usize).ok_or(Gone);
                    }
                }
                Some(other) => {
                    self.news.push_back(other);
                    return Err(Gone);
                }
                None => {
                    let link = self.link.as_mut().ok_or(Gone)?;
                    link.flush().map_err(|_| Gone)?;
                    let limit = link.is_behind().then_some(RETRY);
                    let _ = wait(&[link.handle()], limit);
                }
            }
        }
    }

    fn copy(&self, bytes: usize) -> Option<Vec<u8>> {
        let window = self.window.filter(|_| bytes <= PIECE)?;
        let words = (0..bytes).step_by(8);
        let mut data: Vec<u8> = words
            .flat_map(|place| window.read::<u64>(place).to_le_bytes())
            .collect();
        data.truncate(bytes);
        Some(data)
    }
}

impl Parts for Lent {
    fn read(&self, at: u64) -> Result<Vec<u8>, Gone> {
        self.storage.lock().read(self.file, at)
    }
}

struct Cell {
    manager: Link<ToManager, FromManager>,
    chat: Option<Link<PlayerState, PlayerRequest>>,
    sound: Option<Link<SoundRequest, SoundEvent>>,
    storage: Arc<Mutex<Storage>>,
    deck: Deck<Registers<'static>>,
    told: Option<PlayerState>,
    logged: Option<(u32, Playing)>,
}

fn play() {
    let mut cell = Cell {
        manager: Link::new(Handle::given(MANAGER)),
        chat: None,
        sound: None,
        storage: Arc::new(Mutex::new(Storage::default())),
        deck: Deck::default(),
        told: None,
        logged: None,
    };
    loop {
        cell.serve_manager();
        cell.serve_chat();
        cell.serve_storage();
        cell.serve_sound();
        let is_more = cell.deck.work();
        cell.tell();
        cell.sleep(is_more);
    }
}

impl Cell {
    fn serve_manager(&mut self) {
        for _ in 0..ROUND {
            let message = self.manager.receive().expect("the manager is gone");
            let Some((message, handle)) = message else {
                break;
            };
            let connect = |service| FromManager::Connect {
                service,
                version: VERSION,
            };
            let Some(channel) = handle else {
                continue;
            };
            if message == connect(Service::Player) {
                self.chat = Some(Link::new(channel));
                self.told = None;
            } else if message == connect(Service::OpenFile) {
                *self.storage.lock() = Storage {
                    link: Some(Link::new(channel)),
                    ..Storage::default()
                };
                self.deck.close();
            } else if message == connect(Service::Sound) {
                self.connect_sound(Link::new(channel));
            }
        }
    }

    fn connect_sound(&mut self, mut sound: Link<SoundRequest, SoundEvent>) {
        let memory = Handle::memory((PROGRAM_FRAMES * 4) as u64);
        let shared = memory.and_then(|memory| Ok((Registers::map(&memory)?, memory)));
        match shared {
            Ok((place, memory)) => {
                self.deck.connect(place);
                let given = sound.give(&SoundRequest::Share, memory, Rights::READ);
                self.sound = given.is_ok().then_some(sound);
            }
            Err(error) => log!("no memory for the sound: {error:?}"),
        }
    }

    fn serve_chat(&mut self) {
        for _ in 0..ROUND {
            match self.chat.as_mut().map(Link::receive) {
                Some(Ok(Some((request, _)))) => self.deck.request(request),
                Some(Err(_)) => self.chat = None,
                _ => break,
            }
        }
    }

    fn serve_storage(&mut self) {
        for _ in 0..ROUND {
            let mut storage = self.storage.lock();
            let event = storage.news.pop_front();
            let Some(event) = event.or_else(|| storage.receive()) else {
                break;
            };
            drop(storage);
            match event {
                OpenFileEvent::Opened {
                    file,
                    ending,
                    bytes,
                } => {
                    self.deck.expect(file);
                    self.tell();
                    let storage = self.storage.clone();
                    self.deck
                        .open(File::new(Lent { storage, file }, bytes), &ending);
                }
                OpenFileEvent::Failed { file } => self.deck.lose(file),
                OpenFileEvent::Closed => self.deck.close(),
                OpenFileEvent::Part { .. } => {}
            }
        }
    }

    fn serve_sound(&mut self) {
        for _ in 0..ROUND {
            match self.sound.as_mut().map(Link::receive) {
                Some(Ok(Some((news, _)))) => self.deck.played(news),
                Some(Err(_)) => self.sound = None,
                _ => break,
            }
        }
    }

    fn tell(&mut self) {
        for request in self.deck.take_requests() {
            // Already went with its memory.
            if request != SoundRequest::Share
                && let Some(sound) = &mut self.sound
            {
                let _ = sound.send(&request);
            }
        }
        let state = self.deck.state();
        let is_news = self.told.as_ref().is_none_or(|told| {
            let same_place = PlayerState {
                position: told.position,
                ..state.clone()
            };
            same_place != *told || state.position.abs_diff(told.position) >= NEWS
        });
        if is_news && let Some(chat) = &mut self.chat {
            let _ = chat.send(&state);
            self.told = Some(state);
        }
        let now = self
            .told
            .as_ref()
            .and_then(|told| Some((told.file?, told.playing)));
        if self.logged != now {
            self.logged = now;
            if let Some((file, playing)) = now {
                log!("file {file}: {playing:?}");
            }
        }
        self.sound.take_if(|sound| sound.flush().is_err());
        self.chat.take_if(|chat| chat.flush().is_err());
        let _ = self.manager.flush();
    }

    fn sleep(&self, is_more: bool) {
        let storage = self.storage.lock();
        let mut is_behind = self.manager.is_behind();
        let mut handles = Vec::from([self.manager.handle()]);
        if let Some(chat) = &self.chat {
            is_behind |= chat.is_behind();
            handles.push(chat.handle());
        }
        if let Some(sound) = &self.sound {
            is_behind |= sound.is_behind();
            handles.push(sound.handle());
        }
        handles.extend(storage.link.as_ref().map(Link::handle));
        let limit = if is_more || !storage.news.is_empty() {
            Some(Duration::ZERO)
        } else {
            is_behind.then_some(RETRY)
        };
        let _ = wait(&handles, limit);
    }
}
