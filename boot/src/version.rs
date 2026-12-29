//! The version that the start program chose, and the room for later ones on the
//! stick. See `docs/adr/0049-updates.md`.

use alloc::{format, string::String, vec, vec::Vec};
use core::sync::atomic::{AtomicBool, Ordering};
use evolos_release::{
    CHOICE, FOLDER, KERNEL, LIST_FILE, List, MAX_LIST, PLACE_BYTES, PLACE_FILES, Place, Shape,
    base, options, read_choice, read_head, read_options,
};
use uefi::{
    CString16, boot,
    proto::{
        loaded_image::LoadedImage,
        media::file::{Directory, File, FileAttribute, FileMode, FileSystemInfo, RegularFile},
    },
};

use crate::{
    Failure, Module,
    console::{self, println},
    load_file, open_folder,
    saved::{open, read, size},
};

/// Without progress for so long, the firmware restarts the PC during a trial.
const TRIAL_SECONDS: usize = 5 * 60;
/// Stays free for what EvolOS saves.
const SPARE: u64 = 32 << 20;
const PART: usize = 1 << 20;

static IS_TRIAL: AtomicBool = AtomicBool::new(false);

/// Whether this version runs for the first time, so that the one before it
/// starts again if anything goes wrong.
pub fn is_trial() -> bool {
    IS_TRIAL.load(Ordering::Relaxed)
}

/// Loading goes on, however slow the stick is.
pub fn progress() {
    if is_trial() {
        let _ = boot::set_watchdog_timer(TRIAL_SECONDS, 0x10000, None);
    }
}

pub struct Version {
    place: Place,
    /// Whoever builds EvolOS without a key for updates has none.
    list: Option<(List, String)>,
}

impl Version {
    /// `None` if the chosen version is broken.
    pub fn find() -> Option<Version> {
        let (place, is_trial) = chosen();
        IS_TRIAL.store(is_trial, Ordering::Relaxed);
        progress();
        let text = match place.file() {
            None => copied_list(),
            Some(index) => list_in(index),
        };
        let list = text.and_then(|text| Some((List::read(&text)?, text)));
        (place == Place::Copied || list.is_some()).then_some(Version { place, list })
    }

    pub fn name(&self) -> &str {
        let list = self.list.as_ref();
        list.map_or(env!("CARGO_PKG_VERSION"), |(list, _)| &list.version)
    }

    pub fn is_copied(&self) -> bool {
        self.place == Place::Copied
    }

    /// Everything from a place, or nothing if one byte of it is wrong.
    pub fn load(&self) -> Option<Vec<Module>> {
        let index = self.place.file()?;
        let (list, text) = self.list.as_ref()?;
        let shape = Shape::new(list)?;
        let mut modules = vec![crate::module(LIST_FILE, text.as_bytes())];
        for (start, file) in shape.files(list) {
            let place = open_place(index)?;
            let memory = load_file(place, start as u64, file.bytes.into(), &file.name).ok()?;
            if !file.fits(memory) {
                return None;
            }
            modules.push(Module::new(&file.name, memory));
        }
        Some(modules)
    }

    /// Whether this file from the folder of the stick belongs to the version,
    /// as a cell or as something a cell needs. The kernel is not meant.
    pub fn has_part(&self, name: &str) -> bool {
        let is_listed = |(list, _): &(List, String)| list.file(name).is_some();
        let is_cell = [".ELF", ".FW", ".EFW"]
            .iter()
            .any(|end| name.ends_with(end));
        is_cell || (name != KERNEL && self.list.as_ref().is_some_and(is_listed))
    }

    /// What the next version can take over besides the cells.
    pub fn load_rest(&self, folder: &mut Directory) -> Vec<Module> {
        let Some((_, text)) = &self.list else {
            return Vec::new();
        };
        let mut load_kernel = || {
            let bytes = size(folder, KERNEL)?;
            let file = open(folder, KERNEL, FileMode::Read)?;
            match load_file(file, 0, bytes, KERNEL) {
                Ok(memory) => Some(Module::new(KERNEL, memory)),
                Err(Failure::Memory | Failure::File(_)) => None,
            }
        };
        let list = crate::module(LIST_FILE, text.as_bytes());
        load_kernel().into_iter().chain([list]).collect()
    }

