//! Adds what plays to one sound, with the volume that a person chose.

use crate::{FRAME, melody::melody};
use evolos_cell::Memory;
use evolos_protocol::{PROGRAM_FRAMES, SOUND_FRAMES, SOUND_RATE, SoundEvent, SoundRequest};

/// Frames that are mixed before a person hears them. The driver keeps about 3840
/// of them in the device, and the rest is for a mixer that is late.
pub const AHEAD: u64 = 5760;
/// A new volume arrives over so many frames, because a jump clicks.
const TURN: f32 = SOUND_RATE as f32 / 100.0;
/// Progress in frames that is worth a message.
const NEWS: u64 = 960;
const LOUDEST: f32 = 32_767.0;

/// A program that plays, with the memory that it shares.
pub struct Source<M> {
    sound: Option<M>,
    begin: u32,
    /// Frames that the program wrote, and those that are mixed already.
    filled: u64,
    taken: u64,
    is_paused: bool,
    /// Rises and falls at the beginning and the end of a pause.
    gain: f32,
    /// The count of the mix after the last frame of this source.
    mixed_at: u64,
    /// The program says that more comes.
    goes_on: bool,
    is_dry: bool,
    /// How many times the program was late with it.
    late: u32,
    told: Option<SoundEvent>,
}

impl<M> Default for Source<M> {
    fn default() -> Self {
        Source {
            sound: None,
            begin: 0,
            filled: 0,
            taken: 0,
            is_paused: false,
            gain: 0.0,
            mixed_at: 0,
            goes_on: false,
            is_dry: false,
            late: 0,
            told: None,
        }
    }
}

impl<M: Memory> Source<M> {
    /// `memory` has at least [`PROGRAM_FRAMES`] frames.
    pub fn share(&mut self, memory: M) {
        self.sound = Some(memory);
    }

    pub fn request(&mut self, request: SoundRequest) {
        match request {
            SoundRequest::Share => {}
            SoundRequest::Begin(number) => {
                self.begin = number;
                self.filled = 0;
                self.taken = 0;
                self.gain = 0.0;
                self.goes_on = false;
                self.is_dry = false;
                self.told = None;
            }
            SoundRequest::Filled { frames, goes_on } => {
                self.goes_on = goes_on;
                // More than the memory has would be old sound.
                self.filled = frames.min(self.taken + PROGRAM_FRAMES as u64);
            }
            SoundRequest::Pause(is_paused) => self.is_paused = is_paused,
        }
    }

    fn has_sound(&self) -> bool {
        self.sound.is_some() && self.taken < self.filled && (!self.is_paused || self.gain > 0.0)
    }

    /// How many times more had to come and did not.
    pub fn late(&self) -> u32 {
        self.late
    }

    fn look_for_gap(&mut self) {
        let is_dry = self.taken == self.filled;
        if is_dry && !self.is_dry && self.goes_on && self.taken > 0 {
            self.late += 1;
        }
        self.is_dry = is_dry;
    }

    /// Adds this source to one frame of the mix.
    fn add(&mut self, sides: &mut [f32; 2]) {
        let Some(sound) = self.sound.as_ref().filter(|_| self.has_sound()) else {
            return;
        };
        self.gain = toward(self.gain, if self.is_paused { 0.0 } else { 1.0 });
        let frame: u32 = sound.read(self.taken as usize % PROGRAM_FRAMES * FRAME);
        self.taken += 1;
        for (side, value) in sides.iter_mut().zip([frame as u16, (frame >> 16) as u16]) {
            *side += f32::from(value as i16) * self.gain;
        }
    }

    /// What the program should know, if it is new enough.
    pub fn news(&mut self, heard: u64) -> Option<SoundEvent> {
        let waits = self.mixed_at.saturating_sub(heard).min(self.taken);
        let heard = self.taken - waits;
        let news = SoundEvent::Played {
            begin: self.begin,
            taken: self.taken,
            heard,
        };
        let is_new = match self.told {
            Some(SoundEvent::Played {
                heard: old, taken, ..
            }) => {
                heard >= old + NEWS
                    || self.taken >= taken + NEWS
                    || heard > old && heard == self.filled
            }
            None => self.taken > 0,
        };
        is_new.then(|| {
            self.told = Some(news);
            news
        })
    }
}

fn toward(value: f32, wanted: f32) -> f32 {
    if value < wanted {
        (value + 1.0 / TURN).min(wanted)
    } else {
        (value - 1.0 / TURN).max(wanted)
    }
}

pub struct Mixer {
    volume: u8,
    is_muted: bool,
    /// What the volume means for each number.
    gain: f32,
    melody: Option<u32>,
    /// Frames of the mix so far, and those that a person has heard.
    mixed: u64,
    heard: u64,
}

impl Default for Mixer {
    fn default() -> Self {
        Mixer {
            // Nobody should be startled by the first sound of a PC.
            volume: 50,
            is_muted: false,
            gain: 0.0,
            melody: None,
            mixed: 0,
            heard: 0,
        }
    }
}

impl Mixer {
    pub fn volume(&self) -> u8 {
        self.volume
    }

