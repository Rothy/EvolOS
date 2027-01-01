//! Plays whole files as EvolOS does, and listens to the result.

use crate::{Deck, File, Gone, Parts};
use evolos_cell::{Memory, fake::Ram};
use evolos_protocol::{
    BLOCK, PIECE, PROGRAM_FRAMES, PlayerProblem, PlayerRequest, PlayerState, Playing, SOUND_RATE,
    SoundEvent, SoundRequest,
};
use std::{
    f64::consts::TAU,
    sync::{
        Arc,
        atomic::{AtomicU64, Ordering},
    },
};

const MP3: &[u8] = include_bytes!("../samples/steps.mp3");
const OGG: &[u8] = include_bytes!("../samples/steps.ogg");
const FLAC: &[u8] = include_bytes!("../samples/steps.flac");
const SECOND: usize = SOUND_RATE as usize;

/// The same steps as in `samples/make.py`, on one side and at another rate.
fn wav() -> Vec<u8> {
    const RATE: u32 = 48_000;
    let mut data = Vec::new();
    for second in 0..8 {
        for frame in 0..RATE {
            let time = f64::from(frame) / f64::from(RATE);
            let fade = (time.min(1.0 - time) * 100.0).min(1.0);
            let value = (TAU * f64::from(400 + 100 * second) * time).sin() * fade * 0.5;
            data.extend(((value * 32_767.0) as i16).to_le_bytes());
        }
    }
    let mut file = b"RIFF".to_vec();
    file.extend((36 + data.len() as u32).to_le_bytes());
    file.extend(b"WAVEfmt \x10\0\0\0\x01\0\x01\0");
    file.extend(RATE.to_le_bytes());
    file.extend((RATE * 2).to_le_bytes());
    file.extend(b"\x02\0\x10\0data");
    file.extend((data.len() as u32).to_le_bytes());
    file.extend(data);
    file
}

/// A stick, that somebody can pull out after some reads.
#[derive(Clone)]
struct Stick {
    data: Arc<Vec<u8>>,
    reads: Arc<AtomicU64>,
    most: u64,
}

impl Parts for Stick {
    fn read(&self, at: u64) -> Result<Vec<u8>, Gone> {
        assert!(at.is_multiple_of(BLOCK as u64));
        if self.reads.fetch_add(1, Ordering::Relaxed) >= self.most {
            return Err(Gone);
        }
        let rest = self.data.get(at as usize..).unwrap_or_default();
        // The storage often gives less than there is room for.
        Ok(rest[..rest.len().min(PIECE / 4)].to_vec())
    }
}

/// The other end of the shared memory.
struct Listener {
    deck: Deck<Ram>,
    memory: Ram,
    begin: u32,
    filled: u64,
    goes_on: bool,
    is_paused: bool,
    heard: u64,
    /// Everything since the last beginning.
    left: Vec<f32>,
    right: Vec<f32>,
}

impl Listener {
    fn new() -> Self {
        let memory = Ram::new(PROGRAM_FRAMES * 4, 0);
        let mut deck = Deck::default();
        deck.connect(memory.clone());
        Listener {
            deck,
            memory,
            begin: 0,
            filled: 0,
            goes_on: true,
            is_paused: false,
            heard: 0,
            left: Vec::new(),
            right: Vec::new(),
        }
    }

    fn open(data: &[u8], ending: &str) -> Self {
        Listener::open_until(data, ending, u64::MAX).0
    }

    fn open_until(data: &[u8], ending: &str, most: u64) -> (Self, Arc<AtomicU64>) {
        let mut listener = Listener::new();
        let reads = Arc::<AtomicU64>::default();
        let stick = Stick {
            data: Arc::new(data.to_vec()),
            reads: reads.clone(),
            most,
        };
        listener.deck.expect(7);
        let file = File::new(stick, data.len() as u64);
        listener.deck.open(file, ending);
        (listener, reads)
    }

    fn state(&self) -> PlayerState {
        self.deck.state()
    }

    fn playing(&self) -> Playing {
        self.state().playing
    }

    fn ask(&mut self, request: PlayerRequest) {
        self.deck.request(request);
        self.take();
    }

    fn take(&mut self) {
        for request in self.deck.take_requests() {
            match request {
                SoundRequest::Share => {}
                SoundRequest::Begin(begin) => {
                    self.begin = begin;
                    (self.filled, self.heard) = (0, 0);
                    self.left.clear();
                    self.right.clear();
                }
                SoundRequest::Filled { frames, goes_on } => {
                    assert!(frames <= self.heard + PROGRAM_FRAMES as u64);
                    self.filled = frames;
                    self.goes_on = goes_on;
                }
                SoundRequest::Pause(is_paused) => self.is_paused = is_paused,
            }
        }
    }

