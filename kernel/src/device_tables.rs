//! The tables in which VT-d looks up what memory a device reaches. A device
//! without an entry reaches nothing.
//!
//! All functions expect that physical memory is visible at its own address.

use alloc::vec::Vec;
use evolos_api::PAGE;

use crate::{Extent, paging::slot};

const PRESENT: u64 = 1;
const READ_WRITE: u64 = 3;
const ADDRESS: u64 = 0x000F_FFFF_FFFF_F000;

/// Returns a zeroed page that nobody else uses.
pub type NewPage<'a> = &'a mut dyn FnMut() -> Option<u64>;

struct Domain {
    table: u64,
    /// The pages of the table.
    pages: Vec<u64>,
    devices: Vec<u16>,
}

/// Memory is always reached at its own address. What is changed here counts for
/// devices as soon as the units have forgotten the old state.
pub struct DeviceTables {
    root: u64,
    levels: u32,
    /// By their number, which starts at 1. Some units keep 0 for themselves.
    domains: Vec<Option<Domain>>,
    /// Is told the address and the bytes of everything that was written.
    written: fn(u64, u64),
}

impl DeviceTables {
    /// # Safety
    /// `root` must be a zeroed page that nobody else uses, and the pages of
    /// every [`NewPage`] as well.
    pub unsafe fn new(root: u64, levels: u32, domains: usize, written: fn(u64, u64)) -> Self {
        written(root, PAGE);
        let mut list = Vec::new();
        list.resize_with(domains, || None);
        DeviceTables {
            root,
            levels,
            domains: list,
            written,
        }
    }

    pub fn root(&self) -> u64 {
        self.root
    }

    /// Takes everything from these devices.
    pub fn detach(&mut self, devices: &[u16]) {
        for &device in devices {
            if let Some(entry) = self.context(device, None) {
                // First the half that makes the entry valid.
                self.write(entry, 0);
                self.write(entry + 8, 0);
            }
        }
        for domain in self.domains.iter_mut().flatten() {
            domain.devices.retain(|device| !devices.contains(device));
        }
    }

    /// Makes a domain that reaches nothing yet, for devices that are detached.
    pub fn create(&mut self, devices: &[u16], new_page: NewPage) -> Option<u16> {
        let index = self.domains.iter().position(Option::is_none)?;
        let entries: Option<Vec<u64>> = devices
            .iter()
            .map(|&device| self.context(device, Some(&mut *new_page)))
            .collect();
        let (entries, table) = (entries?, self.new_table(new_page)?);
        let number = index as u16 + 1;
        for entry in entries {
            self.write(
                entry + 8,
                u64::from(number) << 8 | u64::from(self.levels - 2),
            );
            self.write(entry, table | PRESENT);
        }
        self.domains[index] = Some(Domain {
            table,
            pages: [table].into(),
            devices: devices.into(),
        });
        Some(number)
    }

    /// Lets the devices of the domain reach whole pages. If there are not
    /// enough pages for it, the caller has to remove them again.
    pub fn add(&mut self, domain: u16, extent: Extent, new_page: NewPage) -> bool {
        pages(extent).all(|page| {
            let entry = self.entry(domain, page, Some(&mut *new_page));
            if let Some(entry) = entry {
                self.write(entry, page | READ_WRITE);
            }
            entry.is_some()
        })
    }

    pub fn remove(&mut self, domain: u16, extent: Extent) {
        for page in pages(extent) {
            if let Some(entry) = self.entry(domain, page, None) {
                self.write(entry, 0);
            }
        }
    }

    /// Returns the pages of the tables, for the time after the units have
    /// forgotten them.
    pub fn end(&mut self, domain: u16) -> Vec<u64> {
        let Some(devices) = self.domain(domain).map(|domain| domain.devices.clone()) else {
            return Vec::new();
        };
        self.detach(&devices);
        let ended = self.domains[usize::from(domain) - 1].take();
        ended.map_or(Vec::new(), |domain| domain.pages)
    }

    fn domain(&mut self, number: u16) -> Option<&mut Domain> {
        self.domains
            .get_mut(usize::from(number).checked_sub(1)?)?
            .as_mut()
    }

