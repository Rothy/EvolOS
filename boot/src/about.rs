//! What the firmware and the processor say about this PC, for the first cell.

use alloc::{format, string::String};
use core::arch::x86_64::__cpuid;
use evolos_api::PAGE;
use evolos_kernel::smbios::{self, Names};
use uefi::{
    boot::{self, MemoryType},
    mem::memory_map::MemoryMap,
    prelude::*,
    runtime::{self, VariableVendor},
    system,
    table::cfg::ConfigTableEntry,
};

use crate::{Module, console::Screen};

/// The first cell reads this text, see `evolos_api::first`.
pub fn first_lines(
    screen: Option<Screen>,
    processors: usize,
    names: &Names,
    modules: &[Module],
    missing: &[String],
) -> String {
    let mut text = format!(
        "cpu {}\ncores {processors}\nmemory {}\nfirmware {} (UEFI {})\nsecure-boot {}\n",
        cpu_name().trim(),
        memory_bytes(),
        system::firmware_vendor(),
        system::uefi_revision(),
        secure_boot(),
    );
    if let Some(screen) = screen {
        let order = if screen.blue_first { "bgr" } else { "rgb" };
        text += &format!(
            "screen {} {} {} {} {order}\n",
            screen.address, screen.width, screen.height, screen.stride
        );
    }
    if let Ok(time) = uefi::runtime::get_time() {
        text += &format!(
            "date {} {} {} {} {} {}\n",
            time.year(),
            time.month(),
            time.day(),
            time.hour(),
            time.minute(),
            time.second()
        );
    }
    for (key, name) in [("model", &names.model), ("board", &names.board)] {
        if !name.is_empty() {
            text += &format!("{key} {name}\n");
        }
    }
    for module in modules {
        text += &format!("module {}\n", module.name);
    }
    for file in missing {
        text += &format!("missing {file}\n");
    }
    text
}

/// Lines for the hardware report, until the manager writes the whole one.
pub fn report(names: &Names) -> String {
    let memory = format!("{} MB", memory_bytes() >> 20);
    let facts = [
        ("Model", &*names.model),
        ("Board", &names.board),
        ("Processor", cpu_name().trim()),
        ("Memory", &memory),
    ]
    .map(|(name, value)| (name, String::from(value)));
    let known = facts.iter().filter(|(_, value)| !value.is_empty());
    known
        .map(|(name, value)| format!("{name}: {value}\n"))
        .collect()
}

/// Some firmware has two tables, and one of them can be empty.
pub fn names() -> Names {
    [
        ConfigTableEntry::SMBIOS3_GUID,
        ConfigTableEntry::SMBIOS_GUID,
    ]
    .into_iter()
    .filter_map(|guid| {
        system::with_config_table(|tables| {
            let table = tables.iter().find(|table| table.guid == guid)?;
            Some(table.address.cast::<u8>()).filter(|address| !address.is_null())
        })
    })
    .filter_map(|entry| {
        // SAFETY: The firmware gives the address of its entry point and of the
        // table behind it, and its memory is mapped.
        unsafe {
            let entry = core::slice::from_raw_parts(entry, smbios::ENTRY_BYTES);
            let (address, bytes) = smbios::table(entry)?;
            let table = core::slice::from_raw_parts(address as *const u8, bytes as usize);
            Some(Names::read(table))
        }
    })
    .find(|names| *names != Names::default())
    .unwrap_or_default()
}

fn cpu_name() -> String {
    if __cpuid(0x8000_0000).eax < 0x8000_0004 {
        return String::from("unknown");
    }
    (0x8000_0002..=0x8000_0004)
        .map(__cpuid)
        .flat_map(|part| [part.eax, part.ebx, part.ecx, part.edx])
        .flat_map(u32::to_le_bytes)
        .filter(|&byte| byte != 0)
        .map(char::from)
        .collect()
}

pub fn memory_bytes() -> u64 {
    let Ok(map) = boot::memory_map(MemoryType::LOADER_DATA) else {
        return 0;
    };
    let pages: u64 = map
        .entries()
        .filter(|entry| is_memory(entry.ty))
        .map(|entry| entry.page_count)
        .sum();
    pages * PAGE
}

pub fn is_memory(kind: MemoryType) -> bool {
    !matches!(
        kind,
        MemoryType::RESERVED
            | MemoryType::UNUSABLE
            | MemoryType::MMIO
            | MemoryType::MMIO_PORT_SPACE
    )
}

fn secure_boot() -> &'static str {
    let mut buffer = [0u8; 1];
    match runtime::get_variable(
        cstr16!("SecureBoot"),
        &VariableVendor::GLOBAL_VARIABLE,
        &mut buffer,
    ) {
        Ok((value, _)) if value.first() == Some(&1) => "on",
        Ok(_) => "off",
        Err(_) => "not available",
    }
}