    pub fn set_volume(&mut self, volume: u8) {
        self.volume = volume.min(100);
    }

    pub fn is_muted(&self) -> bool {
        self.is_muted
    }

    pub fn mute(&mut self, is_muted: bool) {
        self.is_muted = is_muted;
    }

    pub fn play_melody(&mut self) {
        self.melody = Some(0);
    }

    pub fn plays_melody(&self) -> bool {
        self.melody.is_some()
    }

    pub fn heard(&self) -> u64 {
        self.heard
    }

    /// The device begins to count again.
    pub fn restart(&mut self) {
        self.mixed = 0;
        self.heard = 0;
    }

    pub fn played(&mut self, frames: u64) {
        self.heard = self.heard.max(frames.min(self.mixed));
    }

    /// Mixes what is due into the memory of the driver. Returns how many frames
    /// are there now and whether the sound goes on, if something changed.
    pub fn mix<M: Memory>(
        &mut self,
        sources: &mut [&mut Source<M>],
        target: &impl Memory,
    ) -> Option<(u64, bool)> {
        let due = (self.heard + AHEAD).saturating_sub(self.mixed);
        let before = self.mixed;
        for _ in 0..due {
            let is_any = self.melody.is_some() || sources.iter().any(|it| it.has_sound());
            if !is_any {
                break;
            }
            let mut sides = [0.0; 2];
            if let Some(frame) = &mut self.melody {
                match melody(*frame) {
                    Some(value) => {
                        *frame += 1;
                        sides = value.map(|it| it * LOUDEST);
                    }
                    None => self.melody = None,
                }
            }
            self.mixed += 1;
            for source in sources.iter_mut().filter(|it| it.has_sound()) {
                source.add(&mut sides);
                source.mixed_at = self.mixed;
            }
            self.gain = toward(self.gain, self.wanted_gain());
            let [left, right] = sides.map(|side| {
                let value = (side * self.gain).clamp(-LOUDEST, LOUDEST);
                u32::from(libm::roundf(value) as i16 as u16)
            });
            let place = (self.mixed - 1) as usize % SOUND_FRAMES * FRAME;
            target.write(place, right << 16 | left);
        }
        if self.mixed - before < due {
            sources.iter_mut().for_each(|it| it.look_for_gap());
        }
        let goes_on = self.melody.is_some() || sources.iter().any(|it| it.has_sound());
        (self.mixed > before).then_some((self.mixed, goes_on))
    }

