//! Talks to the program that every chip of Espressif has from the factory.

use alloc::vec::Vec;
use core::time::Duration;

use crate::{chip::Spi, line::Line};

const END: u8 = 0xC0;
const ESCAPE: u8 = 0xDB;
const ESCAPED_END: u8 = 0xDC;
const ESCAPED_ESCAPE: u8 = 0xDD;

const BEGIN_WRITE: u8 = 0x02;
const WRITE_MEMORY: u8 = 0x03;
const SYNC: u8 = 0x08;
const WRITE_REGISTER: u8 = 0x09;
const READ_REGISTER: u8 = 0x0A;
const DESCRIBE_MEMORY: u8 = 0x0B;
const ATTACH_MEMORY: u8 = 0x0D;
const READ_MEMORY: u8 = 0x0E;
const CHANGE_SPEED: u8 = 0x0F;
const SUM: u8 = 0x13;
const SECURITY: u8 = 0x14;

/// The most the chip reads at once.
pub(crate) const BLOCK: usize = 64;
/// The most the chip writes at once.
pub(crate) const WRITE_BLOCK: usize = 0x400;
/// Longer than any answer here.
const MAX_PACKET: usize = 256;
const ANSWER: Duration = Duration::from_millis(500);
/// Erasing and adding up take longer. This is enough for [`crate::PIECE`].
const LONG_ANSWER: Duration = Duration::from_secs(10);
const SYNC_ANSWER: Duration = Duration::from_millis(100);

pub(crate) struct Rom<'a> {
    pub line: &'a Line,
}

struct Answer {
    value: u32,
    data: Vec<u8>,
}

pub(crate) struct Security {
    pub flags: u32,
    pub encryption: u8,
    /// Older chips do not tell it.
    pub chip: Option<u32>,
}

impl Security {
    /// The chip then refuses nearly everything.
    pub const LOCKED: u32 = 1 << 2;
    pub const ONLY_SIGNED: u32 = 1;
}

