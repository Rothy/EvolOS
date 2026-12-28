//! Boot loader and kernel in one file. While the firmware is still there, it
//! loads everything from the disk it is on. Then it takes over the PC and starts
//! the first cell.
#![no_std]
#![no_main]

extern crate alloc;

mod acpi;
mod apic;
mod console;
mod cpu;
mod heap;
mod iommu;
mod machine;
mod saved;
mod version;

use alloc::{boxed::Box, format, string::String, vec, vec::Vec};
use core::{
    arch::x86_64::__cpuid,
    sync::atomic::{AtomicUsize, Ordering},
    time::Duration,
};
use evolos_api::{PAGE, PowerAction, first};
use evolos_kernel::{
    Caching, Extent, Kernel, Memory,
    frames::{Frames, LARGE_PAGE},
    paging::{self, NOT_EXECUTABLE, WRITABLE},
    smbios::{self, Names},
};
use evolos_saved::{CHOSEN_MODULE, INCLUDED_MODELS};
use uefi::{
    boot::{self, AllocateType, MemoryType},
    mem::memory_map::{MemoryMap, MemoryMapOwned},
    prelude::*,
    proto::{
        console::gop::{GraphicsOutput, PixelFormat},
        media::file::{Directory, File, FileAttribute, FileInfo, FileMode, RegularFile},
    },
    runtime::{self, ResetType, VariableVendor},
    system,
    table::cfg::ConfigTableEntry,
};

use acpi::Controllers;
use console::{Screen, println};
use iommu::Iommu;
use machine::{Processor, X86};
use version::Version;

const HEAP_BYTES: usize = 64 << 20;
const READ_BYTES: usize = 4 << 20;
const FIRST_CELL_MEMORY: u64 = 64 << 20;
const FIRST_CELL: &str = "MANAGER.ELF";
/// The kernel map uses one entry of the first level.
const MAP_END: u64 = 1 << 39;
/// Interrupt controllers and firmware memory lie between here and 4 GB.
const UNCACHED: (u64, u64) = (0xFE00_0000, 1 << 32);

struct Module {
    name: String,
    address: u64,
    bytes: u64,
}

impl Module {
    fn new(name: &str, memory: &'static [u8]) -> Module {
        Module {
            name: name.into(),
            address: memory.as_ptr() as u64,
            bytes: memory.len() as u64,
        }
    }

    /// The pages of a model, which are free as soon as another one runs.
    fn passing(&self) -> Option<(u64, u64)> {
        let end = (self.address + self.bytes).next_multiple_of(PAGE);
        let mut models = INCLUDED_MODELS.into_iter().chain([CHOSEN_MODULE]);
        let is_model = models.any(|model| model == self.name);
        (is_model && end <= MAP_END).then_some((self.address, end))
    }
}

/// Why a file is not in the memory.
enum Failure {
    Memory,
    File(String),
}

#[entry]
fn main() -> Status {
    let Ok(memory) = boot::allocate_pages(
        AllocateType::AnyPages,
        MemoryType::LOADER_DATA,
        HEAP_BYTES / PAGE as usize,
    ) else {
        return Status::OUT_OF_RESOURCES;
    };
    // SAFETY: The memory was just reserved and is never given back.
    unsafe { heap::init(memory, HEAP_BYTES) }
    // Otherwise the firmware restarts the PC after five minutes.
    let _ = boot::set_watchdog_timer(0, 0x10000, None);

    let screen = choose_screen();
    console::init(screen);
    // The start program takes another version after an error.
    let Some(version) = Version::find() else {
        return Status::LOAD_ERROR;
    };
    println!("EvolOS {}", version.name());
    if let Some(feature) = cpu::missing_feature() {
        panic!("this processor lacks {feature}");
    }
    apic::detect();
    apic::align_clock();
    apic::calibrate_clock(|| boot::stall(Duration::from_millis(10)));

    let Some((modules, missing, about_model)) = load_modules(&version) else {
        println!("this version is broken");
        return Status::LOAD_ERROR;
    };
    let controllers = find_acpi().map_or_else(Default::default, |root| {
        // SAFETY: The address comes from the firmware.
        unsafe { acpi::controllers(root) }
    });
    let own = apic::own_id();
    let mut processors = vec![own];
    for &id in &controllers.processors {
        // Some firmware lists a processor twice.
        if id < 255 && !processors.contains(&id) {
            processors.push(id);
        }
    }

    let names = names();
    let mut info = format!("version {}\n", version.name());
    info += &boot_info(screen, processors.len(), &names, &modules, &missing);
    info += &about_model;
    match saved::prepare(&about(&names)) {
        Ok(line) => info += &line,
        Err(reason) => println!("nothing can be saved: {reason}"),
    }
    match version.prepare() {
        Ok(lines) => info += &lines,
        Err(reason) => println!("no room for updates: {reason}"),
    }
    let wake_page = boot::allocate_pages(
        AllocateType::MaxAddress(0x9_F000),
        MemoryType::LOADER_CODE,
        1,
    )
    .ok()
    .map(|page| page.as_ptr() as u64);

    // SAFETY: Nothing of the firmware is used after this, except its runtime
    // services for switching off.
    let map = unsafe { boot::exit_boot_services(None) };
    // SAFETY: The firmware no longer owns the hardware.
    unsafe {
        take_over(
            &map,
            screen,
            modules,
            info,
            &controllers,
            processors,
            wake_page,
        )
    }
}

