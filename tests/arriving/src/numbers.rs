//! Random numbers for each cell. The real ones have a lock for one cell, and only the
//! kernel of EvolOS can wait for it.

use std::cell::Cell;

use crate::Seed;

thread_local! {
    static HAS_SEED: Cell<bool> = const { Cell::new(false) };
}

pub fn use_seed(seed: Option<Seed>) {
    HAS_SEED.set(seed.is_some());
}

pub fn fill(bytes: &mut [u8]) -> bool {
    HAS_SEED.get() && getrandom::fill(bytes).is_ok()
}
