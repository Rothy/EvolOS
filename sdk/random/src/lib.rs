//! Random numbers that nobody can guess, see docs/adr/0061-random-numbers.md.
//! The manager makes [`Seeds`] from what the firmware answered. A cell uses the
//! processor or its seed, and `getrandom` gets everything from here.
#![cfg_attr(not(test), no_std)]

mod source;

use chacha20::{
    ChaCha20Rng,
    rand_core::{Rng, SeedableRng},
};
use evolos_protocol::Seed;
use sha2::{Digest, Sha256};

pub use source::{fill, is_secure, use_seed};

/// How many bytes the boot loader asks the firmware for.
pub const ANSWER: usize = 128;

/// Gives each cell a seed of its own.
pub struct Seeds(ChaCha20Rng);

impl Seeds {
    /// `None` if the source has clearly failed. `extra` does not count as secure.
    pub fn new(answer: &[u8], extra: u64) -> Option<Seeds> {
        let (words, _) = answer.as_chunks::<8>();
        let mut numbered = words.iter().enumerate();
        let repeats = numbered.any(|(index, word)| words[..index].contains(word));
        if answer.len() != ANSWER || repeats {
            return None;
        }
        let hash = Sha256::new()
            .chain_update(answer)
            .chain_update(extra.to_le_bytes());
        Some(Seeds(ChaCha20Rng::from_seed(hash.finalize().into())))
    }

    pub fn another(&mut self) -> Seed {
        let mut seed = [0; 32];
        self.0.fill_bytes(&mut seed);
        Seed(seed)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn answer() -> [u8; ANSWER] {
        core::array::from_fn(|index| index as u8)
    }

    #[test]
    fn every_cell_gets_another_seed() {
        let mut seeds = Seeds::new(&answer(), 0).unwrap();
        let first = seeds.another();
        assert_ne!(first, seeds.another());

        let mut other = answer();
        other[127] ^= 1;
        assert_ne!(Seeds::new(&other, 0).unwrap().another(), first);
        assert_ne!(Seeds::new(&answer(), 1).unwrap().another(), first);
    }

    #[test]
    fn a_source_that_failed_gives_no_seeds() {
        for constant in [0, 0xFF] {
            assert!(Seeds::new(&[constant; ANSWER], 0).is_none());
        }
        let mut same_answer = answer();
        same_answer.copy_within(0..32, 96);
        let mut stuck = answer();
        stuck[56..72].fill(0xFF);
        for broken in [same_answer, stuck] {
            assert!(Seeds::new(&broken, 0).is_none());
        }
        assert!(Seeds::new(&answer()[..96], 0).is_none());
        assert!(Seeds::new(&[], 0).is_none());
    }
}
