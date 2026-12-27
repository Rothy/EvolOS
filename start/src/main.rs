//! Chooses which version of EvolOS starts. No update replaces it, so it does
//! nothing else. See `docs/adr/0049-updates.md`.
#![no_std]
#![no_main]

extern crate alloc;

use alloc::{vec, vec::Vec};
use core::time::Duration;
use evolos_release::{
    CHOICE, Choice, FOLDER, KERNEL, LIST_FILE, List, MAX_FILE_BYTES, MAX_LIST, PLACE_FILES, Place,
    Shape, base, options, read_choice, read_head, write_choice,
};
use uefi::{
    CString16,
    boot::{self, LoadImageSource},
    prelude::*,
    println,
    proto::{
        device_path::LoadedImageDevicePath,
        loaded_image::LoadedImage,
        media::file::{Directory, File, FileAttribute, FileInfo, FileMode, RegularFile},
    },
    runtime::{self, ResetType},
};

const PAUSE: Duration = Duration::from_secs(10);

#[entry]
fn main() -> Status {
    let choice = choose();
    if let Some((place, begun)) = choice.begin()
        && note(begun).is_some()
    {
        start(place, true);
    }
    start(choice.good, false);
    start(Place::Copied, false);
    println!("EvolOS cannot start, because its files are broken.");
    println!("Please copy EvolOS onto a stick on another PC and start from there.");
    boot::stall(PAUSE);
    Status::LOAD_ERROR
}

/// Without a choice that counts, what somebody copied onto the stick starts.
fn choose() -> Choice {
    let choice = || {
        let file = read(&mut open_choice(FileMode::Read)?, 0, CHOICE.bytes())?;
        read_choice(&file, &base(&list()?))
    };
    choice().unwrap_or_default()
}

/// Only what is really on the stick counts. Otherwise a version that does not
/// come up would be tried again and again.
fn note(choice: Choice) -> Option<()> {
    let base = base(&list()?);
    let mut file = open_choice(FileMode::ReadWrite)?;
    let old = read(&mut file, 0, CHOICE.bytes())?;
    let (start, data) = write_choice(&old, &base, choice)?;
    file.set_position(start as u64).ok()?;
    file.write(&data).ok()?;
    file.flush().ok()?;
    let new = read(&mut file, 0, CHOICE.bytes())?;
    (read_choice(&new, &base) == Some(choice)).then_some(())
}

fn list() -> Option<Vec<u8>> {
    read_copied(LIST_FILE, MAX_LIST)
}

fn read_copied(name: &str, most: usize) -> Option<Vec<u8>> {
    let mut file = open(&mut open_system(FileMode::Read)?, name, FileMode::Read)?;
    let bytes = file.get_boxed_info::<FileInfo>().ok()?.file_size() as usize;
    (bytes <= most).then(|| read(&mut file, 0, bytes))?
}

/// Returns only if it does not start.
fn start(place: Place, is_trial: bool) -> Option<()> {
    let program = match place.file() {
        None => read_copied(KERNEL, MAX_FILE_BYTES as usize)?,
        Some(index) => {
            let mut folder = open_versions(FileMode::Read)?;
            let mut file = open(&mut folder, PLACE_FILES[index], FileMode::Read)?;
            let head = read(&mut file, 0, Shape::HEAD_BYTES)?;
            let list = List::read(read_head(&head)?)?;
            let shape = Shape::new(&list)?;
            let (start, kernel) = shape.files(&list).find(|(_, file)| file.name == KERNEL)?;
            let program = read(&mut file, start, kernel.bytes as usize)?;
            kernel.fits(&program).then_some(program)?
        }
    };
    let options = CString16::try_from(&*options(place, is_trial)).ok()?;
    let own = boot::image_handle();
    // The next program finds its files through the same path.
    let path = boot::open_protocol_exclusive::<LoadedImageDevicePath>(own).ok()?;
    let source = LoadImageSource::FromBuffer {
        buffer: &program,
        file_path: Some(&path),
    };
    let image = boot::load_image(own, source).ok()?;
    let mut loaded = boot::open_protocol_exclusive::<LoadedImage>(image).ok()?;
    // SAFETY: The text stays until the program returns.
    unsafe { loaded.set_load_options(options.as_ptr().cast(), options.num_bytes() as u32) }
    drop((loaded, path));
    boot::start_image(image).ok()
}

fn open_system(mode: FileMode) -> Option<Directory> {
    let mut volume = boot::get_image_file_system(boot::image_handle()).ok()?;
    open_folder(&mut volume.open_volume().ok()?, "EVOLOS", mode)
}

fn open_versions(mode: FileMode) -> Option<Directory> {
    open_folder(&mut open_system(mode)?, FOLDER, mode)
}

fn open_choice(mode: FileMode) -> Option<RegularFile> {
    open(&mut open_versions(mode)?, CHOICE.name, mode)
}

fn open_folder(folder: &mut Directory, name: &str, mode: FileMode) -> Option<Directory> {
    let name = CString16::try_from(name).ok()?;
    let file = folder.open(&name, mode, FileAttribute::empty()).ok()?;
    file.into_directory()
}

fn open(folder: &mut Directory, name: &str, mode: FileMode) -> Option<RegularFile> {
    let name = CString16::try_from(name).ok()?;
    let file = folder.open(&name, mode, FileAttribute::empty()).ok()?;
    file.into_regular_file()
}

/// `None` if the file is shorter.
fn read(file: &mut RegularFile, start: usize, bytes: usize) -> Option<Vec<u8>> {
    file.set_position(start as u64).ok()?;
    let mut data = vec![0; bytes];
    let mut done = 0;
    while done < bytes {
        match file.read(&mut data[done..]) {
            Ok(bytes) if bytes > 0 => done += bytes,
            _ => return None,
        }
    }
    Some(data)
}

#[panic_handler]
fn panic(info: &core::panic::PanicInfo) -> ! {
    println!("EvolOS cannot start. {}", info.message());
    boot::stall(PAUSE);
    runtime::reset(ResetType::COLD, Status::ABORTED, None);
    loop {
        core::hint::spin_loop();
    }
}
