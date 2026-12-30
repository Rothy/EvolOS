//! A short melody to try the speakers: it rises, first left, then right, then on
//! both sides.

use core::f32::consts::TAU;
use evolos_protocol::SOUND_RATE;

const RATE: f32 = SOUND_RATE as f32;
/// Pitch in hertz, and how loud each side is.
const NOTES: [(f32, [f32; 2]); 3] = [
    (523.25, [1.0, 0.0]),
    (659.26, [0.0, 1.0]),
    (783.99, [1.0, 1.0]),
];
/// Frames from one note to the next.
const NOTE: u32 = SOUND_RATE * 2 / 5;
/// The last note rings out.
const END: u32 = NOTE * NOTES.len() as u32 + SOUND_RATE;
/// Frames until a note is at its loudest, so that it does not click.
const RISE: f32 = 0.01 * RATE;
const LOUD: f32 = 0.4;

/// Both sides of a frame, `None` after the end.
pub fn melody(frame: u32) -> Option<[f32; 2]> {
    if frame >= END {
        return None;
    }
    let number = (frame / NOTE).min(NOTES.len() as u32 - 1);
    let (pitch, sides) = NOTES[number as usize];
    let since = frame - number * NOTE;
    let time = since as f32 / RATE;
    let left = if number as usize == NOTES.len() - 1 {
        END - frame
    } else {
        NOTE - since
    };
    let rise = (since as f32 / RISE).min(1.0) * (left as f32 / RISE).min(1.0);
    let turns = pitch * time;
    let turns = turns - libm::floorf(turns);
    let tone = libm::sinf(TAU * turns) + 0.25 * libm::sinf(TAU * 2.0 * turns);
    let value = LOUD * rise * libm::expf(-3.0 * time) * tone;
    Some(sides.map(|side| side * value))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_melody_visits_both_sides_and_never_clicks() {
        let all: Vec<_> = (0..).map_while(melody).collect();
        assert_eq!(all.len(), END as usize);
        let loudest = |side: usize, note: usize| {
            let start = note * NOTE as usize;
            let part = &all[start..start + NOTE as usize];
            part.iter().map(|it| it[side].abs()).fold(0.0, f32::max)
        };
        assert!(loudest(0, 0) > 0.2 && loudest(1, 0) == 0.0);
        assert!(loudest(0, 1) == 0.0 && loudest(1, 1) > 0.2);
        assert!(loudest(0, 2) > 0.2 && loudest(1, 2) > 0.2);
        for pair in all.windows(2) {
            assert!((pair[0][0] - pair[1][0]).abs() < 0.1);
        }
        assert!(all.iter().flatten().all(|it| it.abs() <= 0.5));
        assert!(all[all.len() - 1][0].abs() < 0.001);
    }
}