// While the firmware is there

fn choose_screen() -> Option<Screen> {
    let handle = boot::get_handle_for_protocol::<GraphicsOutput>().ok()?;
    let mut output = boot::open_protocol_exclusive::<GraphicsOutput>(handle).ok()?;
    let usable = |format| matches!(format, PixelFormat::Rgb | PixelFormat::Bgr);
    let best = output
        .modes()
        .filter(|mode| usable(mode.info().pixel_format()))
        .filter(|mode| {
            let (width, height) = mode.info().resolution();
            width <= 1920 && height <= 1200
        })
        .max_by_key(|mode| {
            let (width, height) = mode.info().resolution();
            ((width, height) == (1920, 1080), width * height)
        });
    if let Some(best) = best {
        let _ = output.set_mode(&best);
    }
    let info = output.current_mode_info();
    if !usable(info.pixel_format()) {
        return None;
    }
    let (width, height) = info.resolution();
    Some(Screen {
        address: output.frame_buffer().as_mut_ptr() as u64,
        width,
        height,
        stride: info.stride(),
        blue_first: info.pixel_format() == PixelFormat::Bgr,
    })
}

/// Page aligned memory that survives the firmware. The rest of the last page
/// is zero, because cells see whole pages. Gives it back if it is not filled.
fn load(
    bytes: u64,
    fill: impl FnOnce(&mut [u8]) -> Result<(), String>,
) -> Result<&'static mut [u8], Failure> {
    let pages = bytes.div_ceil(PAGE);
    let spare = if bytes >= LARGE_PAGE { LARGE_PAGE } else { 0 };
    let all = (pages + spare / PAGE) as usize;
    let first = boot::allocate_pages(AllocateType::AnyPages, MemoryType::LOADER_DATA, all)
        .map_err(|_| Failure::Memory)?;
    let start = first.as_ptr() as u64;
    let start = if spare > 0 {
        start.next_multiple_of(LARGE_PAGE)
    } else {
        start
    };
    // SAFETY: The memory was just reserved, and nobody else knows it.
    let memory = unsafe {
        let last = (start + (pages - 1) * PAGE) as *mut u8;
        last.write_bytes(0, PAGE as usize);
        core::slice::from_raw_parts_mut(start as *mut u8, bytes as usize)
    };
    if let Err(reason) = fill(memory) {
        // SAFETY: Nobody uses it after this.
        let _ = unsafe { boot::free_pages(first, all) };
        return Err(Failure::File(reason));
    }
    Ok(memory)
}

fn module(name: &str, content: &[u8]) -> Module {
    let copy = |memory: &mut [u8]| {
        memory.copy_from_slice(content);
        Ok(())
    };
    let Ok(memory) = load(content.len() as u64, copy) else {
        panic!("not enough memory");
    };
    Module::new(name, memory)
}