    /// Lets so many seconds pass, or less if the music ends.
    fn hear(&mut self, seconds: f64) {
        let mut left = (seconds * SECOND as f64) as u64;
        while left > 0 {
            while self.deck.work() {}
            self.take();
            if self.is_paused || self.filled == self.heard {
                return;
            }
            let count = left.min(700).min(self.filled - self.heard);
            for frame in self.heard..self.heard + count {
                let both: u32 = self.memory.read(frame as usize % PROGRAM_FRAMES * 4);
                self.left.push(f32::from(both as i16) / 32_767.0);
                self.right.push(f32::from((both >> 16) as i16) / 32_767.0);
            }
            self.heard += count;
            left -= count;
            self.deck.played(SoundEvent::Played {
                begin: self.begin,
                taken: self.heard,
                heard: self.heard,
            });
        }
        while self.deck.work() {}
        self.take();
    }
}

/// How strong a pitch is in this sound (Goertzel).
fn strength(sound: &[f32], pitch: f64) -> f64 {
    let (mut x, mut y) = (0.0, 0.0);
    for (index, value) in sound.iter().enumerate() {
        let turn = TAU * pitch * index as f64 / SECOND as f64;
        x += f64::from(*value) * turn.cos();
        y += f64::from(*value) * turn.sin();
    }
    x.hypot(y) * 2.0 / sound.len() as f64
}

/// Which of the eight steps this is.
fn step(sound: &[f32]) -> usize {
    let of = |step: usize| strength(sound, 400.0 + 100.0 * step as f64);
    let best = (0..8).max_by(|a, b| of(*a).total_cmp(&of(*b))).unwrap();
    assert!((0.42..0.55).contains(&of(best)), "{best}: {}", of(best));
    best
}