    /// Where the entry of a device is.
    fn context(&self, device: u16, new_page: Option<NewPage>) -> Option<u64> {
        let bus = self.root + u64::from(device >> 8) * 16;
        let table = match (self.read(bus), new_page) {
            (0, None) => return None,
            (0, Some(new_page)) => {
                let table = self.new_table(new_page)?;
                self.write(bus, table | PRESENT);
                table
            }
            (entry, _) => entry & ADDRESS,
        };
        Some(table + u64::from(device & 0xFF) * 16)
    }

    /// Where the entry of a page is.
    fn entry(&mut self, domain: u16, page: u64, mut new_page: Option<NewPage>) -> Option<u64> {
        let mut table = self.domain(domain)?.table;
        for level in (1..self.levels).rev() {
            let entry = slot(table, page, level) as u64;
            table = match (self.read(entry), &mut new_page) {
                (0, None) => return None,
                (0, Some(new_page)) => {
                    let new = self.new_table(new_page)?;
                    self.domain(domain)?.pages.push(new);
                    self.write(entry, new | READ_WRITE);
                    new
                }
                (next, _) => next & ADDRESS,
            };
        }
        Some(slot(table, page, 0) as u64)
    }

    fn new_table(&self, new_page: NewPage) -> Option<u64> {
        let page = new_page()?;
        (self.written)(page, PAGE);
        Some(page)
    }

    fn read(&self, address: u64) -> u64 {
        // SAFETY: Only called for places in the tables of `self`.
        unsafe { (address as *const u64).read_volatile() }
    }

    fn write(&self, address: u64, value: u64) {
        // SAFETY: As in `read`.
        unsafe { (address as *mut u64).write_volatile(value) }
        (self.written)(address, 8);
    }
}

