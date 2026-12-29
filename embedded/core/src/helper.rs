//! Measures and listens on a board that nobody knows yet.

use evolos_device::{Ear, Heard, Refusal, Reply, SPEEDS};
use heapless::Vec;

use crate::{Board, Node, PinUse, pins};

impl<B: Board> Node<B> {
    pub(crate) fn voltage(&mut self, pin: u8) -> Result<Reply, Refusal> {
        self.check_free(pin)?;
        if self.ear.is_some_and(|ear| ear.pin == pin) {
            return Err(Refusal::PinInUse);
        }
        let voltage = self.board.voltage(pin);
        voltage.map(Reply::Voltage).ok_or(Refusal::CannotMeasure)
    }

    /// Begins from the start, also if it listened before.
    pub(crate) fn listen(&mut self, ear: Option<Ear>) -> Result<Reply, Refusal> {
        if let Some(ear) = ear {
            self.check_free(ear.pin)?;
            if ear.speed.is_some_and(|speed| !SPEEDS.contains(&speed)) {
                return Err(Refusal::Speed);
            }
        }
        self.board.listen(None);
        self.ear = ear;
        if ear.is_some() {
            self.board.listen(ear);
        }
        Ok(Reply::Listening(ear.is_some()))
    }

    pub(crate) fn heard(&mut self, from: u32) -> Result<Reply, Refusal> {
        if self.ear.is_none() {
            return Err(Refusal::NotListening);
        }
        Ok(Reply::Heard(self.board.heard(from)))
    }

    /// A pin with a task of its own could disturb what is connected to it, or
    /// keep the chip from starting.
    fn check_free(&self, pin: u8) -> Result<(), Refusal> {
        let is_used = self.functions.iter().flat_map(pins).any(|it| it == pin);
        match self.board.rule(pin) {
            PinUse::Free if !is_used => Ok(()),
            _ => Err(Refusal::PinInUse),
        }
    }
}

/// The last characters of a serial port. Each has a number, so nobody misses a
/// gap.
pub struct Log<const ROOM: usize> {
    data: [u8; ROOM],
    /// How many there have been.
    end: u32,
    pub speed: Option<u32>,
    pub faults: u32,
}

impl<const ROOM: usize> Log<ROOM> {
    pub const fn new() -> Self {
        Self {
            data: [0; ROOM],
            end: 0,
            speed: None,
            faults: 0,
        }
    }

    pub fn clear(&mut self) {
        (self.end, self.speed, self.faults) = (0, None, 0);
    }

    pub fn push(&mut self, new: &[u8]) {
        for &byte in new {
            self.data[self.end as usize % ROOM] = byte;
            self.end = self.end.saturating_add(1);
        }
    }

    pub fn heard(&self, from: u32) -> Heard {
        let oldest = self.end.saturating_sub(ROOM as u32);
        let start = from.clamp(oldest, self.end);
        let all = (start..self.end).map(|number| self.data[number as usize % ROOM]);
        let mut text = Vec::new();
        for byte in all {
            if text.push(byte).is_err() {
                break;
            }
        }
        Heard {
            speed: self.speed,
            start,
            text,
            faults: self.faults,
        }
    }
}

impl<const ROOM: usize> Default for Log<ROOM> {
    fn default() -> Self {
        Self::new()
    }
}

/// How long one tick of [`find_speed`] is.
pub const TICK_NANOSECONDS: u32 = 100;
/// With fewer pulses, a speed is a guess.
pub const FEWEST_PULSES: usize = 16;

/// The speed of a serial port, from how long its line stays at one level. Every
/// pulse is as long as one or more bits.
pub fn find_speed(pulses: &[u16]) -> Option<u32> {
    const SECOND: u32 = 1_000_000_000 / TICK_NANOSECONDS;
    /// A start bit and eight more. After that, the line can rest for any time.
    const LONGEST: u32 = 9;
    if pulses.len() < FEWEST_PULSES {
        return None;
    }
    let shortest = u32::from(*pulses.iter().min()?);
    let fits = |speed: u32| {
        // In hundredths of a bit, which is less than seven ticks at the highest
        // speed.
        let bits = |ticks: u32| u64::from(ticks) * u64::from(speed) * 100 / u64::from(SECOND);
        let is_whole = |ticks: u32| {
            let hundredths = bits(ticks);
            let off = hundredths.abs_diff((hundredths + 50) / 100 * 100);
            // The clocks of two devices differ by up to two percent, which adds
            // up over the bits. The rest is for slow edges and half ticks.
            off <= 8 + hundredths / 50 + bits(1)
        };
        let one = bits(shortest);
        let known = pulses.iter().map(|&ticks| u32::from(ticks));
        let known = known.filter(|&ticks| bits(ticks) <= u64::from(LONGEST) * 100 + 50);
        (80..=120).contains(&one) && known.into_iter().all(is_whole)
    };
    let distance = |speed: &u32| (SECOND / speed).abs_diff(shortest);
    let fitting = SPEEDS.into_iter().filter(|&speed| fits(speed));
    fitting.min_by_key(distance)
}
