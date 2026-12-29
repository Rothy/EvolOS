//! Where the numbers of this cell come from.

use chacha20::{
    ChaCha20Rng,
    rand_core::{Rng, SeedableRng, TryRng},
};
use core::sync::atomic::{AtomicU8, Ordering};
use evolos_cell::sync::Mutex;
use evolos_protocol::Seed;
use rdrand::RdRand;

const UNKNOWN: u8 = 0;
const GOOD: u8 = 1;
const BAD: u8 = 2;

static PROCESSOR: AtomicU8 = AtomicU8::new(UNKNOWN);
static GENERATOR: Mutex<Option<ChaCha20Rng>> = Mutex::new(None);

/// Only matters if the processor offers no random numbers that EvolOS trusts.
pub fn use_seed(seed: Option<Seed>) {
    *GENERATOR.lock() = seed.map(|Seed(seed)| ChaCha20Rng::from_seed(seed));
}

/// Whether there are random numbers that nobody can guess.
pub fn is_secure() -> bool {
    fill(&mut [0; 8])
}

/// Fills the bytes with secure random numbers, or returns `false`.
pub fn fill(bytes: &mut [u8]) -> bool {
    if let Some(mut processor) = processor() {
        return processor.try_fill_bytes(bytes).is_ok();
    }
    match GENERATOR.lock().as_mut() {
        Some(generator) => {
            generator.fill_bytes(bytes);
            true
        }
        None => false,
    }
}

fn processor() -> Option<RdRand> {
    // This refuses AMD processors from before Zen.
    let mut processor = RdRand::new().ok()?;
    if PROCESSOR.load(Ordering::Relaxed) == UNKNOWN {
        let is_good = varies(|| processor.try_next_u64().ok());
        PROCESSOR.store(if is_good { GOOD } else { BAD }, Ordering::Relaxed);
    }
    (PROCESSOR.load(Ordering::Relaxed) == GOOD).then_some(processor)
}

/// The same check as in `getrandom` and Linux. Broken processors of AMD give
/// only ones, so that counts as a repetition.
fn varies(mut next: impl FnMut() -> Option<u64>) -> bool {
    let mut last = u64::MAX;
    let mut repeated = 0;
    for _ in 0..8 {
        match next() {
            Some(number) if number == last => repeated += 1,
            Some(number) => last = number,
            None => return false,
        }
    }
    repeated <= 2
}

/// `getrandom` calls this in every cell, see `.cargo/config.toml`.
#[cfg(target_env = "musl")]
#[unsafe(no_mangle)]
unsafe extern "Rust" fn __getrandom_v03_custom(
    start: *mut u8,
    length: usize,
) -> Result<(), getrandom::Error> {
    // SAFETY: `getrandom` gives memory of this length that it may write to.
    let bytes = unsafe {
        start.write_bytes(0, length);
        core::slice::from_raw_parts_mut(start, length)
    };
    match fill(bytes) {
        true => Ok(()),
        false => Err(getrandom::Error::UNSUPPORTED),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_processor_that_repeats_itself_is_not_trusted() {
        let mut number = 0;
        assert!(varies(|| {
            number += 1;
            Some(number)
        }));
        assert!(!varies(|| Some(0)));
        assert!(!varies(|| Some(u64::MAX)));
        assert!(!varies(|| None));
        let mut left = 5;
        assert!(!varies(|| {
            left -= 1;
            (left > 0).then_some(left)
        }));
    }

    #[test]
    fn numbers_come_from_the_processor_or_the_seed() {
        let has_processor = processor().is_some();
        assert_eq!(is_secure(), has_processor);
        use_seed(Some(Seed([7; 32])));
        assert!(is_secure());
        let mut two = [[0; 32]; 2];
        assert!(two.iter_mut().all(|bytes| fill(bytes)));
        assert_ne!(two[0], two[1]);
        use_seed(None);
        assert_eq!(is_secure(), has_processor);
    }
}
