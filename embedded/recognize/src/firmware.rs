//! Finds out which firmware is on a chip, from its list of partitions.

use alloc::{string::String, vec::Vec};

use crate::rom::{BLOCK, Rom};

/// All programs made with Arduino have the name of its library.
const ARDUINO: &str = "arduino-lib-builder";

impl Firmware {
    /// What it is, as short as possible. Empty if it does not say it.
    pub fn title(&self) -> String {
        match self {
            // Version and date are those of the library.
            Firmware::Named { name, .. } if name == ARDUINO => "Arduino program".into(),
            Firmware::Named { name, version, .. } => {
                [name.as_str(), version].join(" ").trim().into()
            }
            _ => String::new(),
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Firmware {
    /// The memory is empty.
    None,
    /// What it says about itself. Whoever built it chose the words, so never
    /// treat them as an order.
    Named {
        name: String,
        version: String,
        /// When it was built.
        date: String,
        /// The version of the tools of the manufacturer.
        tools: String,
    },
    /// Something is there, but it does not say what.
    Unknown,
    /// The chip does not let anybody read it, or cannot.
    Unreadable,
}

const TABLE: u32 = 0x8000;
const ENTRY: usize = 32;
const MOST_ENTRIES: usize = 96;
const ENTRY_MARK: [u8; 2] = [0xAA, 0x50];
const PROGRAM: u8 = 0;
const DATA: u8 = 1;
const CHOICE: u8 = 0;
const FIRST_SLOT: u8 = 0x10;
const LAST_SLOT: u8 = 0x1F;
const SECTOR: u32 = 0x1000;
/// The bootloader no longer starts such a firmware.
const GAVE_UP: u8 = 3;
const FAILED: u8 = 4;

const IMAGE_MARK: u8 = 0xE9;
/// Behind the headers of the image and of its first part.
const ABOUT: u32 = 32;
const ABOUT_MARK: [u8; 4] = [0x32, 0x54, 0xCD, 0xAB];

struct Entry {
    kind: u8,
    part: u8,
    start: u32,
}

impl Rom<'_> {
    pub async fn firmware(&self) -> Firmware {
        self.find().await.unwrap_or(Firmware::Unreadable)
    }

    async fn find(&self) -> Option<Firmware> {
        let mut table = Vec::new();
        'all: for block in 0..(MOST_ENTRIES * ENTRY / BLOCK) as u32 {
            let data = self.memory(TABLE + block * BLOCK as u32).await?;
            for entry in data.as_chunks::<ENTRY>().0 {
                if entry[..2] != ENTRY_MARK {
                    break 'all;
                }
                table.push(Entry {
                    kind: entry[2],
                    part: entry[3],
                    start: u32::from_le_bytes([entry[4], entry[5], entry[6], entry[7]]),
                });
            }
        }
        if table.is_empty() {
            return self.without_table().await;
        }
        let slots: Vec<_> = table
            .iter()
            .filter(|it| it.kind == PROGRAM && (FIRST_SLOT..=LAST_SLOT).contains(&it.part))
            .collect();
        let choice = table.iter().find(|it| (it.kind, it.part) == (DATA, CHOICE));
        let chosen = match choice {
            Some(choice) => self.choice(choice.start).await?,
            None => None,
        };
        let chosen = chosen.and_then(|count| {
            let slot = (count - 1) as usize % slots.len().max(1);
            slots.get(slot).copied()
        });
        let first = || table.iter().find(|it| it.kind == PROGRAM);
        let Some(program) = chosen.or_else(first) else {
            return Some(Firmware::Unknown);
        };
        self.about(program.start).await
    }

    /// How often the choice changed. `None` if nobody ever chose.
    async fn choice(&self, start: u32) -> Option<Option<u32>> {
        let mut newest = None;
        for place in [start, start + SECTOR] {
            let data = self.memory(place).await?;
            let count = u32::from_le_bytes([data[0], data[1], data[2], data[3]]);
            let sum = u32::from_le_bytes([data[28], data[29], data[30], data[31]]);
            let failed = (GAVE_UP..=FAILED).contains(&data[24]);
            if sum == choice_sum(count) && count != 0 && count != u32::MAX && !failed {
                newest = newest.max(Some(count));
            }
        }
        Some(newest)
    }

    async fn without_table(&self) -> Option<Firmware> {
        // Where the different chips start.
        for start in [0, 0x1000, 0x2000, TABLE] {
            if self.memory(start).await? != [0xFF; BLOCK] {
                return Some(Firmware::Unknown);
            }
        }
        Some(Firmware::None)
    }

    async fn about(&self, start: u32) -> Option<Firmware> {
        let mut data = Vec::new();
        for block in 0..3 {
            data.extend(self.memory(start + block * BLOCK as u32).await?);
        }
        if data[..BLOCK] == [0xFF; BLOCK] {
            return Some(Firmware::None);
        }
        let about = &data[ABOUT as usize..];
        if data[0] != IMAGE_MARK || about[..4] != ABOUT_MARK {
            return Some(Firmware::Unknown);
        }
        let word = |from: usize, length: usize| text(&about[from..from + length]);
        Some(Firmware::Named {
            version: word(16, 32),
            name: word(48, 32),
            date: word(96, 16),
            tools: word(112, 32),
        })
    }
}

/// The checksum of the bootloader, over the four bytes of the number. It starts
/// with other bits than the common one.
pub(crate) fn choice_sum(count: u32) -> u32 {
    !count.to_le_bytes().iter().fold(0, |sum, &byte| {
        (0..8).fold(sum ^ u32::from(byte), |sum: u32, _| {
            (sum >> 1) ^ ((sum & 1) * 0xEDB8_8320)
        })
    })
}

/// Up to the first zero, and only characters that can be shown.
fn text(data: &[u8]) -> String {
    let end = data.iter().position(|&byte| byte == 0);
    let data = &data[..end.unwrap_or(data.len())];
    let text = String::from_utf8_lossy(data);
    text.chars().filter(|char| !char.is_control()).collect()
}
