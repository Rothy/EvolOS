//! Unpacks a program for a card. The files are packed with gzip, because every
//! PC has them on its disk and in its memory, also those without such a card.

use alloc::vec::Vec;
use core::iter::once;
use miniz_oxide::inflate::decompress_slice_iter_to_slice;

/// `tools/firmware.py` writes no name and nothing else that would make this
/// longer.
const START: [u8; 4] = [0x1f, 0x8b, 8, 0];
const HEAD: usize = 10;
/// A checksum and the size of the content. The signed list of the version
/// already covers the whole file, so nobody needs the checksum.
const END: usize = 8;
const LARGEST: usize = 2 << 20;

pub fn unpack(file: &[u8]) -> Option<Vec<u8>> {
    let packed = file.strip_prefix(&START)?.get(HEAD - START.len()..)?;
    let (packed, end) = packed.split_at_checked(packed.len().checked_sub(END)?)?;
    let size = u32::from_le_bytes(*end.last_chunk()?) as usize;
    if size > LARGEST {
        return None;
    }
    let mut content = alloc::vec![0; size];
    let written = decompress_slice_iter_to_slice(&mut content, once(packed), false, true);
    (written == Ok(size)).then_some(content)
}

#[cfg(test)]
mod tests {
    use super::*;
    use miniz_oxide::deflate::compress_to_vec;

    fn pack(content: &[u8], size: u32) -> Vec<u8> {
        let packed = compress_to_vec(content, 6);
        [&START[..], &[0; 6], &packed, &[0; 4], &size.to_le_bytes()].concat()
    }

    #[test]
    fn a_file_comes_back_as_it_was() {
        let content: Vec<u8> = (0..100_000_u32)
            .map(|it| (it.wrapping_mul(it) >> 8) as u8)
            .collect();
        assert_eq!(unpack(&pack(&content, 100_000)), Some(content));
        // Written by `gzip.compress` of Python, as in `tools/firmware.py`.
        let python = [
            0x1f, 0x8b, 8, 0, 0, 0, 0, 0, 2, 0xff, 0x4b, 0x4c, 0x4a, 6, 0, 0xc2, 0x41, 0x24, 0x35,
            3, 0, 0, 0,
        ];
        assert_eq!(unpack(&python).as_deref(), Some(&b"abc"[..]));
    }

    #[test]
    fn a_damaged_file_is_refused() {
        let good = pack(&[7; 5000], 5000);
        for length in 0..good.len() {
            assert_eq!(unpack(&good[..length]), None);
        }
        for size in [0, 4999, 5001, LARGEST as u32 + 1, u32::MAX] {
            assert_eq!(unpack(&pack(&[7; 5000], size)), None);
        }
        assert_eq!(unpack(&[7; 5000]), None);
    }
}
