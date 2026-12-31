//! What a person does with a song, and how it gets to the cell `sound`.

use crate::{
    Frame,
    file::{File, Parts},
    resample::Resampler,
    song::{Part, Problem, Song},
};
use evolos_cell::Memory;
use evolos_protocol::{
    MAX_TITLE, PROGRAM_FRAMES, PlayerProblem, PlayerRequest, PlayerState, Playing, SOUND_RATE,
    SoundEvent, SoundRequest,
};
use std::collections::VecDeque;

/// Decoded parts in one step, so that a person never waits for an answer.
const PARTS_AT_ONCE: usize = 4;
const LOUDEST: f32 = 32_767.0;
/// Bytes of a frame in the shared memory.
const FRAME: usize = 4;

pub struct Deck<M> {
    memory: Option<M>,
    requests: Vec<SoundRequest>,
    song: Option<Song>,
    file: Option<u32>,
    title: String,
    artist: String,
    length: Option<u64>,
    playing: Playing,
    /// Changes with each jump, because news about the time before may follow.
    begin: u32,
    /// The place of the first frame in milliseconds.
    base: u64,
    /// Frames since then: in the memory, mixed, and heard.
    written: u64,
    taken: u64,
    heard: u64,
    rate: u32,
    resampler: Resampler,
    /// Decoded, but there was no room.
    rest: VecDeque<Frame>,
    /// Nothing follows after the rest.
    is_over: bool,
    /// Whether this file gave any sound at all.
    has_sound: bool,
}

impl<M> Default for Deck<M> {
    fn default() -> Self {
        Deck {
            memory: None,
            requests: Vec::new(),
            song: None,
            file: None,
            title: String::new(),
            artist: String::new(),
            length: None,
            playing: Playing::Opens,
            begin: 0,
            base: 0,
            written: 0,
            taken: 0,
            heard: 0,
            rate: SOUND_RATE,
            resampler: Resampler::Same,
            rest: VecDeque::new(),
            is_over: false,
            has_sound: false,
        }
    }
}

impl<M: Memory> Deck<M> {
    /// The cell `sound` is there, perhaps again. It heard nothing so far.
    pub fn connect(&mut self, memory: M) {
        self.memory = Some(memory);
        self.requests = vec![SoundRequest::Share];
        let place = self.position();
        if self.song.is_some() {
            self.jump(place);
        }
        if self.playing == Playing::Pauses {
            self.requests.push(SoundRequest::Pause(true));
        }
    }

    /// For the cell `sound`, in this order.
    pub fn take_requests(&mut self) -> Vec<SoundRequest> {
        std::mem::take(&mut self.requests)
    }

    /// The storage lends a file, and a person already sees that it opens.
    pub fn expect(&mut self, file: u32) {
        self.close();
        self.file = Some(file);
    }

