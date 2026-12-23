//! Reads cell programs: ELF files for x86-64 that are linked to a fixed address.

use alloc::vec::Vec;
use core::ops::Range;
use evolos_api::PAGE;

/// Normal programs have about ten.
const MAX_HEADERS: u64 = 64;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Segment<'a> {
    pub address: u64,
    /// Bytes in memory. What `data` does not cover is zero.
    pub bytes: u64,
    pub data: &'a [u8],
    pub writable: bool,
    pub executable: bool,
}

pub struct Program<'a> {
    pub entry: u64,
    pub segments: Vec<Segment<'a>>,
}

fn number<const N: usize>(file: &[u8], offset: u64) -> Option<[u8; N]> {
    let start = usize::try_from(offset).ok()?;
    file.get(start..start.checked_add(N)?)?.try_into().ok()
}

fn u16_at(file: &[u8], offset: u64) -> Option<u16> {
    number(file, offset).map(u16::from_le_bytes)
}

fn u32_at(file: &[u8], offset: u64) -> Option<u32> {
    number(file, offset).map(u32::from_le_bytes)
}

fn u64_at(file: &[u8], offset: u64) -> Option<u64> {
    number(file, offset).map(u64::from_le_bytes)
}

/// Accepts only programs that lie completely between `start` and `end`, whose
/// parts do not share a page and are never both writable and executable.
pub fn parse(file: &[u8], start: u64, end: u64) -> Option<Program<'_>> {
    const EXECUTABLE_FILE: u16 = 2;
    const X86_64: u16 = 62;
    const LOAD: u32 = 1;
    const DYNAMIC: u32 = 2;
    const INTERPRETER: u32 = 3;
    const THREAD_LOCAL: u32 = 7;
    /// Constants with addresses in them. Nothing here fills them in at the
    /// start, so they never have to be writable.
    const READ_ONLY: u32 = 0x6474_E552;

    if !file.starts_with(b"\x7fELF\x02\x01\x01")
        || u16_at(file, 16)? != EXECUTABLE_FILE
        || u16_at(file, 18)? != X86_64
    {
        return None;
    }
    let entry = u64_at(file, 24)?;
    let table = u64_at(file, 32)?;
    let entry_size = u64::from(u16_at(file, 54)?);
    let count = u64::from(u16_at(file, 56)?);
    if count > MAX_HEADERS {
        return None;
    }

    let mut segments: Vec<Segment> = Vec::new();
    let mut read_only = Vec::new();
    let mut free_from = start;
    for index in 0..count {
        let header = table.checked_add(index * entry_size)?;
        match u32_at(file, header)? {
            LOAD => {}
            READ_ONLY => {
                let address = u64_at(file, header.checked_add(16)?)?;
                let bytes = u64_at(file, header.checked_add(40)?)?;
                read_only.push(address..address.checked_add(bytes)?);
                continue;
            }
            // These would need work that nobody does here.
            DYNAMIC | INTERPRETER | THREAD_LOCAL => return None,
            _ => continue,
        }
        let flags = u32_at(file, header.checked_add(4)?)?;
        let offset = usize::try_from(u64_at(file, header.checked_add(8)?)?).ok()?;
        let address = u64_at(file, header.checked_add(16)?)?;
        let in_file = u64_at(file, header.checked_add(32)?)?;
        let bytes = u64_at(file, header.checked_add(40)?)?;
        if bytes == 0 {
            continue;
        }
        let last = address.checked_add(bytes)?;
        let writable = flags & 2 != 0;
        let executable = flags & 1 != 0;
        if address & !(PAGE - 1) < free_from
            || last > end
            || in_file > bytes
            || writable && executable
        {
            return None;
        }
        free_from = last.checked_next_multiple_of(PAGE)?;
        segments.push(Segment {
            address,
            bytes,
            data: file.get(offset..offset.checked_add(usize::try_from(in_file).ok()?)?)?,
            writable,
            executable,
        });
    }
    for segment in &mut segments {
        let last = segment.address + segment.bytes;
        let covered = |range: &Range<u64>| range.start <= segment.address && last <= range.end;
        if read_only.iter().any(covered) {
            segment.writable = false;
        }
    }
    segments
        .iter()
        .any(|part| part.executable && (part.address..part.address + part.bytes).contains(&entry))
        .then_some(Program { entry, segments })
}

#[cfg(test)]
mod tests {
    use super::*;