impl Rom<'_> {
    /// Starts the chip for commands. Returns whether it answers.
    pub async fn arrive(&self, inside: bool) -> bool {
        for _ in 0..3 {
            self.enter(inside).await;
            if self.sync().await {
                return true;
            }
        }
        false
    }

    /// Starts the chip so that it waits for commands. `inside` is for the USB
    /// connection inside a chip.
    async fn enter(&self, inside: bool) {
        const STEP: Duration = Duration::from_millis(100);
        const LET_GO: Duration = Duration::from_millis(50);
        let line = self.line;
        if inside {
            line.lines(false, false);
            line.sleep(STEP).await;
            line.lines(true, false);
            line.sleep(STEP).await;
            // Never both off in between, that would start it normally.
            line.lines(true, true);
            line.lines(false, true);
            line.sleep(STEP).await;
        } else {
            line.lines(false, true);
            line.sleep(STEP).await;
            line.lines(true, false);
            line.sleep(LET_GO).await;
        }
        line.lines(false, false);
    }

    /// Starts the chip normally again.
    pub async fn leave(&self) {
        self.line.lines(false, true);
        self.line.sleep(Duration::from_millis(200)).await;
        self.line.lines(false, false);
    }

    pub async fn sync(&self) -> bool {
        let mut data = [0x55; 36];
        data[..4].copy_from_slice(&[0x07, 0x07, 0x12, 0x20]);
        for _ in 0..5 {
            self.line.forget();
            if self.ask(SYNC, &data, SYNC_ANSWER).await.is_some() {
                // It answers several times.
                self.line.sleep(SYNC_ANSWER).await;
                self.line.forget();
                return true;
            }
        }
        false
    }

    pub async fn security(&self) -> Option<Security> {
        let answer = self.ask(SECURITY, &[], ANSWER).await?;
        let word = |at: usize| Some(u32::from_le_bytes(*answer.data.get(at..)?.first_chunk()?));
        // Four bytes at the end say whether it worked.
        let chip = word(12).filter(|_| answer.data.len() >= 22);
        Some(Security {
            flags: word(0)?,
            encryption: *answer.data.get(4)?,
            chip,
        })
    }

    pub async fn register(&self, address: u32) -> Option<u32> {
        let address = address.to_le_bytes();
        let answer = self.ask(READ_REGISTER, &address, ANSWER).await?;
        Some(answer.value)
    }

    /// Only for registers that send a command to the memory or stop a watchdog.
    pub async fn set_register(&self, address: u32, value: u32) -> Option<()> {
        let words = [address, value, u32::MAX, 0];
        self.ask(WRITE_REGISTER, &bytes(&words), ANSWER).await?;
        Some(())
    }

    /// Before anything about the memory.
    pub async fn attach_memory(&self) -> Option<()> {
        self.ask(ATTACH_MEMORY, &[0; 8], ANSWER).await?;
        Some(())
    }

    pub async fn memory(&self, start: u32) -> Option<[u8; BLOCK]> {
        let words = [start, BLOCK as u32];
        let answer = self.ask(READ_MEMORY, &bytes(&words), ANSWER).await?;
        answer.data.first_chunk().copied()
    }

    /// Before anything is written.
    pub async fn describe_memory(&self, size: u32) -> Option<()> {
        const NUMBER: u32 = 0;
        const LARGE_BLOCK: u32 = 64 << 10;
        const SECTOR: u32 = 4 << 10;
        const PAGE: u32 = 256;
        const STATUS: u32 = 0xFFFF;
        let words = [NUMBER, size, LARGE_BLOCK, SECTOR, PAGE, STATUS];
        self.ask(DESCRIBE_MEMORY, &bytes(&words), ANSWER).await?;
        Some(())
    }

    /// The MD5 of a part of the memory, as the chip reads it.
    pub async fn sum(&self, start: u32, length: u32) -> Option<[u8; 16]> {
        let words = [start, length, 0, 0];
        let answer = self.ask(SUM, &bytes(&words), LONG_ANSWER).await?;
        let mut sum = [0; 16];
        for (byte, digits) in sum.iter_mut().zip(answer.data.as_chunks::<2>().0) {
            *byte = u8::from_str_radix(str::from_utf8(digits).ok()?, 16).ok()?;
        }
        Some(sum)
    }

    /// Erases as much as the data is long and writes it. Whoever calls it checks
    /// the result. `is_first` is for the first ESP32, which knows no encryption
    /// here.
    pub async fn write(&self, start: u32, data: &[u8], is_first: bool) -> Option<()> {
        // What is erased has this value already.
        let used = data.iter().rposition(|&byte| byte != 0xFF);
        let count = used.map_or(1, |last| last / WRITE_BLOCK + 1);
        let words = [
            data.len() as u32,
            count as u32,
            WRITE_BLOCK as u32,
            start,
            0,
        ];
        let words = &words[..if is_first { 4 } else { 5 }];
        self.ask(BEGIN_WRITE, &bytes(words), LONG_ANSWER).await?;
        for (number, block) in data.chunks(WRITE_BLOCK).take(count).enumerate() {
            let mut request = bytes(&[block.len() as u32, number as u32, 0, 0]);
            request.extend(block);
            let sum = block.iter().fold(0xEF, |sum, byte| sum ^ byte);
            self.ask_with(WRITE_MEMORY, &request, sum, LONG_ANSWER)
                .await?;
        }
        Some(())
    }

    /// Changes the speed of both ends. `wish` is what the chip has to be told.
    pub async fn change_speed(&self, wish: u32, speed: u32) -> bool {
        const SETTLE: Duration = Duration::from_millis(50);
        if self
            .ask(CHANGE_SPEED, &bytes(&[wish, 0]), ANSWER)
            .await
            .is_none()
        {
            return false;
        }
        self.line.speed(speed);
        self.line.sleep(SETTLE).await;
        self.sync().await
    }

    /// The memory tells its maker, type and size.
    pub async fn memory_size(&self, spi: &Spi) -> Option<u32> {
        const OWN_COMMAND: u32 = 1 << 31;
        const RECEIVE: u32 = 1 << 28;
        const EIGHT_BITS: u32 = 7 << 28;
        const WHO_ARE_YOU: u32 = 0x9F;
        const START: u32 = 1 << 18;
        const ANSWER_BITS: u32 = 24;
        let user = spi.base + spi.user;
        let before = [self.register(user).await?, self.register(user + 8).await?];
        self.set_register(user + 16, ANSWER_BITS - 1).await?;
        self.set_register(user, OWN_COMMAND | RECEIVE).await?;
        self.set_register(user + 8, EIGHT_BITS | WHO_ARE_YOU)
            .await?;
        self.set_register(spi.base + spi.data, 0).await?;
        self.set_register(spi.base, START).await?;
        let mut tries = 0;
        while self.register(spi.base).await? & START != 0 {
            tries += 1;
            if tries == 10 {
                return None;
            }
        }
        let answer = self.register(spi.base + spi.data).await?;
        self.set_register(user, before[0]).await?;
        self.set_register(user + 8, before[1]).await?;
        match answer >> 16 & 0xFF {
            // Two to the power of it, in bytes.
            size @ 0x12..=0x1C => Some(1 << size),
            // Newer ones count on from another number.
            size @ 0x20..=0x22 => Some(1 << (size - 0x20 + 0x1A)),
            size @ 0x32..=0x3A => Some(1 << (size - 0x20)),
            _ => None,
        }
    }

    async fn ask(&self, command: u8, data: &[u8], patience: Duration) -> Option<Answer> {
        self.ask_with(command, data, 0, patience).await
    }

    async fn ask_with(
        &self,
        command: u8,
        data: &[u8],
        sum: u8,
        patience: Duration,
    ) -> Option<Answer> {
        let mut plain = Vec::from([0, command]);
        plain.extend((data.len() as u16).to_le_bytes());
        plain.extend([sum, 0, 0, 0]);
        plain.extend(data);
        let mut packet = Vec::from([END]);
        for byte in plain {
            match byte {
                END => packet.extend([ESCAPE, ESCAPED_END]),
                ESCAPE => packet.extend([ESCAPE, ESCAPED_ESCAPE]),
                other => packet.push(other),
            }
        }
        packet.push(END);
        self.line.send(packet);
        let end = self.line.now.get() + patience;
        loop {
            let packet = self.packet(end).await?;
            let [1, answered, _, _, value @ .., _, _] = &packet[..] else {
                continue;
            };
            let Some((value, _)) = value.split_first_chunk() else {
                continue;
            };
            if *answered != command {
                continue;
            }
            let data = packet[8..].to_vec();
            // Two or four bytes at the end. The first one is zero if it worked.
            let status = match (command, data.len()) {
                (SUM, 33..) => data.get(32),
                (READ_MEMORY, _) => data.get(BLOCK).or(data.first()),
                (SECURITY, 22..) => data.get(20),
                (SECURITY, 14..) => data.get(12),
                _ => data.first(),
            };
            return (status == Some(&0)).then_some(Answer {
                value: u32::from_le_bytes(*value),
                data,
            });
        }
    }

    /// The next whole packet. Everything between packets is dropped.
    async fn packet(&self, end: Duration) -> Option<Vec<u8>> {
        let mut packet = Vec::new();
        let mut inside = false;
        loop {
            let byte = match self.line.byte(end).await? {
                END if inside && !packet.is_empty() => return Some(packet),
                END => {
                    inside = true;
                    continue;
                }
                _ if !inside => continue,
                ESCAPE => match self.line.byte(end).await? {
                    ESCAPED_END => END,
                    ESCAPED_ESCAPE => ESCAPE,
                    _ => {
                        packet.clear();
                        inside = false;
                        continue;
                    }
                },
                other => other,
            };
            if packet.len() == MAX_PACKET {
                packet.clear();
                inside = false;
                continue;
            }
            packet.push(byte);
        }
    }
}

fn bytes(words: &[u32]) -> Vec<u8> {
    words.iter().flat_map(|word| word.to_le_bytes()).collect()
}
