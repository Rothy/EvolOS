//! Keeps track of free physical memory. Knows addresses only, never touches them.

use alloc::{vec, vec::Vec};
use evolos_api::PAGE;

use crate::Extent;

pub const LARGE_PAGE: u64 = 2 << 20;
const LARGE_FRAMES: u64 = LARGE_PAGE / PAGE;
/// Many devices can only reach memory below this address.
const DEVICE_LIMIT: u64 = 1 << 32;
/// Bounds the kernel memory that badly scattered objects need.
const MAX_EXTENTS: usize = 4096;

pub struct Frames {
    /// One bit per page, set while the page is free.
    bits: Vec<u64>,
    free: u64,
}

impl Frames {
    /// Manages addresses below `end`. Everything is in use at first.
    pub fn new(end: u64) -> Frames {
        Frames {
            bits: vec![0; end.div_ceil(PAGE * 64) as usize],
            free: 0,
        }
    }

    pub fn free_pages(&self) -> u64 {
        self.free
    }

    fn is_free(&self, frame: u64) -> bool {
        self.bits[(frame / 64) as usize] >> (frame % 64) & 1 != 0
    }

    fn take(&mut self, first: u64, count: u64) {
        for frame in first..first + count {
            assert!(self.is_free(frame), "page is in use");
            self.bits[(frame / 64) as usize] &= !(1 << (frame % 64));
        }
        self.free -= count;
    }

    pub fn release(&mut self, extent: Extent) {
        assert!(extent.address.is_multiple_of(PAGE) && extent.bytes.is_multiple_of(PAGE));
        let first = extent.address / PAGE;
        let count = extent.bytes / PAGE;
        for frame in first..first + count {
            assert!(!self.is_free(frame), "page is already free");
            self.bits[(frame / 64) as usize] |= 1 << (frame % 64);
        }
        self.free += count;
    }

    /// Takes a single page, preferably from an already broken large page.
    pub fn allocate_page(&mut self) -> Option<u64> {
        let partly = self.bits.iter().rposition(|&word| word != 0 && word != !0);
        let word = partly.or_else(|| self.bits.iter().rposition(|&word| word != 0))?;
        let frame = word as u64 * 64 + u64::from(self.bits[word].ilog2());
        self.take(frame, 1);
        Some(frame * PAGE)
    }

    /// Takes large pages from the high end first, then single pages.
    pub fn allocate(&mut self, bytes: u64) -> Option<Vec<Extent>> {
        let mut missing = bytes.div_ceil(PAGE);
        if missing == 0 || missing > self.free {
            return None;
        }
        let mut extents: Vec<Extent> = Vec::new();
        let mut add = |address: u64, bytes: u64| {
            match extents.last_mut() {
                Some(last) if address + bytes == last.address && bytes == LARGE_PAGE => {
                    last.address = address;
                    last.bytes += bytes;
                }
                _ => extents.push(Extent { address, bytes }),
            };
            extents.len() <= MAX_EXTENTS
        };
        let mut fits = true;
        for block in (0..self.bits.len() as u64 * 64 / LARGE_FRAMES).rev() {
            if missing < LARGE_FRAMES || !fits {
                break;
            }
            let words = (block * LARGE_FRAMES / 64) as usize;
            if self.bits[words..words + (LARGE_FRAMES / 64) as usize]
                .iter()
                .all(|&word| word == !0)
            {
                self.take(block * LARGE_FRAMES, LARGE_FRAMES);
                missing -= LARGE_FRAMES;
                fits = add(block * LARGE_PAGE, LARGE_PAGE);
            }
        }
        while missing > 0 && fits {
            let page = self.allocate_page().expect("counted before");
            missing -= 1;
            fits = add(page, PAGE);
        }
        if !fits {
            for extent in extents {
                self.release(extent);
            }
            return None;
        }
        Some(extents)
    }

    /// Takes one contiguous piece from the low end, reachable for every device.
    pub fn allocate_for_device(&mut self, bytes: u64) -> Option<Extent> {
        let count = bytes.div_ceil(PAGE);
        let end = (self.bits.len() as u64 * 64).min(DEVICE_LIMIT / PAGE);
        if count == 0 || count > end {
            return None;
        }
        let mut length = 0;
        for frame in 0..end {
            length = if self.is_free(frame) { length + 1 } else { 0 };
            if length == count {
                let first = frame + 1 - count;
                self.take(first, count);
                return Some(Extent {
                    address: first * PAGE,
                    bytes: count * PAGE,
                });
            }
        }
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn frames(ranges: &[(u64, u64)]) -> Frames {
        let end = ranges.iter().map(|&(_, end)| end).max().unwrap();
        let mut frames = Frames::new(end);
        for &(start, end) in ranges {
            frames.release(Extent {
                address: start,
                bytes: end - start,
            });
        }
        frames
    }

    #[test]
    fn large_requests_use_large_pages() {
        let mut frames = frames(&[(PAGE, 8 * LARGE_PAGE)]);
        let extents = frames.allocate(3 * LARGE_PAGE + 1).unwrap();
        let first = Extent {
            address: 5 * LARGE_PAGE,
            bytes: 3 * LARGE_PAGE,
        };
        assert_eq!(extents[0], first);
        assert_eq!(
            extents.iter().map(|part| part.bytes / PAGE).sum::<u64>(),
            1537
        );
    }

    #[test]
    fn everything_can_be_used_and_returned() {
        let mut frames = frames(&[(PAGE, 5 * PAGE), (9 * PAGE, 700 * PAGE)]);
        let all = frames.free_pages();
        assert_eq!(all, 4 + 691);
        let extents = frames.allocate(all * PAGE).unwrap();
        assert_eq!(frames.free_pages(), 0);
        assert!(frames.allocate_page().is_none());
        for extent in extents {
            frames.release(extent);
        }
        assert_eq!(frames.free_pages(), all);
        assert!(frames.allocate((all + 1) * PAGE).is_none());
        assert_eq!(frames.free_pages(), all);
    }

    #[test]
    fn device_memory_is_contiguous_and_low() {
        let gib = 1 << 30;
        let mut frames = frames(&[(PAGE, 3 * PAGE), (4 * PAGE, 9 * PAGE), (4 * gib, 5 * gib)]);
        let extent = frames.allocate_for_device(3 * PAGE).unwrap();
        assert_eq!((extent.address, extent.bytes), (4 * PAGE, 3 * PAGE));
        assert!(frames.allocate_for_device(3 * PAGE).is_none());
        assert!(frames.allocate_for_device(u64::MAX).is_none());
        assert!(frames.allocate_page().unwrap() >= PAGE);
    }

    #[test]
    fn scattered_memory_is_refused_without_a_leak() {
        let ranges: Vec<(u64, u64)> = (1..2 * MAX_EXTENTS as u64)
            .map(|index| (index * 2 * PAGE, (index * 2 + 1) * PAGE))
            .collect();
        let mut frames = frames(&ranges);
        let before = frames.free_pages();
        assert!(frames.allocate((MAX_EXTENTS as u64 + 10) * PAGE).is_none());
        assert_eq!(frames.free_pages(), before);
        assert!(frames.allocate(100 * PAGE).is_some());
    }

    #[test]
    #[should_panic(expected = "already free")]
    fn freeing_twice_is_noticed() {
        let mut frames = frames(&[(PAGE, 5 * PAGE)]);
        let address = frames.allocate_page().unwrap();
        let extent = Extent {
            address,
            bytes: PAGE,
        };
        frames.release(extent);
        frames.release(extent);
    }
}