/// Returns what could be loaded, for the rest its name with the reason, and
/// the lines about the model. `None` if the version is broken.
fn load_modules(version: &Version) -> Option<(Vec<Module>, Vec<String>, String)> {
    let mut folder = open_folder(FileMode::Read).expect("folder EVOLOS not found");
    let mut files: Vec<Box<FileInfo>> = Vec::new();
    while let Ok(Some(file)) = folder.read_entry_boxed() {
        if file.is_regular_file() && file.file_size() > 0 {
            files.push(file);
        }
    }
    files.sort_by_key(|file| file.file_size());
    let name = |file: &FileInfo| format!("{}", file.file_name()).to_ascii_uppercase();
    let mut modules = match version.is_copied() {
        true => version.load_rest(&mut folder),
        false => version.load()?,
    };
    let mut missing = Vec::new();
    let mut add = |modules: &mut Vec<Module>, info: &FileInfo| {
        let name = name(info);
        let (state, reason) = match load_module(&mut folder, info, &name) {
            Ok(module) => {
                modules.push(module);
                return "runs";
            }
            Err(Failure::Memory) => ("memory", "does not fit into the memory".into()),
            Err(Failure::File(reason)) => ("unreadable", reason),
        };
        println!("{name}: {reason}");
        missing.push(format!("{name} {reason}"));
        state
    };
    // A model can fill all of the memory, so the cells come first.
    let is_cell = |file: &FileInfo| version.is_copied() && name(file).ends_with(".ELF");
    for cell in files.iter().filter(|file| is_cell(file)) {
        add(&mut modules, cell);
    }
    let (chosen, mut lines) = load_chosen_model();
    let is_chosen = chosen.is_some();
    modules.extend(chosen);
    let mut included = None;
    for model in INCLUDED_MODELS {
        if let Some(file) = files.iter().find(|file| name(file) == model) {
            let state = match is_chosen {
                true => "waits",
                false => add(&mut modules, file),
            };
            included = Some(state);
            if state == "runs" {
                break;
            }
        }
    }
    if let Some(state) = included {
        lines += &format!("included {state}\n");
    }
    Some((modules, missing, lines))
}

/// Returns also the line about it for the boot information.
fn load_chosen_model() -> (Option<Module>, String) {
    let Some((id, file)) = saved::chosen_model() else {
        return (None, String::new());
    };
    let reason = match file {
        None => "missing",
        Some((model, _)) if !model.fits(memory_bytes()) => "memory",
        Some((model, file)) => match load_file(file, 0, model.bytes.into(), &id) {
            Ok(memory) => {
                let module = Module::new(CHOSEN_MODULE, memory);
                return (Some(module), format!("running {id}\n"));
            }
            Err(Failure::Memory) => "memory",
            Err(Failure::File(_)) => "unreadable",
        },
    };
    println!("{id} cannot run: {reason}");
    (None, format!("refused {reason} {id}\n"))
}

fn load_module(folder: &mut Directory, info: &FileInfo, name: &str) -> Result<Module, Failure> {
    let file = folder
        .open(info.file_name(), FileMode::Read, FileAttribute::empty())
        .ok()
        .and_then(|file| file.into_regular_file())
        .ok_or_else(|| Failure::File("cannot be opened".into()))?;
    let memory = load_file(file, 0, info.file_size(), name)?;
    Ok(Module::new(name, memory))
}

fn load_file(
    mut file: RegularFile,
    start: u64,
    bytes: u64,
    name: &str,
) -> Result<&'static mut [u8], Failure> {
    println!("load {name}, {} KB", bytes.div_ceil(1024));
    file.set_position(start)
        .map_err(|_| Failure::File("cannot be read".into()))?;
    load(bytes, |memory| read_file(file, name, memory))
}

fn open_folder(mode: FileMode) -> Option<Directory> {
    let mut volume = boot::get_image_file_system(boot::image_handle()).ok()?;
    let mut root = volume.open_volume().ok()?;
    root.open(cstr16!("EVOLOS"), mode, FileAttribute::empty())
        .ok()?
        .into_directory()
}

