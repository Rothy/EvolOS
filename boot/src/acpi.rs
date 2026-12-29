//! Finds the tables of the firmware and reads its list of processors and
//! interrupt controllers.

use alloc::vec::Vec;

#[derive(Default)]
pub struct Controllers {
    pub processors: Vec<u32>,
    pub devices: Vec<u64>,
    /// The table about VT-d.
    pub dmar: Option<&'static [u8]>,
}

/// # Safety
/// `address` must point to at least `N` readable bytes.
unsafe fn bytes<const N: usize>(address: u64) -> [u8; N] {
    // SAFETY: Guaranteed by the caller.
    unsafe { (address as *const [u8; N]).read_unaligned() }
}

/// # Safety
/// `root` must be the address of the ACPI 2.0 root pointer.
pub unsafe fn controllers(root: u64) -> Controllers {
    let mut found = Controllers::default();
    // SAFETY: Guaranteed by the caller.
    unsafe {
        if let Some(table) = find(root, b"APIC") {
            read_table(table, &mut found);
        }
        // Tables stay where they are and start with a name and a length.
        found.dmar = find(root, b"DMAR").map(|table| {
            let length = u32::from_le_bytes(bytes(table + 4));
            core::slice::from_raw_parts(table as *const u8, length as usize)
        });
    }
    found
}

/// # Safety
/// As for [`controllers`].
unsafe fn find(root: u64, signature: &[u8; 4]) -> Option<u64> {
    // SAFETY: The tables of the firmware contain valid addresses and lengths.
    unsafe {
        if &bytes::<8>(root) != b"RSD PTR " {
            return None;
        }
        let list = u64::from_le_bytes(bytes(root + 24));
        if &bytes::<4>(list) != b"XSDT" {
            return None;
        }
        let end = list + u64::from(u32::from_le_bytes(bytes(list + 4)));
        (list + 36..end)
            .step_by(8)
            .map(|entry| u64::from_le_bytes(bytes(entry)))
            .find(|&table| &bytes::<4>(table) == signature)
    }
}

/// # Safety
/// `table` must be the address of a table with the signature `APIC`.
unsafe fn read_table(table: u64, found: &mut Controllers) {
    const LOCAL: u8 = 0;
    const DEVICES: u8 = 1;
    const EXTENDED_LOCAL: u8 = 9;

    // SAFETY: Every entry starts with its type and its length.
    unsafe {
        let end = table + u64::from(u32::from_le_bytes(bytes(table + 4)));
        let mut entry = table + 44;
        while entry + 2 <= end {
            let [kind, length] = bytes(entry);
            match kind {
                LOCAL if bytes::<1>(entry + 4)[0] & 1 != 0 => {
                    found.processors.push(bytes::<1>(entry + 3)[0].into());
                }
                EXTENDED_LOCAL if bytes::<1>(entry + 8)[0] & 1 != 0 => {
                    found.processors.push(u32::from_le_bytes(bytes(entry + 4)));
                }
                DEVICES => {
                    let address = u32::from_le_bytes(bytes(entry + 4));
                    found.devices.push(address.into());
                }
                _ => {}
            }
            entry += u64::from(length.max(2));
        }
    }
}
