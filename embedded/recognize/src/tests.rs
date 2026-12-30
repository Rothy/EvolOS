use std::time::Duration;

use evolos_device::{About, Kept, LastUpdate, Start};

use crate::{
    fake::{Board, Runs},
    firmware::choice_sum,
    *,
};

/// Bytes arrive in small parts. Returns the answer and how long it took.
fn look_at(board: &mut Board, adapter: Adapter) -> (Answer, Duration) {
    let mut look = Look::new(Some(adapter));
    board.inside = adapter == Adapter::Espressif;
    let mut waiting = Vec::new();
    for step in 0..60_000 {
        let now = Duration::from_millis(step);
        if !board.waits && matches!(board.runs, Runs::Noise) {
            waiting.extend(b"\xC0hello\xDB\x00 ");
        }
        let part: Vec<u8> = waiting.drain(..waiting.len().min(12)).collect();
        let progress = look.next(now, &part);
        for todo in progress.todo {
            if matches!(todo, Todo::Lines { .. }) {
                waiting.clear();
            }
            let answer = board.do_it(todo);
            waiting.extend(answer);
        }
        if let Some(answer) = progress.answer {
            assert!(!board.waits, "it has to run again");
            assert_eq!(look.next(now, &[]).answer, None);
            return (answer, now);
        }
    }
    panic!("no answer after a minute");
}

pub const BRIDGE: Adapter = Adapter::Bridge("CP210x");

fn details(board: &mut Board, adapter: Adapter) -> Details {
    match look_at(board, adapter).0 {
        Answer::Chip(details) => details,
        other => panic!("{other:?}"),
    }
}

fn entry(kind: u8, part: u8, start: u32) -> [u8; 32] {
    let mut entry = [0; 32];
    entry[..4].copy_from_slice(&[0xAA, 0x50, kind, part]);
    entry[4..8].copy_from_slice(&start.to_le_bytes());
    entry
}

fn image(name: &str, version: &str) -> Vec<u8> {
    let mut image = vec![0; 192];
    image[0] = 0xE9;
    image[32..36].copy_from_slice(&0xABCD_5432u32.to_le_bytes());
    for (at, text) in [
        (48, version),
        (80, name),
        (128, "Dec 26 2026"),
        (144, "v5.1"),
    ] {
        image[at..at + text.len()].copy_from_slice(text.as_bytes());
    }
    image
}

fn choice(count: u32, state: u32) -> [u8; 32] {
    let mut choice = [0xFF; 32];
    choice[..4].copy_from_slice(&count.to_le_bytes());
    choice[24..28].copy_from_slice(&state.to_le_bytes());
    choice[28..].copy_from_slice(&choice_sum(count).to_le_bytes());
    choice
}

/// With two places for a firmware.
fn put_firmware(board: &mut Board) {
    board.put(0x8000, &entry(1, 2, 0x9000));
    board.put(0x8020, &entry(1, 0, 0xE000));
    board.put(0x8040, &entry(0, 0x10, 0x1_0000));
    board.put(0x8060, &entry(0, 0x11, 0x1_8000));
    board.put(0x1_0000, &image("lamp", "1.0"));
    board.put(0x1_8000, &image("lamp", "1.1"));
}

fn named(details: &Details) -> (&str, &str) {
    match &details.firmware {
        Firmware::Named { name, version, .. } => (name, version),
        other => panic!("{other:?}"),
    }
}

#[test]
fn a_new_chip_tells_everything() {
    let mut board = Board::new(Some(5));
    board.registers = [
        (0x6000_8844, 0xC178_B0BC),
        (0x6000_8848, 0x0000_E83D),
        // Also what is behind an escape has to arrive.
        (0x6000_2058, 0x0016_C0DB),
    ]
    .into();
    put_firmware(&mut board);
    let details = details(&mut board, Adapter::Espressif);
    let chip = details.chip.unwrap();
    assert_eq!((chip.name, chip.is_supported), ("ESP32-C3", true));
    assert_eq!(details.id, Some([0xE8, 0x3D, 0xC1, 0x78, 0xB0, 0xBC]));
    assert_eq!(details.memory, Some(4 << 20));
    assert!(!details.is_locked && !details.is_encrypted);
    assert_eq!(
        details.firmware,
        Firmware::Named {
            name: "lamp".into(),
            version: "1.0".into(),
            date: "Dec 26 2026".into(),
            tools: "v5.1".into(),
        }
    );
}

#[test]
fn only_the_registers_for_asking_the_memory_are_written() {
    let mut board = Board::new(Some(5));
    details(&mut board, Adapter::Espressif);
    let own = 0x6000_2000..0x6000_2060;
    assert!(!board.wrote.is_empty());
    assert!(board.wrote.iter().all(|register| own.contains(register)));
}