    /// Ears hear steps of a square as even.
    fn wanted_gain(&self) -> f32 {
        let part = f32::from(self.volume) / 100.0;
        if self.is_muted { 0.0 } else { part * part }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use evolos_cell::fake::Ram;

    fn ram() -> Ram {
        Ram::new(SOUND_FRAMES * FRAME, 0)
    }

    /// Plays the same number on both sides, for so many frames.
    fn source(value: i16, frames: u64) -> Source<Ram> {
        let memory = Ram::new(PROGRAM_FRAMES * FRAME, 0);
        for frame in 0..PROGRAM_FRAMES {
            let side = u32::from(value as u16);
            memory.write(frame * FRAME, side << 16 | side);
        }
        let mut source = Source::default();
        source.share(memory);
        source.request(SoundRequest::Filled {
            frames,
            goes_on: true,
        });
        source
    }

    fn loud() -> Mixer {
        let mut mixer = Mixer::default();
        mixer.set_volume(100);
        mixer.gain = 1.0;
        mixer
    }

    fn left(memory: &Ram, frame: usize) -> i16 {
        memory.read::<u32>(frame % SOUND_FRAMES * FRAME) as i16
    }

    #[test]
    fn two_sources_are_heard_at_once() {
        let (mut one, mut other, target) = (source(1000, 8000), source(-300, 2000), ram());
        let mut mixer = loud();
        let sources = &mut [&mut one, &mut other];
        assert_eq!(mixer.mix(sources, &target), Some((AHEAD, true)));
        assert_eq!(left(&target, 1000), 700);
        assert_eq!(left(&target, 2500), 1000);
        // Nothing is due until a person has heard something.
        assert_eq!(mixer.mix(sources, &target), None);
        mixer.played(960);
        assert_eq!(mixer.mix(sources, &target), Some((AHEAD + 960, true)));
        mixer.played(2000);
        assert_eq!(mixer.mix(sources, &target), Some((AHEAD + 2000, true)));
        mixer.played(AHEAD);
        // The first one ends.
        assert_eq!(mixer.mix(sources, &target), Some((8000, false)));
        assert_eq!(mixer.mix(sources, &target), None);
    }

    #[test]
    fn a_program_that_is_gone_leaves_the_others_alone() {
        let (mut one, mut other, target) = (source(1000, 8000), source(-300, 8000), ram());
        let mut mixer = loud();
        mixer.mix(&mut [&mut one, &mut other], &target);
        assert_eq!(left(&target, AHEAD as usize - 1), 700);
        // It crashed. Nobody said that its sound ends.
        drop(other);
        mixer.played(960);
        let end = AHEAD + 960;
        assert_eq!(mixer.mix(&mut [&mut one], &target), Some((end, true)));
        for frame in AHEAD..end {
            assert_eq!(left(&target, frame as usize), 1000, "{frame}");
        }
        assert_eq!((one.taken, one.late()), (end, 0));
    }

    #[test]
    fn many_loud_sources_stay_in_range() {
        let mut all = [source(30_000, 4000), source(30_000, 4000)];
        let [one, other] = &mut all;
        let target = ram();
        loud().mix(&mut [one, other], &target);
        assert_eq!(left(&target, 2000), 32_767);
    }

    #[test]
    fn a_program_hears_how_far_its_sound_is() {
        let (mut one, target) = (source(1000, 8000), ram());
        let mut mixer = loud();
        mixer.mix(&mut [&mut one], &target);
        let played = |taken, heard| {
            Some(SoundEvent::Played {
                begin: 0,
                taken,
                heard,
            })
        };
        assert_eq!(one.news(mixer.heard()), played(AHEAD, 0));
        assert_eq!(one.news(mixer.heard()), None);
        mixer.played(1000);
        mixer.mix(&mut [&mut one], &target);
        assert_eq!(one.news(mixer.heard()), played(AHEAD + 1000, 1000));
        one.request(SoundRequest::Begin(7));
        assert_eq!(one.news(mixer.heard()), None);
    }

    #[test]
    fn a_pause_fades_out_and_keeps_the_place() {
        let (mut one, target) = (source(1000, 8000), ram());
        let mut mixer = loud();
        mixer.mix(&mut [&mut one], &target);
        one.request(SoundRequest::Pause(true));
        mixer.played(2000);
        let (mixed, goes_on) = mixer.mix(&mut [&mut one], &target).unwrap();
        assert!(!goes_on && mixed < AHEAD + 500);
        assert!(left(&target, AHEAD as usize) > 900);
        assert!(left(&target, mixed as usize - 1) < 10);
        let taken = one.taken;
        mixer.played(3000);
        assert_eq!(mixer.mix(&mut [&mut one], &target), None);
        one.request(SoundRequest::Pause(false));
        assert!(mixer.mix(&mut [&mut one], &target).is_some());
        assert!(one.taken > taken);
    }

    #[test]
    fn the_volume_moves_without_a_jump() {
        let (mut one, target) = (source(10_000, 8000), ram());
        let mut mixer = loud();
        mixer.mix(&mut [&mut one], &target);
        mixer.set_volume(50);
        mixer.played(1000);
        mixer.mix(&mut [&mut one], &target);
        mixer.mute(true);
        mixer.played(2000);
        mixer.mix(&mut [&mut one], &target);
        for frame in 1000..AHEAD as usize + 1999 {
            let step = left(&target, frame) - left(&target, frame + 1);
            assert!((0..=25).contains(&step), "{frame}: {step}");
        }
        assert_eq!(left(&target, AHEAD as usize + 999), 2500);
        assert_eq!(left(&target, AHEAD as usize + 1999), 0);
    }

    #[test]
    fn a_program_cannot_claim_more_than_its_memory() {
        let mut one = source(1000, u64::MAX);
        assert_eq!(one.filled, PROGRAM_FRAMES as u64);
        let mut empty = Source::<Ram>::default();
        empty.request(SoundRequest::Filled {
            frames: 100,
            goes_on: true,
        });
        let mut mixer = loud();
        mixer.mix(&mut [&mut empty, &mut one], &ram());
        assert_eq!(empty.taken, 0);
    }

    #[test]
    fn a_program_that_is_late_is_counted_but_not_its_end() {
        let filled = |frames, goes_on| SoundRequest::Filled { frames, goes_on };
        let (mut one, target) = (source(1000, 2000), ram());
        let mut mixer = loud();
        mixer.mix(&mut [&mut one], &target);
        mixer.mix(&mut [&mut one], &target);
        assert_eq!(one.late(), 1);
        mixer.played(2000);
        one.request(filled(3000, false));
        mixer.mix(&mut [&mut one], &target);
        assert_eq!((one.late(), one.taken), (1, 3000));
    }

    #[test]
    fn a_program_can_be_busy_for_half_a_second_after_a_pause() {
        let (mut one, target) = (source(1000, PROGRAM_FRAMES as u64), ram());
        let mut mixer = loud();
        one.request(SoundRequest::Pause(true));
        assert_eq!(mixer.mix(&mut [&mut one], &target), None);
        one.request(SoundRequest::Pause(false));
        for heard in (0..=u64::from(SOUND_RATE) / 2).step_by(480) {
            mixer.played(heard);
            mixer.mix(&mut [&mut one], &target);
            assert_eq!((one.taken, one.late()), (heard + AHEAD, 0));
        }
    }

    #[test]
    fn the_melody_plays_once() {
        let mut mixer = loud();
        mixer.play_melody();
        let target = ram();
        let mut rounds = 0;
        while let Some((mixed, _)) = mixer.mix::<Ram>(&mut [], &target) {
            mixer.played(mixed);
            rounds += 1;
        }
        assert!(
            !mixer.plays_melody() && (15..60).contains(&rounds),
            "{rounds}"
        );
    }
}
