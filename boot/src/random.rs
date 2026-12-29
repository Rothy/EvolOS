//! Random numbers of the firmware, for processors that make none. The rules are
//! in docs/adr/0061-random-numbers.md.

use alloc::string::String;
use core::{arch::x86_64::__cpuid, fmt::Write};
use uefi::{
    boot::{self, SearchType},
    proto::rng::{Rng, RngAlgorithmType},
};

/// The best comes first. Others do not count as secure.
const ALGORITHMS: [RngAlgorithmType; 4] = [
    RngAlgorithmType::ALGORITHM_RAW,
    RngAlgorithmType::ALGORITHM_SP800_90_CTR_256,
    RngAlgorithmType::ALGORITHM_SP800_90_HMAC_256,
    RngAlgorithmType::ALGORITHM_SP800_90_HASH_256,
];

/// The line for the boot information, which is a secret. Empty if the firmware
/// has no such numbers or must not be asked.
pub fn line() -> String {
    const HAS_RANDOM: u32 = 1 << 30;
    // The firmware could pass on what this instruction gives, even if EvolOS
    // does not trust it.
    if __cpuid(1).ecx & HAS_RANDOM != 0 {
        return String::new();
    }
    let Some(answer) = ask() else {
        return String::new();
    };
    let mut line = String::from("random ");
    for byte in answer.as_flattened() {
        let _ = write!(line, "{byte:02x}");
    }
    line.push('\n');
    line
}

fn ask() -> Option<[[u8; 32]; 4]> {
    let handles = boot::locate_handle_buffer(SearchType::from_proto::<Rng>()).ok()?;
    let mut sources = handles
        .iter()
        .filter_map(|&handle| boot::open_protocol_exclusive::<Rng>(handle).ok());
    sources.find_map(|mut source| {
        ALGORITHMS.into_iter().find_map(|algorithm| {
            let mut answer = [[0; 32]; 4];
            let mut parts = answer.iter_mut();
            let is_full = parts.all(|part| source.get_rng(Some(algorithm), part).is_ok());
            is_full.then_some(answer)
        })
    })
}