    const START: u64 = 0x10_0000;
    const END: u64 = 0x20_0000;

    #[derive(Clone, Copy)]
    struct Part {
        kind: u32,
        flags: u32,
        address: u64,
        in_file: u64,
        bytes: u64,
    }

    const CODE: Part = Part {
        kind: 1,
        flags: 5,
        address: START,
        in_file: 4,
        bytes: 4,
    };
    const DATA: Part = Part {
        kind: 1,
        flags: 6,
        address: START + 0x2000,
        in_file: 2,
        bytes: 0x3000,
    };

    fn at(part: Part, address: u64) -> Part {
        Part { address, ..part }
    }

    fn file(entry: u64, parts: &[Part]) -> Vec<u8> {
        let mut file = b"\x7fELF\x02\x01\x01".to_vec();
        file.resize(16, 0);
        file.extend(2u16.to_le_bytes());
        file.extend(62u16.to_le_bytes());
        file.extend(1u32.to_le_bytes());
        file.extend(entry.to_le_bytes());
        file.extend(64u64.to_le_bytes());
        file.resize(54, 0);
        file.extend(56u16.to_le_bytes());
        file.extend((parts.len() as u16).to_le_bytes());
        file.resize(64, 0);
        for part in parts {
            file.extend(part.kind.to_le_bytes());
            file.extend(part.flags.to_le_bytes());
            // The content is the start of the file itself.
            for number in [0, part.address, 0, part.in_file, part.bytes, PAGE] {
                file.extend(number.to_le_bytes());
            }
        }
        file
    }

    #[test]
    fn a_normal_program_is_accepted() {
        let file = file(START + 1, &[CODE, DATA]);
        let program = parse(&file, START, END).unwrap();
        assert_eq!(program.entry, START + 1);
        assert_eq!(program.segments.len(), 2);
        assert_eq!(program.segments[0].data, b"\x7fELF");
        assert!(program.segments[0].executable && !program.segments[0].writable);
        assert_eq!(program.segments[1].bytes, 0x3000);
        assert_eq!(program.segments[1].data.len(), 2);
    }

    #[test]
    fn constants_with_addresses_are_not_writable() {
        let constants = Part {
            kind: 0x6474_E552,
            ..DATA
        };
        for (bytes, writable) in [(DATA.bytes, false), (DATA.bytes - 1, true)] {
            let file = file(START, &[CODE, DATA, Part { bytes, ..constants }]);
            let program = parse(&file, START, END).unwrap();
            assert_eq!(program.segments[1].writable, writable);
        }
    }

    #[test]
    fn dangerous_programs_are_rejected() {
        let writable_code = Part { flags: 7, ..CODE };
        let dynamic = Part { kind: 2, ..DATA };
        let too_much_content = Part { in_file: 5, ..CODE };
        let beyond_the_file = Part {
            in_file: 9999,
            bytes: 9999,
            ..CODE
        };
        let many = [Part { kind: 4, ..DATA }; MAX_HEADERS as usize];
        let too_many = [&[CODE][..], &many].concat();
        let cases: [(&str, u64, &[Part]); 11] = [
            ("too many parts", START, &too_many),
            ("entry outside", START + 4, &[CODE]),
            ("entry in data", START + 0x2000, &[CODE, DATA]),
            ("writable code", START, &[writable_code]),
            ("dynamic", START, &[CODE, dynamic]),
            ("below the window", 0x1000, &[at(CODE, 0x1000)]),
            ("above the window", START, &[CODE, at(DATA, END - 1)]),
            ("wraps around", START, &[CODE, at(DATA, u64::MAX - 1)]),
            ("shared page", START, &[CODE, at(DATA, START + 8)]),
            ("more content than memory", START, &[too_much_content]),
            ("content beyond the file", START, &[beyond_the_file]),
        ];
        for (name, entry, parts) in cases {
            assert!(parse(&file(entry, parts), START, END).is_none(), "{name}");
        }
    }

    #[test]
    fn damaged_files_never_panic() {
        let good = file(START, &[CODE, DATA]);
        for length in 0..good.len() {
            let _ = parse(&good[..length], START, END);
        }
        for index in 0..good.len() {
            for value in [0, 1, 0x7F, 0x80, 0xFF] {
                let mut damaged = good.clone();
                damaged[index] = value;
                let _ = parse(&damaged, START, END);
            }
        }
    }
}