#[test]
fn an_old_chip_is_known_by_its_mark() {
    let mut board = Board::new(None);
    board.registers.insert(0x4000_1000, 0x00F0_1D83);
    put_firmware(&mut board);
    let first = details(&mut board, BRIDGE);
    assert_eq!(first.chip.unwrap().name, "ESP32");
    assert!(!first.is_locked && !first.is_encrypted);
    assert_eq!(named(&first), ("lamp", "1.0"));

    // One bit means encrypted, two mean that it was switched off again.
    board.registers.insert(0x3FF5_A000, 1 << 20);
    board.registers.insert(0x3FF5_A018, 1 << 4);
    let second = details(&mut board, BRIDGE);
    assert!(second.is_locked && second.is_encrypted);
    assert_eq!(second.firmware, Firmware::Unreadable);
    board.registers.insert(0x3FF5_A000, 0b11 << 20);
    assert!(!details(&mut board, BRIDGE).is_encrypted);
}

#[test]
fn the_firmware_that_starts_is_the_one_that_counts() {
    let mut board = Board::new(Some(5));
    put_firmware(&mut board);
    for (choices, version) in [
        ([choice(1, 2), choice(2, 2)], "1.1"),
        ([choice(3, 2), choice(2, 2)], "1.0"),
        // The newer one failed.
        ([choice(3, 2), choice(4, 4)], "1.0"),
        // Damaged, and never used.
        ([[0; 32], [0xFF; 32]], "1.0"),
    ] {
        board.put(0xE000, &choices[0]);
        board.put(0xF000, &choices[1]);
        let details = details(&mut board, Adapter::Espressif);
        assert_eq!(named(&details), ("lamp", version));
    }
}

#[test]
fn an_empty_chip_and_an_unknown_firmware_are_told_apart() {
    let mut board = Board::new(Some(9));
    let empty = details(&mut board, Adapter::Espressif);
    assert_eq!(empty.firmware, Firmware::None);
    assert!(!empty.chip.unwrap().is_supported);
    board.put(0x1000, &[1, 2, 3]);
    let unknown = details(&mut board, Adapter::Espressif);
    assert_eq!(unknown.firmware, Firmware::Unknown);
    board.cannot_read = true;
    let hidden = details(&mut board, Adapter::Espressif);
    assert_eq!(hidden.firmware, Firmware::Unreadable);
}

#[test]
fn a_locked_chip_is_reported_and_left_alone() {
    let mut board = Board::new(Some(5));
    board.flags = 4;
    let details = details(&mut board, Adapter::Espressif);
    assert_eq!(details.chip.unwrap().name, "ESP32-C3");
    assert!(details.is_locked);
    assert_eq!(details.firmware, Firmware::Unreadable);
    assert_eq!(board.wrote, []);
}

#[test]
fn an_unknown_chip_is_not_guessed() {
    let mut board = Board::new(Some(99));
    let details = details(&mut board, Adapter::Espressif);
    assert_eq!((details.chip, details.memory), (None, None));
}

#[test]
fn evolos_embedded_answers_without_a_restart() {
    let about = About {
        name: "Kit".try_into().unwrap(),
        chip: "ESP32".try_into().unwrap(),
        firmware: "0.3.0".try_into().unwrap(),
        id: [1; 6],
        uptime_seconds: 5,
        free_memory: 6,
        start: Start::Power,
        description: Kept::Nothing,
        update: LastUpdate::Fine,
    };
    let mut board = Board::new(None);
    board.runs = Runs::Evolos(about.clone());
    let (answer, time) = look_at(&mut board, BRIDGE);
    assert_eq!(answer, Answer::Evolos(Some(about)));
    assert_eq!(board.starts, 0);
    assert!(time < Duration::from_secs(1));
}

#[test]
fn a_silent_board_ends_the_look() {
    let mut board = Board::new(Some(5));
    board.has_buttons_only = true;
    let (answer, time) = look_at(&mut board, BRIDGE);
    assert_eq!(answer, Answer::Silent);
    assert!(time < Duration::from_secs(6), "{time:?}");
}

#[test]
fn what_a_firmware_says_is_only_text() {
    let mut board = Board::new(Some(5));
    put_firmware(&mut board);
    board.put(0x1_0000 + 80, b"a\n\x1B[2Jb\xFF\0");
    let details = details(&mut board, Adapter::Espressif);
    assert_eq!(named(&details).0, "a[2Jb\u{FFFD}");
}

#[test]
fn usb_numbers_say_what_they_can() {
    assert_eq!(adapter(0x303A, 0x1001, ""), Some(Adapter::Espressif));
    assert_eq!(adapter(0x10C4, 0xEA60, ""), Some(BRIDGE));
    assert_eq!(adapter(0x046D, 0xC31C, ""), None);
}
