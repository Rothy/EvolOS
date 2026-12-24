//! What sticks and disks understand: SCSI commands, each between a wrapper and
//! a status.

use alloc::{string::String, vec::Vec};
use evolos_protocol::MANY_BLOCKS;

/// The only size of a block this driver knows.
pub const BLOCK: usize = 512;

pub const WRAPPER: usize = 31;
pub const STATUS: usize = 13;

/// A command with the bytes that move with it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Command {
    code: [u8; 10],
    code_length: u8,
    pub length: u32,
    pub to_the_pc: bool,
    /// Fewer bytes are a failure.
    is_exact: bool,
}

impl Command {
    const fn new(code: [u8; 10], code_length: u8, length: u32, to_the_pc: bool) -> Command {
        Command {
            code,
            code_length,
            length,
            to_the_pc,
            is_exact: false,
        }
    }

    pub const TEST_READY: Command = Command::new([0; 10], 6, 0, false);
    pub const SENSE: Command = Command::new([0x03, 0, 0, 0, 18, 0, 0, 0, 0, 0], 6, 18, true);
    pub const INQUIRY: Command = Command::new([0x12, 0, 0, 0, 36, 0, 0, 0, 0, 0], 6, 36, true);
    pub const CAPACITY: Command = Command::new([0x25, 0, 0, 0, 0, 0, 0, 0, 0, 0], 10, 8, true);
    /// Everything written so far shall survive a power cut.
    pub const FLUSH: Command = Command::new([0x35, 0, 0, 0, 0, 0, 0, 0, 0, 0], 10, 0, false);

    /// Reads this many blocks in a row.
    pub const fn read(block: u32, count: u16) -> Command {
        Command::blocks(0x28, block, count, true)
    }

    pub const fn write(block: u32, count: u16) -> Command {
        Command::blocks(0x2A, block, count, false)
    }

    const fn blocks(operation: u8, block: u32, count: u16, to_the_pc: bool) -> Command {
        let [a, b, c, d] = block.to_be_bytes();
        let [high, low] = count.to_be_bytes();
        let code = [operation, 0, a, b, c, d, 0, high, low, 0];
        Command {
            is_exact: true,
            ..Command::new(code, 10, count as u32 * BLOCK as u32, to_the_pc)
        }
    }

    /// The device repeats the tag in its status.
    pub fn wrap(&self, tag: u32) -> [u8; WRAPPER] {
        let mut wrapper = [0; WRAPPER];
        wrapper[..4].copy_from_slice(b"USBC");
        wrapper[4..8].copy_from_slice(&tag.to_le_bytes());
        wrapper[8..12].copy_from_slice(&self.length.to_le_bytes());
        wrapper[12] = if self.to_the_pc { 0x80 } else { 0 };
        wrapper[14] = self.code_length;
        wrapper[15..25].copy_from_slice(&self.code);
        wrapper
    }
}