fn read_file(mut file: RegularFile, name: &str, memory: &mut [u8]) -> Result<(), String> {
    let total = memory.len();
    let mut done = 0;
    while done < total {
        version::progress();
        let end = total.min(done + READ_BYTES);
        match file.read(&mut memory[done..end]) {
            Ok(bytes) if bytes > 0 => done += bytes,
            _ => return Err(format!("cannot be read after {done} of {total} bytes")),
        }
        console::status(format_args!(
            "{name}: {} %",
            done as u64 * 100 / total as u64
        ));
    }
    console::status(format_args!(""));
    Ok(())
}

fn find_acpi() -> Option<u64> {
    system::with_config_table(|tables| {
        tables
            .iter()
            .find(|table| table.guid == ConfigTableEntry::ACPI2_GUID)
            .map(|table| table.address as u64)
    })
}

/// The first cell reads this text, see `evolos_api::first`.
fn boot_info(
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
fn about(names: &Names) -> String {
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
fn names() -> Names {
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

fn memory_bytes() -> u64 {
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

fn is_memory(kind: MemoryType) -> bool {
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

// After the firmware

/// # Safety
/// Runs once, after the firmware has given up the hardware.
unsafe fn take_over(
    map: &MemoryMapOwned,
    screen: Option<Screen>,
    modules: Vec<Module>,
    mut info: String,
    controllers: &Controllers,
    processors: Vec<u32>,
    wake_page: Option<u64>,
) -> ! {
    let ranges = |wanted: fn(MemoryType) -> bool| -> Vec<(u64, u64)> {
        map.entries()
            .filter(|entry| wanted(entry.ty))
            .map(|entry| (entry.phys_start, entry.phys_start + entry.page_count * PAGE))
            .collect()
    };
    let free: Vec<(u64, u64)> = ranges(|kind| kind == MemoryType::CONVENTIONAL)
        .into_iter()
        .map(|(start, end)| (start.max(1 << 20), end.min(MAP_END)))
        .filter(|(start, end)| start < end)
        .collect();
    let memory = ranges(is_memory);
    // Cells can still use a screen that lies higher.
    let screen = screen.filter(|screen| screen.address + screen.bytes() <= MAP_END);
    if screen.is_none() {
        console::forget_screen();
    }

    let later_free = modules.iter().filter_map(Module::passing);
    let data: Vec<_> = free.iter().copied().chain(later_free).collect();
    let mut frames = Frames::new(data.iter().map(|&(_, end)| end).max().unwrap_or(0));
    for &(start, end) in &free {
        frames.release(Extent {
            address: start,
            bytes: end - start,
        });
    }

    let dmar = iommu::find(controllers.dmar, &memory, &data);
    let units = dmar.as_ref().map_or(&[][..], |dmar| &dmar.units);
    let uncached: Vec<_> = units.iter().copied().chain([UNCACHED]).collect();

    // SAFETY: The frames are free and visible, as the firmware mapped all
    // memory at its own address and that mapping is still active.
    unsafe {
        let root = kernel_map(&mut frames, &data, &memory, &uncached, screen);
        let interrupts = new_page(&mut frames);
        cpu::write_interrupt_table(interrupts);
        let processors: Vec<Processor> = processors
            .into_iter()
            .enumerate()
            .map(|(cpu, id)| {
                let pages = frames
                    .allocate_for_device(cpu::CPU_PAGES * PAGE)
                    .expect("not enough memory")
                    .address;
                (pages as *mut u8).write_bytes(0, (cpu::CPU_PAGES * PAGE) as usize);
                cpu::prepare(pages, cpu, root, machine::enter);
                Processor { id, pages }
            })
            .collect();
        for processor in &processors {
            entry_map(&mut frames, interrupts, processor.pages);
        }

        cpu::activate(processors[0].pages, interrupts, root);
        apic::mask_old_controller();
        for &address in &controllers.devices {
            apic::mask_devices(address);
        }
        apic::activate();

        let mut reserved = vec![(apic::registers(), apic::registers() + PAGE)];
        reserved.extend(
            controllers
                .devices
                .iter()
                .map(|&start| (start, start + PAGE)),
        );
        reserved.extend(units);
        let iommu = dmar.and_then(|dmar| Iommu::switch_on(&dmar, &mut frames));
        info += &about_devices(&iommu);
        let info = boot_info_memory(&mut frames, &info);
        let count = processors.len();
        let x86 = X86 {
            frames,
            processors,
            memory,
            reserved,
            physical_end: 1 << (__cpuid(0x8000_0008).eax & 0xFF).min(52),
            iommu: iommu.ok(),
        };
        machine::run(Kernel::new(x86, count), |kernel| {
            if let Some(page) = wake_page {
                wake_processors(&kernel.machine.processors, page, interrupts, root);
            }
            start_first_cell(kernel, modules, info);
        })
    }
}

/// Says it in the log and returns the line for the first cell.
fn about_devices(iommu: &Result<Iommu, &str>) -> String {
    match iommu {
        Ok(iommu) => {
            println!("devices reach only the memory of their drivers");
            if !iommu.limits_interrupts {
                println!("devices can still interrupt the processor");
            }
            "devices limited\n".into()
        }
        Err(reason) => {
            println!("devices can reach all memory: {reason}");
            format!("devices free {reason}\n")
        }
    }
}

/// # Safety
/// As for [`new_page`].
unsafe fn boot_info_memory(frames: &mut Frames, text: &str) -> Memory {
    let bytes = text.len() as u64;
    let all = bytes.next_multiple_of(PAGE);
    let place = frames
        .allocate_for_device(all)
        .expect("not enough memory")
        .address;
    // SAFETY: Guaranteed by the caller. Cells see whole pages.
    unsafe {
        (place as *mut u8).write_bytes(0, all as usize);
        (place as *mut u8).copy_from_nonoverlapping(text.as_ptr(), text.len());
    }
    Memory::fixed(place, bytes, Caching::Normal)
}

/// # Safety
/// Free memory must be visible at its own address.
unsafe fn new_page(frames: &mut Frames) -> u64 {
    // The other processors start with 32 bits, so their table must lie low.
    let page = frames
        .allocate_for_device(PAGE)
        .expect("not enough memory")
        .address;
    // SAFETY: Guaranteed by the caller.
    unsafe { (page as *mut u8).write_bytes(0, PAGE as usize) }
    page
}

/// Shows the kernel everything at its own address. What cells can write to is
/// never executable.
///
/// # Safety
/// As for [`new_page`].
unsafe fn kernel_map(
    frames: &mut Frames,
    data: &[(u64, u64)],
    memory: &[(u64, u64)],
    uncached: &[(u64, u64)],
    screen: Option<Screen>,
) -> u64 {
    let screen = screen.map_or((0, 0), |screen| {
        (screen.address, screen.address + screen.bytes())
    });
    let end = memory
        .iter()
        .chain(uncached)
        .chain([&screen])
        .map(|&(_, end)| end)
        .max()
        .unwrap_or(0)
        .min(MAP_END);
    // SAFETY: Guaranteed by the caller.
    unsafe {
        let root = new_page(frames);
        for page in (0..end).step_by(LARGE_PAGE as usize) {
            let page_end = page + LARGE_PAGE;
            let overlaps = |&(start, end): &(u64, u64)| page < end && start < page_end;
            let mut flags = WRITABLE;
            if data
                .iter()
                .any(|&(start, end)| start <= page && page_end <= end)
            {
                flags |= NOT_EXECUTABLE;
            }
            if overlaps(&screen) {
                flags |= paging::cache_flags(Caching::WriteCombining);
            } else if uncached.iter().any(overlaps) {
                flags |= paging::cache_flags(Caching::Device);
            }
            paging::map(root, page, page, LARGE_PAGE, flags, &mut || {
                new_page(frames)
            });
        }
        root
    }
}

/// The part of the kernel that is visible while a cell runs: only what this
/// processor needs before it can switch to the page table of the kernel.
///
/// # Safety
/// As for [`new_page`].
unsafe fn entry_map(frames: &mut Frames, interrupts: u64, pages: u64) {
    let (code, code_end) = cpu::entry_code();
    assert!(code_end < MAP_END, "the kernel was loaded too high");
    // SAFETY: Guaranteed by the caller.
    unsafe {
        let root = cpu::cell_root(pages);
        let mut map = |address, bytes, flags| {
            paging::map(root, address, address, bytes, flags, &mut || {
                new_page(frames)
            });
        };
        map(code, code_end - code, 0);
        map(interrupts, PAGE, NOT_EXECUTABLE);
        let bytes = cpu::VISIBLE_PAGES * PAGE;
        map(pages, bytes, WRITABLE | NOT_EXECUTABLE);
    }
}

static AWAKE: AtomicUsize = AtomicUsize::new(0);
static INTERRUPTS: AtomicUsize = AtomicUsize::new(0);
static ROOT: AtomicUsize = AtomicUsize::new(0);

/// # Safety
/// `page` must be a reserved page below 1 MB.
unsafe fn wake_processors(processors: &[Processor], page: u64, interrupts: u64, root: u64) {
    unsafe extern "C" {
        static evolos_wake_start: u8;
        static evolos_wake_long: u8;
        static evolos_wake_end: u8;
    }
    INTERRUPTS.store(interrupts as usize, Ordering::Relaxed);
    ROOT.store(root as usize, Ordering::Relaxed);
    for (cpu, processor) in processors.iter().enumerate().skip(1) {
        // SAFETY: The layout is described in `entry.s`. The previous processor
        // no longer uses the page.
        unsafe {
            let code = &raw const evolos_wake_start;
            let code_bytes = (&raw const evolos_wake_end).offset_from_unsigned(code);
            let long = (&raw const evolos_wake_long).offset_from_unsigned(code) as u64;
            (page as *mut u8).copy_from_nonoverlapping(code, code_bytes);
            let write = |offset: u64, value: u64| ((page + offset) as *mut u64).write(value);
            write(0xC00, root);
            write(0xC10, 23 | (page + 0xC50) << 16);
            write(0xC20, (page + long) | (8 << 32));
            write(0xC30, cpu::stack_end(processor.pages));
            write(0xC38, cpu as u64);
            write(0xC40, processor.pages);
            write(0xC48, processor_main as *const () as u64);
            write(0xC50, 0);
            write(0xC58, 0x00AF_9B00_0000_FFFF);
            write(0xC60, 0x00CF_9300_0000_FFFF);
        }
        let started = apic::start(processor.id, page, || AWAKE.load(Ordering::Acquire) == cpu);
        if !started {
            println!("processor {} does not start", processor.id);
            // It could still wake up and read what is meant for the next one.
            return;
        }
    }
}

extern "sysv64" fn processor_main(cpu: usize, pages: u64) -> ! {
    let interrupts = INTERRUPTS.load(Ordering::Relaxed) as u64;
    let root = ROOT.load(Ordering::Relaxed) as u64;
    // SAFETY: `take_over` prepared all of it for this processor.
    unsafe { cpu::activate(pages, interrupts, root) }
    apic::align_clock();
    apic::activate();
    AWAKE.store(cpu, Ordering::Release);
    machine::join(cpu)
}

fn start_first_cell(kernel: &mut Kernel<X86>, modules: Vec<Module>, info: Memory) {
    let memory = |module: &Module| Memory::fixed(module.address, module.bytes, Caching::Normal);
    let program = modules
        .iter()
        .find(|module| module.name == FIRST_CELL)
        .unwrap_or_else(|| panic!("{FIRST_CELL} is missing"));
    let program = memory(program);
    const { assert!(first::MODULES == first::BOOT_INFO + 1) }
    let module = |module: &Module| match module.passing() {
        Some(_) => Memory::loaded(module.address, module.bytes),
        None => memory(module),
    };
    let modules = modules.iter().map(module);
    let handles = [info].into_iter().chain(modules).collect();
    kernel
        .start("manager", program, FIRST_CELL_MEMORY, handles)
        .unwrap_or_else(|_| panic!("{FIRST_CELL} is not a valid program"));
}

fn power(action: PowerAction) {
    let kind = match action {
        PowerAction::Shutdown => {
            // Ports of the virtual machines QEMU and Bochs, harmless elsewhere.
            if __cpuid(1).ecx >> 31 & 1 != 0 {
                cpu::port_write(0x604, 2, 0x2000);
            }
            ResetType::SHUTDOWN
        }
        PowerAction::Reboot => ResetType::COLD,
    };
    runtime::reset(kind, Status::SUCCESS, None)
}