fn pages(extent: Extent) -> impl Iterator<Item = u64> {
    let end = extent.address + extent.bytes;
    (extent.address..end).step_by(PAGE as usize)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::{
        alloc::{Layout, alloc_zeroed},
        collections::BTreeSet,
        sync::Mutex,
    };

    const USB: u16 = 0x00A0;
    const DISK: u16 = 0x0100;

    static WRITTEN: Mutex<BTreeSet<u64>> = Mutex::new(BTreeSet::new());

    fn written(address: u64, bytes: u64) {
        let words = (address..address + bytes).step_by(8);
        WRITTEN.lock().unwrap().extend(words);
    }

    /// Test memory is never freed, the tables stay valid for the whole test.
    fn new_page() -> Option<u64> {
        let layout = Layout::from_size_align(PAGE as usize, PAGE as usize).unwrap();
        // SAFETY: The layout is not empty.
        Some(unsafe { alloc_zeroed(layout) } as u64)
    }

    fn tables(levels: u32) -> DeviceTables {
        // SAFETY: The page is new.
        unsafe { DeviceTables::new(new_page().unwrap(), levels, 3, written) }
    }

    fn part(address: u64, pages: u64) -> Extent {
        Extent {
            address,
            bytes: pages * PAGE,
        }
    }

    fn word(address: u64) -> u64 {
        let is_told = WRITTEN.lock().unwrap().contains(&address);
        assert!(is_told, "devices could see an old value");
        // SAFETY: The test follows the tables like the hardware does.
        unsafe { (address as *const u64).read() }
    }

    /// Does what the specification says about a request of a device, without
    /// any code of the tables.
    fn reaches(tables: &DeviceTables, device: u16, address: u64) -> bool {
        let root = word(tables.root + u64::from(device >> 8) * 16);
        if root & 1 == 0 {
            return false;
        }
        let context = (root & !0xFFF) + u64::from(device & 0xFF) * 16;
        let (low, high) = (word(context), word(context + 8));
        if low & 1 == 0 {
            return false;
        }
        assert_eq!(low & 0xFFF, 1, "only plain requests");
        assert!((1..=3).contains(&(high >> 8 & 0xFFFF)));
        let levels = (high & 7) as u32 + 2;
        assert_eq!(levels, tables.levels);
        let mut entry = low;
        for level in (0..levels).rev() {
            let index = address >> (12 + 9 * level) & 511;
            entry = word((entry & !0xFFF) + index * 8);
            if entry & 3 == 0 {
                return false;
            }
            assert_eq!(entry & 0xFFF, 3);
        }
        assert_eq!(entry & !0xFFF, address & !0xFFF, "not its own address");
        true
    }

    #[test]
    fn a_device_reaches_only_its_domain() {
        for levels in [3, 4] {
            let mut tables = tables(levels);
            assert!(!reaches(&tables, USB, 0));
            let usb = tables.create(&[USB, USB + 1], &mut new_page).unwrap();
            let disk = tables.create(&[DISK], &mut new_page).unwrap();
            assert_ne!(usb, disk);
            assert!(!reaches(&tables, USB, 0x20_0000));

            assert!(tables.add(usb, part(0x1F_F000, 2), &mut new_page));
            assert!(tables.add(disk, part(0xFFFF_F000, 1), &mut new_page));
            for device in [USB, USB + 1] {
                assert!(reaches(&tables, device, 0x1F_F000));
                assert!(reaches(&tables, device, 0x20_0FFF));
                for other in [0, 0x1F_EFFF, 0x20_1000, 0xFFFF_F000, 0x4020_0000] {
                    assert!(!reaches(&tables, device, other));
                }
            }
            assert!(reaches(&tables, DISK, 0xFFFF_FFFF));
            assert!(!reaches(&tables, DISK, 0x1F_F000));
            assert!(!reaches(&tables, DISK + 1, 0xFFFF_F000));
            assert!(!reaches(&tables, 0x0200, 0));

            tables.remove(usb, part(0x1F_F000, 1));
            assert!(!reaches(&tables, USB, 0x1F_F000));
            assert!(reaches(&tables, USB, 0x20_0000));
        }
    }

    #[test]
    fn a_new_domain_takes_the_devices_over() {
        let mut tables = tables(3);
        let old = tables.create(&[USB, DISK], &mut new_page).unwrap();
        assert!(tables.add(old, part(0x1000, 1), &mut new_page));
        tables.detach(&[USB]);
        let new = tables.create(&[USB], &mut new_page).unwrap();
        assert!(tables.add(new, part(0x2000, 1), &mut new_page));
        assert!(!reaches(&tables, USB, 0x1000));
        assert!(reaches(&tables, DISK, 0x1000));

        // The table, two levels below it.
        assert_eq!(tables.end(old).len(), 3);
        assert!(!reaches(&tables, DISK, 0x1000));
        assert!(reaches(&tables, USB, 0x2000), "it has a new domain");
        assert!(tables.end(old).is_empty());
        assert!(!tables.add(old, part(0x1000, 1), &mut new_page));
        assert_eq!(tables.create(&[], &mut new_page), Some(old));
    }

    #[test]
    fn everything_has_an_end() {
        let mut tables = tables(3);
        for _ in 0..3 {
            assert!(tables.create(&[], &mut new_page).is_some());
        }
        assert_eq!(tables.create(&[USB], &mut new_page), None);
        tables.end(2);

        let extent = part(0x1F_F000, 2);
        for limit in 0..4 {
            let mut left = limit;
            let mut few = || {
                left -= 1;
                (left >= 0).then(new_page)?
            };
            let Some(domain) = tables.create(&[USB], &mut few) else {
                assert!(!reaches(&tables, USB, 0));
                continue;
            };
            assert!(!tables.add(domain, extent, &mut few), "{limit}");
            tables.remove(domain, extent);
            assert!(!reaches(&tables, USB, 0x1F_F000));
            assert!(tables.add(domain, extent, &mut new_page));
            assert!(reaches(&tables, USB, 0x20_0000));
            tables.end(domain);
        }
        for strange in [0, 4, u16::MAX] {
            assert!(!tables.add(strange, extent, &mut new_page));
            tables.remove(strange, extent);
            assert!(tables.end(strange).is_empty());
        }
    }
}