/// Checks a wish for blocks of a disk with this many.
pub fn range(block: u64, count: u32, blocks: u64) -> Option<(u32, u16)> {
    let end = block.checked_add(count.into())?;
    if count == 0 || count as usize > MANY_BLOCKS || end > blocks {
        return None;
    }
    Some((block.try_into().ok()?, count.try_into().ok()?))
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Outcome {
    Passed,
    /// [`Command::SENSE`] tells why.
    Failed,
    /// PC and device do not agree any more, so the device has to start over.
    Broken,
}

/// Reads the status of a command that moved this many bytes.
pub fn outcome(status: &[u8], tag: u32, command: &Command, moved: u32) -> Outcome {
    let word = |place: usize| -> Option<u32> {
        let bytes = status.get(place..place + 4)?;
        Some(u32::from_le_bytes(bytes.try_into().ok()?))
    };
    if status.len() != STATUS || !status.starts_with(b"USBS") || word(4) != Some(tag) {
        return Outcome::Broken;
    }
    let is_complete = word(8) == Some(0) && moved == command.length;
    match status[12] {
        0 if is_complete => Outcome::Passed,
        0 if command.to_the_pc && !command.is_exact => Outcome::Passed,
        0 | 1 => Outcome::Failed,
        _ => Outcome::Broken,
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Trouble {
    /// Goes away by itself.
    NotReady,
    NoMedium,
    /// Something changed. The next try works.
    Attention,
    UnknownCommand,
    Other(u8),
}

/// Reads the answer to [`Command::SENSE`].
pub fn trouble(sense: &[u8]) -> Trouble {
    const NOT_READY: u8 = 2;
    const ILLEGAL_REQUEST: u8 = 5;
    const UNIT_ATTENTION: u8 = 6;
    const NO_MEDIUM: u8 = 0x3A;
    let (Some(key), Some(detail)) = (sense.get(2), sense.get(12)) else {
        return Trouble::Other(0);
    };
    match key & 15 {
        NOT_READY if *detail == NO_MEDIUM => Trouble::NoMedium,
        NOT_READY => Trouble::NotReady,
        ILLEGAL_REQUEST => Trouble::UnknownCommand,
        UNIT_ATTENTION => Trouble::Attention,
        key => Trouble::Other(key),
    }
}

/// Reads the answer to [`Command::INQUIRY`]: the name of the device, or `None`
/// if it is no disk.
pub fn name(inquiry: &[u8]) -> Option<String> {
    let kind = *inquiry.first()?;
    if kind != 0 {
        return None;
    }
    let text = |from: usize, to: usize| -> String {
        let bytes = inquiry.get(from..to).unwrap_or_default();
        let printable = |byte: &u8| (b' '..=b'~').contains(byte);
        let kept: Vec<u8> = bytes.iter().copied().filter(printable).collect();
        String::from_utf8_lossy(&kept).trim().into()
    };
    let (maker, product) = (text(8, 16), text(16, 32));
    let whole = alloc::format!("{maker} {product}");
    Some(match whole.trim() {
        "" => "USB stick".into(),
        name => name.into(),
    })
}

/// Reads the answer to [`Command::CAPACITY`]: the number of blocks, or `None`
/// if this driver cannot use them.
pub fn blocks(capacity: &[u8]) -> Option<u64> {
    let &[a, b, c, d, e, f, g, h] = capacity else {
        return None;
    };
    let last = u32::from_be_bytes([a, b, c, d]);
    let size = u32::from_be_bytes([e, f, g, h]);
    // The highest number says that there are more blocks than fit into it.
    (size == BLOCK as u32 && last != u32::MAX).then(|| u64::from(last) + 1)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_command_is_wrapped() {
        let wrapper = Command::read(0x0102_0304, 1).wrap(0x0A0B_0C0D);
        let mut expected = [0; WRAPPER];
        expected[..15].copy_from_slice(&[
            0x55, 0x53, 0x42, 0x43, 0x0D, 0x0C, 0x0B, 0x0A, 0, 2, 0, 0, 0x80, 0, 10,
        ]);
        expected[15..25].copy_from_slice(&[0x28, 0, 1, 2, 3, 4, 0, 0, 1, 0]);
        assert_eq!(wrapper, expected);
        let wrapper = Command::write(5, 0x0180).wrap(1);
        assert_eq!((wrapper[12], wrapper[15], wrapper[20]), (0, 0x2A, 5));
        assert_eq!(wrapper[8..12], [0, 0, 3, 0]);
        assert_eq!(wrapper[22..24], [1, 0x80]);
    }

    #[test]
    fn only_blocks_of_the_disk_are_used() {
        const LARGE: u64 = 1 << 32;
        assert_eq!(range(0, 1, 100), Some((0, 1)));
        assert_eq!(range(99, 1, 100), Some((99, 1)));
        assert_eq!(range(LARGE - 128, 128, LARGE), Some((u32::MAX - 127, 128)));
        for (block, count) in [
            (0, 0),
            (100, 1),
            (99, 2),
            (0, 129),
            (0, u32::MAX),
            (u64::MAX, 1),
            (LARGE, 1),
        ] {
            assert_eq!(range(block, count, 100), None, "{block} {count}");
        }
        assert_eq!(range(0, 1, 0), None);
        assert_eq!(range(LARGE, 1, u64::MAX), None);
        assert_eq!(range(0, 129, LARGE), None);
    }

    fn status(tag: u32, rest: u32, code: u8) -> Vec<u8> {
        let mut status = b"USBS".to_vec();
        status.extend(tag.to_le_bytes());
        status.extend(rest.to_le_bytes());
        status.push(code);
        status
    }

    #[test]
    fn only_a_matching_status_counts() {
        let write = Command::write(0, 1);
        assert_eq!(outcome(&status(7, 0, 0), 7, &write, 512), Outcome::Passed);
        assert_eq!(outcome(&status(7, 0, 1), 7, &write, 512), Outcome::Failed);
        assert_eq!(outcome(&status(7, 0, 2), 7, &write, 512), Outcome::Broken);
        assert_eq!(outcome(&status(6, 0, 0), 7, &write, 512), Outcome::Broken);
        assert_eq!(
            outcome(&status(7, 0, 0)[..12], 7, &write, 512),
            Outcome::Broken
        );
        assert_eq!(outcome(&[0; STATUS], 0, &write, 512), Outcome::Broken);
    }

    #[test]
    fn half_a_block_is_a_failure() {
        let ends = |command: &Command, rest, moved| outcome(&status(1, rest, 0), 1, command, moved);
        assert_eq!(ends(&Command::write(0, 1), 256, 512), Outcome::Failed);
        assert_eq!(ends(&Command::read(0, 1), 0, 100), Outcome::Failed);
        assert_eq!(ends(&Command::read(0, 128), 0, 65536), Outcome::Passed);
        assert_eq!(ends(&Command::read(0, 128), 512, 65024), Outcome::Failed);
        assert_eq!(ends(&Command::write(0, 128), 512, 65536), Outcome::Failed);
        assert_eq!(ends(&Command::SENSE, 4, 14), Outcome::Passed);
    }

    #[test]
    fn troubles_are_told_apart() {
        let sense = |key: u8, detail: u8| {
            let mut sense = [0; 18];
            (sense[0], sense[2], sense[12]) = (0x70, key, detail);
            trouble(&sense)
        };
        assert_eq!(sense(2, 4), Trouble::NotReady);
        assert_eq!(sense(2, 0x3A), Trouble::NoMedium);
        assert_eq!(sense(5, 0x20), Trouble::UnknownCommand);
        assert_eq!(sense(6, 0x29), Trouble::Attention);
        assert_eq!(sense(7, 0x27), Trouble::Other(7));
        assert_eq!(trouble(&[]), Trouble::Other(0));
    }

    #[test]
    fn a_disk_tells_its_name() {
        let mut inquiry = [0; 36];
        inquiry[8..32].copy_from_slice(b"SanDisk Ultra\x07 Fit      ");
        assert_eq!(name(&inquiry).as_deref(), Some("SanDisk Ultra Fit"));
        inquiry[8..32].fill(0);
        assert_eq!(name(&inquiry).as_deref(), Some("USB stick"));
        inquiry[0] = 5;
        assert_eq!(name(&inquiry), None, "a CD");
        assert_eq!(name(&[]), None);
    }

    #[test]
    fn only_blocks_of_512_bytes_count() {
        assert_eq!(blocks(&[0, 0, 0, 9, 0, 0, 2, 0]), Some(10));
        assert_eq!(blocks(&[0, 0, 0, 9, 0, 0, 16, 0]), None);
        assert_eq!(blocks(&[255, 255, 255, 255, 0, 0, 2, 0]), None);
        assert_eq!(blocks(&[0; 7]), None);
    }
}
