//! Page tables of x86-64 with four levels.
//!
//! All functions expect that physical memory is visible at its own address.

use evolos_api::PAGE;

use crate::{Caching, frames::LARGE_PAGE};

pub const WRITABLE: u64 = 1 << 1;
pub const USER: u64 = 1 << 2;
pub const NOT_EXECUTABLE: u64 = 1 << 63;
const PRESENT: u64 = 1;
const WRITE_THROUGH: u64 = 1 << 3;
const CACHE_DISABLE: u64 = 1 << 4;
const LARGE: u64 = 1 << 7;
const ADDRESS: u64 = 0x000F_FFFF_FFFF_F000;

/// Memory types that the caching bits of a page select, see [`cache_flags`].
/// The first entry is normal, the second write combining, the fourth uncached.
pub const PAGE_ATTRIBUTES: u64 = 0x0007_0106_0007_0106;

pub fn cache_flags(caching: Caching) -> u64 {
    match caching {
        Caching::Normal => 0,
        Caching::WriteCombining => WRITE_THROUGH,
        Caching::Device => WRITE_THROUGH | CACHE_DISABLE,
    }
}

/// Upper bound for the tables that one call of [`map`] can need.
pub fn tables_needed(bytes: u64) -> u64 {
    bytes / LARGE_PAGE + bytes / (LARGE_PAGE * 512) + 8
}

pub(crate) fn slot(table: u64, address: u64, level: u32) -> *mut u64 {
    let index = address >> (12 + 9 * level) & 511;
    (table as *mut u64).wrapping_add(index as usize)
}

/// Maps `bytes` from `address` to `physical`. All three are multiples of the
/// page size. Large pages are used where both addresses allow it.
///
/// # Safety
/// `root` must be a valid page table and `new_table` must return zeroed pages
/// that nobody else uses.
pub unsafe fn map(
    root: u64,
    mut address: u64,
    mut physical: u64,
    bytes: u64,
    flags: u64,
    new_table: &mut dyn FnMut() -> u64,
) {
    assert!((address | physical | bytes).is_multiple_of(PAGE));
    let end = address + bytes;
    while address < end {
        let large = (address | physical).is_multiple_of(LARGE_PAGE) && end - address >= LARGE_PAGE;
        let last_level = if large { 1 } else { 0 };
        let mut table = root;
        for level in (last_level + 1..4).rev() {
            let entry = slot(table, address, level);
            // SAFETY: The entry lies in a table of this tree.
            unsafe {
                if *entry == 0 {
                    *entry = new_table() | PRESENT | WRITABLE | flags & USER;
                }
                assert!(*entry & LARGE == 0, "already mapped as a large page");
                table = *entry & ADDRESS;
            }
        }
        let entry = slot(table, address, last_level);
        // SAFETY: As above.
        unsafe {
            assert!(*entry == 0, "already mapped");
            *entry = physical | flags | PRESENT | if large { LARGE } else { 0 };
        }
        let step = if large { LARGE_PAGE } else { PAGE };
        address += step;
        physical += step;
    }
}

/// Where a cell sees normal memory at `address`. Device memory does not count,
/// because reading it can have effects.
///
/// # Safety
/// `root` must be a valid page table.
pub unsafe fn translate(root: u64, address: u64, writable: bool) -> Option<u64> {
    let needed = PRESENT | USER | if writable { WRITABLE } else { 0 };
    let mut table = root;
    for level in (0..4).rev() {
        // SAFETY: The entry lies in a table of this tree.
        let entry = unsafe { *slot(table, address, level) };
        if entry & needed != needed {
            return None;
        }
        if level == 0 || level == 1 && entry & LARGE != 0 {
            if entry & (WRITE_THROUGH | CACHE_DISABLE) != 0 {
                return None;
            }
            let offset = (PAGE << (9 * level)) - 1;
            return Some(entry & ADDRESS & !offset | address & offset);
        }
        table = entry & ADDRESS;
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::alloc::{Layout, alloc_zeroed};

    const BASE: u64 = 0x80_0000_0000;

    /// Test memory is never freed, the tables stay valid for the whole test.
    fn new_table() -> u64 {
        let layout = Layout::from_size_align(PAGE as usize, PAGE as usize).unwrap();
        // SAFETY: The layout is not empty.
        unsafe { alloc_zeroed(layout) as u64 }
    }

    fn look(root: u64, address: u64, writable: bool) -> Option<u64> {
        // SAFETY: Every test builds its tree with `map`.
        unsafe { translate(root, address, writable) }
    }

    fn put(root: u64, address: u64, physical: u64, bytes: u64, flags: u64) -> u64 {
        let mut tables = 0;
        // SAFETY: The tables are zeroed and not shared.
        unsafe {
            map(root, address, physical, bytes, flags, &mut || {
                tables += 1;
                new_table()
            });
        }
        assert!(tables <= tables_needed(bytes));
        tables
    }

    #[test]
    fn small_and_large_pages_translate() {
        let root = new_table();
        let bytes = LARGE_PAGE + 3 * PAGE;
        let tables = put(root, BASE, 0x4000_0000, bytes, USER | WRITABLE);
        assert_eq!(tables, 3);
        for offset in [0, 5, PAGE, LARGE_PAGE - 1, LARGE_PAGE, bytes - 1] {
            assert_eq!(look(root, BASE + offset, true), Some(0x4000_0000 + offset));
        }
        assert_eq!(look(root, BASE + bytes, false), None);
        assert_eq!(look(root, BASE - 1, false), None);
        assert_eq!(look(root, 0, false), None);
    }

    #[test]
    fn different_alignment_uses_small_pages() {
        let root = new_table();
        let bytes = 2 * LARGE_PAGE;
        put(root, BASE + PAGE, 0x4000_0000, bytes, USER);
        assert_eq!(
            look(root, BASE + PAGE + bytes - 1, false),
            Some(0x4000_0000 + bytes - 1)
        );
        assert_eq!(look(root, BASE + PAGE, true), None);
    }

    #[test]
    fn kernel_and_device_pages_are_invisible() {
        let root = new_table();
        let device = cache_flags(Caching::Device);
        put(root, 0, 0x1000, PAGE, WRITABLE);
        put(root, BASE, 0x2000, PAGE, USER | WRITABLE | device);
        put(
            root,
            BASE + LARGE_PAGE,
            0,
            LARGE_PAGE,
            USER | WRITABLE | device,
        );
        for address in [0, BASE, BASE + LARGE_PAGE] {
            assert_eq!(look(root, address, false), None);
        }
    }

    #[test]
    #[should_panic(expected = "already mapped")]
    fn nothing_is_mapped_twice() {
        let root = new_table();
        put(root, BASE, 0x1000, PAGE, USER);
        put(root, BASE, 0x2000, PAGE, USER);
    }
}
