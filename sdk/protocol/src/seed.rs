//! The beginning of random numbers.

use core::fmt;
use serde::{Deserialize, Serialize};

/// Whoever knows it can calculate all numbers that come from it.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Seed(pub [u8; 32]);

/// Says nothing about the seed, wherever this is printed.
impl fmt::Debug for Seed {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        f.write_str("Seed")
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::FromManager;

    #[test]
    fn nobody_reads_it_in_a_log() {
        let message = FromManager::Random(Some(Seed([7; 32])));
        assert_eq!(std::format!("{message:?}"), "Random(Some(Seed))");
    }
}
