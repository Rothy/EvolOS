//! What has to be where in the memory of a board, so that it starts EvolOS
//! Embedded. It is the same that `python tools/embedded.py CHIP --save-all`
//! writes to a file. Where each part has to be says
//! embedded/espressif/partitions.csv.

use alloc::vec::Vec;

use md5::{Digest as _, Md5};
use sha2::Sha256;

use crate::PIECE;

/// A smaller memory has no room for the second firmware and the settings.
pub const MEMORY: u32 = 4 << 20;

const TABLE: usize = 0x8000;
const FIRMWARE: u32 = 0x1_0000;
const FIRMWARE_SIZE: u32 = 0x1F_0000;
const SETTINGS: u32 = 0x3F_0000;

struct Part {
    name: &'static str,
    kind: u8,
    part: u8,
    start: u32,
    size: u32,
}

const PARTS: [Part; 4] = [
    part("otadata", (1, 0), 0xD000, 0x2000),
    part("ota_0", (0, 0x10), FIRMWARE, FIRMWARE_SIZE),
    part("ota_1", (0, 0x11), 0x20_0000, FIRMWARE_SIZE),
    part("settings", (1, 6), SETTINGS, PIECE as u32),
];

/// The first program that runs, and which chips have it at which place.
const FIRST: [(&str, usize, &[u8]); 1] = [(
    "ESP32-C3",
    0,
    include_bytes!("../../espressif/bootloader/esp32c3.bin"),
)];

/// Where the first program says how large and how fast the memory is.
const SPEED: usize = 3;
/// 4 MB at 40 MHz. Every memory is fast enough for that.
const USUAL_SPEED: u8 = 0x20;
const SUM: usize = 32;

const fn part(name: &'static str, (kind, part): (u8, u8), start: u32, size: u32) -> Part {
    Part {
        name,
        kind,
        part,
        start,
        size,
    }
}

/// The pieces for [`crate::Order::Write`], in this order. The one that makes the
/// board start with all of it is the last. `None` if the chip is another one or
/// has no room for this firmware.
pub fn fresh(chip: &str, firmware: &[u8], keeps_settings: bool) -> Option<Vec<(u32, Vec<u8>)>> {
    let (_, start, first) = FIRST.iter().find(|(name, ..)| *name == chip)?;
    if firmware.is_empty() || firmware.len() > FIRMWARE_SIZE as usize {
        return None;
    }
    let mut pieces = Vec::new();
    for (data, place) in firmware.chunks(PIECE).zip((FIRMWARE..).step_by(PIECE)) {
        pieces.push((place, data.into()));
    }
    if !keeps_settings {
        // The rest of something else is no setting.
        pieces.push((SETTINGS, Vec::new()));
    }
    // Without a choice between the two places, the first one runs.
    let mut head = alloc::vec![0xFF; PIECE];
    let first = first_program(first);
    head[*start..*start + first.len()].copy_from_slice(&first);
    let table = table();
    head[TABLE..TABLE + table.len()].copy_from_slice(&table);
    pieces.push((0, head));
    Some(pieces)
}

fn first_program(file: &[u8]) -> Vec<u8> {
    let mut program: Vec<u8> = file[..file.len() - SUM].into();
    program[SPEED] = USUAL_SPEED;
    let sum = Sha256::digest(&program);
    program.extend_from_slice(&sum);
    program
}

fn table() -> Vec<u8> {
    let mut table = Vec::new();
    for part in &PARTS {
        table.extend([0xAA, 0x50, part.kind, part.part]);
        table.extend(part.start.to_le_bytes());
        table.extend(part.size.to_le_bytes());
        let mut name = [0; 20];
        name[..part.name.len()].copy_from_slice(part.name.as_bytes());
        table.extend(name);
    }
    let sum = Md5::digest(&table);
    table.extend([0xEB, 0xEB]);
    table.extend([0xFF; 14]);
    table.extend_from_slice(&sum);
    table
}

#[cfg(test)]
mod tests {
    use super::*;

    /// All pieces as they are in the memory afterwards.
    fn memory(pieces: Vec<(u32, Vec<u8>)>) -> Vec<u8> {
        let mut memory = vec![0; MEMORY as usize];
        for (start, mut data) in pieces {
            data.resize(PIECE, 0xFF);
            memory[start as usize..][..PIECE].copy_from_slice(&data);
        }
        memory
    }

    #[test]
    fn everything_is_where_the_list_of_partitions_says() {
        let list = include_str!("../../espressif/partitions.csv");
        let lines = list.lines().filter(|line| !line.starts_with('#'));
        let number = |text: &str| u32::from_str_radix(text.trim_start_matches("0x"), 16).unwrap();
        let mut parts = PARTS.iter();
        for line in lines {
            let columns: Vec<_> = line.split(',').map(str::trim).collect();
            let part = parts.next().unwrap();
            assert_eq!(part.name, columns[0]);
            assert_eq!(part.kind, u8::from(columns[1] == "data"), "{line}");
            let kinds = [
                ("ota", 0),
                ("ota_0", 0x10),
                ("ota_1", 0x11),
                ("undefined", 6),
            ];
            assert!(kinds.contains(&(columns[2], part.part)), "{line}");
            assert_eq!(
                (part.start, part.size),
                (number(columns[3]), number(columns[4]))
            );
        }
        assert!(parts.next().is_none());
    }

    /// The sums come from a file that `espflash` 4.7.0 wrote on 2026-12-29 with
    /// `python tools/embedded.py esp32c3 --save-all`.
    #[test]
    fn the_beginning_is_the_one_of_espflash() {
        let pieces = fresh("ESP32-C3", &[1], true).unwrap();
        let head = &pieces.last().unwrap().1;
        let sum = |data: &[u8]| -> Vec<u8> { Md5::digest(data).to_vec() };
        let hex = |data: Vec<u8>| {
            data.iter()
                .map(|byte| format!("{byte:02x}"))
                .collect::<String>()
        };
        assert_eq!(hex(sum(&head[..TABLE])), "1bb862590a25df9c202812192ea0f80f");
        assert_eq!(hex(sum(&head[TABLE..])), "887525192e9e91d09cb646bd757ef733");
    }

    #[test]
    fn only_a_new_board_loses_its_settings() {
        let firmware = vec![7; PIECE + 5];
        for keeps in [false, true] {
            let pieces = fresh("ESP32-C3", &firmware, keeps).unwrap();
            assert_eq!(pieces.last().unwrap().0, 0, "the beginning comes last");
            let memory = memory(pieces);
            assert!(memory[FIRMWARE as usize..].starts_with(&firmware));
            assert_eq!(memory[FIRMWARE as usize + firmware.len()], 0xFF);
            let settings = if keeps { 0 } else { 0xFF };
            assert!(
                memory[SETTINGS as usize..]
                    .iter()
                    .all(|&byte| byte == settings)
            );
        }
    }

    #[test]
    fn what_does_not_fit_is_refused() {
        assert_eq!(fresh("ESP32-S3", &[1], false), None);
        assert_eq!(fresh("ESP32-C3", &[], false), None);
        let most = FIRMWARE_SIZE as usize;
        assert!(fresh("ESP32-C3", &vec![1; most], false).is_some());
        assert_eq!(fresh("ESP32-C3", &vec![1; most + 1], false), None);
    }
}
