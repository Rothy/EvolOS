//! Brings music to the 48000 frames in a second that EvolOS mixes. Most of it
//! has 44100.

use crate::Frame;
use evolos_protocol::SOUND_RATE;
use std::f64::consts::PI;

/// Zero crossings of the filter on each side of a frame.
const CROSSINGS: f64 = 24.0;
/// Places between two frames for which the filter is known. What lies between
/// them is a straight line.
const PLACES: usize = 256;
/// Part of the possible pitches that stays. The rest would come back as others.
const KEPT: f64 = 0.94;

pub enum Resampler {
    /// It already fits.
    Same,
    Other(Filter),
}

pub struct Filter {
    /// Frames of the music for each frame of the result.
    step: f64,
    /// Frames on each side that one frame of the result needs.
    reach: usize,
    /// For each place, one factor for each frame in reach.
    factors: Vec<f32>,
    frames: Vec<Frame>,
    /// Where the next frame of the result lies in `frames`.
    at: f64,
}

impl Resampler {
    pub fn new(rate: u32) -> Self {
        if rate == SOUND_RATE {
            return Resampler::Same;
        }
        let step = f64::from(rate) / f64::from(SOUND_RATE);
        let pitch = KEPT * (1.0 / step).min(1.0);
        let reach = (CROSSINGS / pitch).ceil() as usize;
        let mut factors = Vec::with_capacity((PLACES + 1) * reach * 2);
        for place in 0..=PLACES {
            let part = place as f64 / PLACES as f64;
            let row = (0..reach * 2).map(|index| {
                let distance = index as f64 - (reach - 1) as f64 - part;
                pitch * wave(pitch * distance) * window(distance / reach as f64)
            });
            let row: Vec<f64> = row.collect();
            // Every row adds up to one, so that a steady value stays steady.
            let sum: f64 = row.iter().sum();
            factors.extend(row.iter().map(|factor| (factor / sum) as f32));
        }
        Resampler::Other(Filter {
            step,
            reach,
            factors,
            // Silence before the first frame.
            frames: vec![[0.0; 2]; reach - 1],
            at: (reach - 1) as f64,
        })
    }

    pub fn add(&mut self, new: &[Frame], result: &mut impl Extend<Frame>) {
        match self {
            Resampler::Same => result.extend(new.iter().copied()),
            Resampler::Other(filter) => filter.add(new, result),
        }
    }

    /// What the filter still holds back at the end.
    pub fn finish(&mut self, result: &mut impl Extend<Frame>) {
        if let Resampler::Other(filter) = self {
            filter.add(&vec![[0.0; 2]; filter.reach], result);
        }
    }
}

impl Filter {
    fn add(&mut self, new: &[Frame], result: &mut impl Extend<Frame>) {
        self.frames.extend_from_slice(new);
        let width = self.reach * 2;
        while let place = self.at as usize
            && place + self.reach < self.frames.len()
        {
            let part = (self.at - place as f64) * PLACES as f64;
            let row = part as usize;
            let between = (part - row as f64) as f32;
            let (low, high) = self.factors[row * width..][..width * 2].split_at(width);
            let mut sides = [0.0; 2];
            let near = &self.frames[place + 1 - self.reach..][..width];
            for (frame, (low, high)) in near.iter().zip(low.iter().zip(high)) {
                let factor = low + (high - low) * between;
                sides[0] += frame[0] * factor;
                sides[1] += frame[1] * factor;
            }
            result.extend([sides]);
            self.at += self.step;
        }
        let over = (self.at as usize + 1 - self.reach).min(self.frames.len());
        self.frames.drain(..over);
        self.at -= over as f64;
    }
}

/// A perfect filter, which has no end.
fn wave(distance: f64) -> f64 {
    if distance.abs() < 1e-9 {
        return 1.0;
    }
    (PI * distance).sin() / (PI * distance)
}

/// Lets the filter end softly (Blackman).
fn window(part: f64) -> f64 {
    if part.abs() >= 1.0 {
        return 0.0;
    }
    0.42 + 0.5 * (PI * part).cos() + 0.08 * (2.0 * PI * part).cos()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tone(rate: u32, pitch: f64, seconds: f64) -> Vec<Frame> {
        let count = (f64::from(rate) * seconds) as usize;
        let value = |index| (2.0 * PI * pitch * index as f64 / f64::from(rate)).sin() as f32 * 0.5;
        (0..count).map(|index| [value(index), 0.25]).collect()
    }

    #[test]
    fn a_tone_stays_the_same_tone() {
        for rate in [
            8000, 11_025, 22_050, 44_100, 48_000, 88_200, 96_000, 192_000,
        ] {
            let music = tone(rate, 1000.0, 0.5);
            let mut resampler = Resampler::new(rate);
            let mut result = Vec::new();
            // Decoders give parts of any size.
            for part in music.chunks(577) {
                resampler.add(part, &mut result);
            }
            resampler.finish(&mut result);
            let expected = tone(SOUND_RATE, 1000.0, 0.5);
            assert!(result.len().abs_diff(expected.len()) <= 24, "{rate}");
            // Not at the ends, where silence is a part of it.
            for (place, (frame, wanted)) in result.iter().zip(&expected).enumerate() {
                if (1000..23_000).contains(&place) {
                    let error = (frame[0] - wanted[0]).abs().max((frame[1] - 0.25).abs());
                    assert!(error < 0.0003, "{rate} {place}: {frame:?} {wanted:?}");
                }
            }
        }
    }

    #[test]
    fn a_pitch_that_does_not_fit_disappears() {
        let mut result = Vec::new();
        Resampler::new(96_000).add(&tone(96_000, 30_000.0, 0.2), &mut result);
        let loudest = result[1000..].iter().map(|it| it[0].abs());
        assert!(loudest.fold(0.0, f32::max) < 0.001);
    }
}