    pub fn open<P: Parts + 'static>(&mut self, file: File<P>, ending: &str) {
        match Song::open(file, ending) {
            Ok(song) => {
                self.title = shown(&song.title);
                self.artist = shown(&song.artist);
                self.length = song.length;
                self.song = Some(song);
                self.playing = Playing::Plays;
                self.requests.push(SoundRequest::Pause(false));
            }
            Err(problem) => self.fail(problem),
        }
    }

    /// The storage cannot read it any more.
    pub fn lose(&mut self, file: u32) {
        if self.file != Some(file) {
            self.expect(file);
        }
        self.fail(Problem::Gone);
    }

    pub fn close(&mut self) {
        let memory = self.memory.take();
        let requests = std::mem::take(&mut self.requests);
        *self = Deck {
            memory,
            requests,
            begin: self.begin,
            ..Deck::default()
        };
        self.start_at(0);
    }

    fn fail(&mut self, problem: Problem) {
        // Where it stopped may help a person.
        let place = self.position();
        self.song = None;
        self.start_at(place);
        self.is_over = true;
        self.playing = Playing::Failed(match problem {
            Problem::Gone => PlayerProblem::Unreadable,
            Problem::Unknown => PlayerProblem::Unknown,
        });
    }

    /// Forgets all sound that nobody has heard.
    fn start_at(&mut self, place: u64) {
        self.begin = self.begin.wrapping_add(1);
        self.requests.push(SoundRequest::Begin(self.begin));
        self.base = place;
        (self.written, self.taken, self.heard) = (0, 0, 0);
        self.rest.clear();
        self.resampler = Resampler::new(self.rate);
        self.is_over = false;
    }

    pub fn request(&mut self, request: PlayerRequest) {
        match (request, self.playing) {
            (_, Playing::Opens | Playing::Failed(_)) => {}
            (PlayerRequest::Play, Playing::Ended) => {
                self.play();
                self.jump(0);
            }
            (PlayerRequest::Play, _) => self.play(),
            (PlayerRequest::Pause, Playing::Plays) => {
                self.playing = Playing::Pauses;
                self.requests.push(SoundRequest::Pause(true));
            }
            (PlayerRequest::Pause, _) => {}
            (PlayerRequest::Jump(to), playing) => {
                if playing == Playing::Ended {
                    self.play();
                }
                self.jump(to);
            }
        }
    }

    fn play(&mut self) {
        self.playing = Playing::Plays;
        self.requests.push(SoundRequest::Pause(false));
    }

    fn jump(&mut self, to: u64) {
        let Some(song) = &mut self.song else {
            return;
        };
        match song.jump(to) {
            Ok(Some(place)) => self.start_at(place),
            Ok(None) => {
                self.start_at(self.length.unwrap_or(to));
                self.is_over = true;
            }
            Err(problem) => self.fail(problem),
        }
    }

    pub fn played(&mut self, news: SoundEvent) {
        let SoundEvent::Played {
            begin,
            taken,
            heard,
        } = news;
        if begin == self.begin {
            self.taken = self.taken.max(taken.min(self.written));
            self.heard = self.heard.max(heard.min(self.taken));
        }
    }

    /// Decodes a little if there is room. True if there is more to do at once.
    pub fn work(&mut self) -> bool {
        if self.song.is_none() || self.memory.is_none() {
            return false;
        }
        let before = (self.written, self.is_over);
        for _ in 0..PARTS_AT_ONCE {
            self.write();
            if self.is_over || !self.rest.is_empty() {
                break;
            }
            self.decode();
        }
        self.write();
        let is_all = self.is_over && self.rest.is_empty();
        if before != (self.written, self.is_over) && self.song.is_some() {
            self.requests.push(SoundRequest::Filled {
                frames: self.written,
                goes_on: !is_all,
            });
        }
        if is_all && self.heard == self.written && self.playing == Playing::Plays {
            self.playing = Playing::Ended;
        }
        self.song.is_some() && !self.is_over && self.rest.is_empty()
    }

    fn write(&mut self) {
        let Some(memory) = &self.memory else {
            return;
        };
        let room = (self.taken + PROGRAM_FRAMES as u64 - self.written) as usize;
        let count = room.min(self.rest.len());
        for frame in self.rest.drain(..count) {
            let [left, right] = frame.map(|side| {
                let value = (side * LOUDEST).clamp(-LOUDEST, LOUDEST);
                u32::from(value.round() as i16 as u16)
            });
            let place = self.written as usize % PROGRAM_FRAMES * FRAME;
            memory.write(place, right << 16 | left);
            self.written += 1;
        }
    }

    fn decode(&mut self) {
        let Some(song) = &mut self.song else {
            return;
        };
        match song.next() {
            Ok(Part::Frames { rate, frames }) => {
                if rate != self.rate {
                    self.resampler.finish(&mut self.rest);
                    self.resampler = Resampler::new(rate);
                    self.rate = rate;
                }
                self.has_sound |= !frames.is_empty();
                self.resampler.add(&frames, &mut self.rest);
            }
            Ok(Part::End) if self.has_sound => {
                self.resampler.finish(&mut self.rest);
                self.is_over = true;
            }
            Ok(Part::End) => self.fail(Problem::Unknown),
            Err(problem) => self.fail(problem),
        }
    }

    /// What a person has heard, in milliseconds.
    fn position(&self) -> u64 {
        let place = self.base + self.heard * 1000 / u64::from(SOUND_RATE);
        self.length.map_or(place, |length| place.min(length))
    }

    pub fn state(&self) -> PlayerState {
        PlayerState {
            file: self.file,
            title: self.title.clone(),
            artist: self.artist.clone(),
            position: self.position(),
            length: self.length,
            playing: self.playing,
        }
    }
}

fn shown(text: &str) -> String {
    let letters = text.trim().chars().filter(|letter| !letter.is_control());
    letters.take(MAX_TITLE).collect()
}