    /// Makes room for later versions. Returns the lines about it for the boot
    /// information.
    pub fn prepare(&self) -> Result<String, &'static str> {
        if self.list.is_none() {
            return Ok(String::new());
        }
        let copied = copied_list().ok_or("the list of the files cannot be read")?;
        let base = base(copied.as_bytes());
        make_room()?;
        let hex = u128::from_be_bytes(base);
        let mut lines = format!("place {hex:032x} {}\n", options(self.place, is_trial()));
        let choice = || {
            let mut folder = open_versions(FileMode::Read)?;
            read_choice(&read(&mut folder, CHOICE.name, CHOICE.bytes())?, &base)
        };
        let trial = choice().and_then(|choice| choice.trial);
        if let Some(trial) = trial.filter(|trial| trial.has_begun && !is_trial())
            && let Some(text) = trial.place.file().and_then(list_in)
            && let Some(failed) = List::read(&text)
        {
            lines += &format!("failed {} {}\n", failed.number, failed.version);
        }
        Ok(lines)
    }
}

/// What the start program says. Without it, the copied files count.
fn chosen() -> (Place, bool) {
    let image = boot::open_protocol_exclusive::<LoadedImage>(boot::image_handle());
    let text = image.ok().and_then(|image| {
        let text = image.load_options_as_cstr16().ok()?;
        Some(format!("{text}"))
    });
    read_options(&text.unwrap_or_default())
}

fn copied_list() -> Option<String> {
    let mut folder = open_folder(FileMode::Read)?;
    let bytes = size(&mut folder, LIST_FILE)? as usize;
    let list = (bytes <= MAX_LIST).then(|| read(&mut folder, LIST_FILE, bytes))?;
    String::from_utf8(list?).ok()
}

fn list_in(index: usize) -> Option<String> {
    let mut head = vec![0; Shape::HEAD_BYTES];
    crate::read_file(open_place(index)?, PLACE_FILES[index], &mut head).ok()?;
    read_head(&head).map(String::from)
}

fn open_versions(mode: FileMode) -> Option<Directory> {
    let name = CString16::try_from(FOLDER).ok()?;
    let folder = open_folder(mode)?.open(&name, mode, FileAttribute::empty());
    folder.ok()?.into_directory()
}

fn open_place(index: usize) -> Option<RegularFile> {
    let mut folder = open_versions(FileMode::Read)?;
    open(&mut folder, PLACE_FILES[index], FileMode::Read)
}

/// Only the firmware can create files without a risk for the others. Later
/// EvolOS only overwrites them.
fn make_room() -> Result<(), &'static str> {
    const FILES: [(&str, usize); 3] = [
        (PLACE_FILES[0], PLACE_BYTES),
        (PLACE_FILES[1], PLACE_BYTES),
        (CHOICE.name, CHOICE.bytes()),
    ];
    let missing = |folder: &mut Directory| {
        let mut files = Vec::from(FILES);
        files.retain(|&(name, bytes)| size(folder, name) != Some(bytes as u64));
        files
    };
    if open_versions(FileMode::Read).is_some_and(|mut folder| missing(&mut folder).is_empty()) {
        return Ok(());
    }
    let mut parent = open_folder(FileMode::ReadWrite).ok_or("the disk is write-protected")?;
    let volume = parent.get_boxed_info::<FileSystemInfo>();
    let name = CString16::try_from(FOLDER).map_err(|_| "the folder has no valid name")?;
    let mut folder = parent
        .open(&name, FileMode::CreateReadWrite, FileAttribute::DIRECTORY)
        .ok()
        .and_then(|folder| folder.into_directory())
        .ok_or("the disk takes no new folder")?;
    let missing = missing(&mut folder);
    let bytes: usize = missing.iter().map(|(_, bytes)| bytes).sum();
    if volume.is_ok_and(|volume| volume.free_space() < bytes as u64 + SPARE) {
        return Err("the disk is too full");
    }
    for (name, bytes) in missing {
        create(&mut folder, name, bytes).ok_or("the disk takes no new file")?;
    }
    Ok(())
}

/// Leaves no half file behind.
fn create(folder: &mut Directory, name: &str, bytes: usize) -> Option<()> {
    if let Some(broken) = open(folder, name, FileMode::ReadWrite) {
        broken.delete().ok()?;
    }
    println!("make room for updates: {name}, {} KB", bytes.div_ceil(1024));
    let mut file = open(folder, name, FileMode::CreateReadWrite)?;
    let zeros = vec![0; PART.min(bytes)];
    let is_done = (0..bytes).step_by(zeros.len()).all(|done| {
        progress();
        console::status(format_args!("{name}: {} %", done * 100 / bytes));
        file.write(&zeros).is_ok()
    });
    console::status(format_args!(""));
    if is_done && file.flush().is_ok() {
        return Some(());
    }
    let _ = file.delete();
    None
}