fn all_files() -> [(Vec<u8>, &'static str); 4] {
    [
        (MP3.to_vec(), "mp3"),
        (OGG.to_vec(), "ogg"),
        (FLAC.to_vec(), "flac"),
        (wav(), "wav"),
    ]
}

#[test]
fn a_file_of_each_format_plays_from_its_beginning_to_its_end() {
    for (data, ending) in all_files() {
        let mut listener = Listener::open(&data, ending);
        assert_eq!(listener.playing(), Playing::Plays, "{ending}");
        listener.hear(20.0);
        let state = listener.state();
        assert_eq!((state.file, state.playing), (Some(7), Playing::Ended));
        assert!(!listener.goes_on);
        let length = state.length.expect(ending);
        assert!(length.abs_diff(8000) <= 60, "{ending}: {length}");
        assert!(state.position.abs_diff(8000) <= 60, "{ending}");
        assert!(listener.left.len().abs_diff(8 * SECOND) <= 3000, "{ending}");
        for second in 0..8 {
            let middle = second * SECOND + SECOND / 4..second * SECOND + SECOND * 3 / 4;
            assert_eq!(step(&listener.left[middle.clone()]), second, "{ending}");
            let right = &listener.right[middle];
            if ending == "wav" {
                // One side is heard on both.
                assert_eq!(step(right), second);
            } else {
                assert!((0.09..0.11).contains(&strength(right, 2000.0)), "{ending}");
                assert_eq!(state.title, "Eight steps", "{ending}");
                assert_eq!(state.artist, "EvolOS", "{ending}");
            }
        }
    }
}

#[test]
fn a_person_jumps_forth_and_back() {
    for (data, ending) in all_files() {
        let mut listener = Listener::open(&data, ending);
        listener.hear(0.5);
        for to in [6, 2, 7, 0, 3] {
            listener.ask(PlayerRequest::Jump(to * 1000 + 200));
            let start = listener.state().position;
            assert!(
                start.abs_diff(to * 1000 + 200) <= 30,
                "{ending} {to} {start}"
            );
            listener.hear(0.5);
            assert_eq!(step(&listener.left[6000..]), to as usize, "{ending}");
            let position = listener.state().position;
            assert!(position.abs_diff(start + 500) <= 2, "{ending}: {position}");
        }
        listener.ask(PlayerRequest::Jump(60_000));
        listener.hear(1.0);
        assert_eq!(listener.playing(), Playing::Ended, "{ending}");
        listener.ask(PlayerRequest::Play);
        listener.hear(0.6);
        assert_eq!(step(&listener.left[SECOND / 4..]), 0, "{ending}");
        assert_eq!(listener.playing(), Playing::Plays);
    }
}

#[test]
fn a_pause_keeps_the_place() {
    let mut listener = Listener::open(MP3, "mp3");
    listener.hear(1.0);
    listener.ask(PlayerRequest::Pause);
    let before = listener.state();
    assert_eq!(before.playing, Playing::Pauses);
    listener.hear(5.0);
    assert_eq!(listener.state(), before);
    // A jump works meanwhile, and it stays silent.
    listener.ask(PlayerRequest::Jump(5000));
    assert!(listener.is_paused && listener.playing() == Playing::Pauses);
    assert!(listener.state().position.abs_diff(5000) < 100);
    listener.ask(PlayerRequest::Play);
    listener.hear(0.8);
    assert_eq!(step(&listener.left[SECOND / 4..]), 5);
}

#[test]
fn the_cell_for_sound_can_start_again() {
    let mut listener = Listener::open(OGG, "ogg");
    listener.hear(3.5);
    let memory = listener.memory.clone();
    listener.deck.connect(memory);
    let requests = listener.deck.take_requests();
    assert_eq!(requests[0], SoundRequest::Share);
    assert!(matches!(requests[1], SoundRequest::Begin(_)));
    listener.ask(PlayerRequest::Jump(listener.state().position));
    listener.hear(0.4);
    assert_eq!(step(&listener.left[4800..]), 3);
}

#[test]
fn news_about_the_time_before_a_jump_count_nothing() {
    let mut listener = Listener::open(MP3, "mp3");
    listener.hear(1.0);
    let begin = listener.begin;
    listener.ask(PlayerRequest::Jump(4000));
    let position = listener.state().position;
    listener.deck.played(SoundEvent::Played {
        begin,
        taken: 100_000,
        heard: 100_000,
    });
    assert_eq!(listener.state().position, position);
}

#[test]
fn a_stick_that_is_pulled_out_is_named() {
    let long = wav();
    for reads in [0, 1, 20] {
        let (mut listener, _) = Listener::open_until(&long, "wav", reads);
        listener.hear(20.0);
        let failed = Playing::Failed(PlayerProblem::Unreadable);
        assert_eq!(listener.playing(), failed, "{reads}");
        listener.ask(PlayerRequest::Play);
        listener.ask(PlayerRequest::Jump(0));
        assert_eq!(listener.playing(), failed);
    }
    let mut listener = Listener::open(MP3, "mp3");
    listener.deck.lose(7);
    let failed = Playing::Failed(PlayerProblem::Unreadable);
    assert_eq!(listener.playing(), failed);
    listener.deck.close();
    assert_eq!(listener.state(), PlayerState::default());
}

#[test]
fn what_is_no_music_is_named() {
    let text = "This is only a text. ".repeat(3000).into_bytes();
    let head = wav()[..44].to_vec();
    for data in [&text[..], &head, b"x", &[0; 70_000], &[0xFF; 70_000]] {
        for ending in ["mp3", "wav", "flac", "ogg"] {
            let mut listener = Listener::open(data, ending);
            listener.hear(1.0);
            let failed = Playing::Failed(PlayerProblem::Unknown);
            assert_eq!(listener.playing(), failed, "{ending} {}", data.len());
        }
    }
}

#[test]
fn damaged_files_end_without_a_crash() {
    let mut seed = 7_u32;
    let mut random = || {
        seed = seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
        (seed >> 8) as usize
    };
    for (data, ending) in [
        (MP3, "mp3"),
        (OGG, "ogg"),
        (FLAC, "flac"),
        (&wav()[..], "wav"),
    ] {
        for round in 0..12 {
            let mut data = data.to_vec();
            for _ in 0..1 << (round / 2) {
                let place = random() % data.len();
                data[place] = random() as u8;
            }
            // The most is in the first bytes.
            let place = random() % 200;
            data[place] ^= 1 << (random() % 8);
            if round % 3 == 0 {
                data.truncate(random() % data.len());
            }
            let mut listener = Listener::open(&data, ending);
            listener.hear(2.0);
            listener.ask(PlayerRequest::Jump(5000));
            listener.hear(20.0);
            assert_ne!(listener.playing(), Playing::Opens);
        }
    }
}

#[test]
fn a_long_file_starts_without_reading_all_of_it() {
    // An hour of music, where nothing says how long it is.
    let middle = &MP3[10_000..];
    let start = middle.windows(2).position(|it| it == [0xFF, 0xFB]);
    let long = middle[start.unwrap()..].repeat(560);
    let (mut listener, reads) = Listener::open_until(&long, "mp3", u64::MAX);
    listener.hear(1.0);
    assert_eq!(listener.playing(), Playing::Plays);
    let count = reads.load(Ordering::Relaxed);
    assert!(count < 30, "{count} of {}", long.len() / (PIECE / 4));
    listener.ask(PlayerRequest::Jump(30 * 60 * 1000));
    listener.hear(0.5);
    assert!(reads.load(Ordering::Relaxed) - count < 30);
    assert_eq!(listener.playing(), Playing::Plays);
}
