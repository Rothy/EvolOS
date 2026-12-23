//! Creates the files in which EvolOS saves, because only the firmware can do
//! that without a risk for the other files on the stick. Later they are only
//! overwritten.

use alloc::{format, string::String, vec, vec::Vec};
use core::arch::x86_64::_rdtsc;
use evolos_saved::{
    HALF, Id, REPORT_BYTES, Record, SETTINGS_BYTES, fill_report, unfinished_report,
};
use uefi::{
    CStr16,
    boot::{self, OpenProtocolAttributes, OpenProtocolParams},
    prelude::*,
    proto::{
        device_path::{DevicePath, DevicePathNodeEnum},
        loaded_image::LoadedImage,
        media::file::{Directory, File, FileAttribute, FileInfo, FileMode, RegularFile},
        rng::Rng,
    },
    runtime,
};

use crate::console::println;

/// Returns the line about them for the boot information. Without the settings
/// the stick cannot be recognized, but the lines about this PC still help.
pub fn prepare(about: &str) -> Result<String, &'static str> {
    let mut folder =
        crate::open_folder(FileMode::ReadWrite).ok_or("the stick is write-protected")?;
    let mode = FileMode::CreateReadWrite;
    let mut folder = folder
        .open(cstr16!("SAVED"), mode, FileAttribute::DIRECTORY)
        .ok()
        .and_then(|folder| folder.into_directory())
        .ok_or("the stick takes no new folder")?;
    // Otherwise it could be the one of another PC.
    if write_report(&mut folder, about).is_none() {
        println!("the hardware report cannot be saved");
    }
    let id = match read_id(&mut folder) {
        Some(id) => id,
        None => create(&mut folder).ok_or("the stick takes no new file")?,
    };
    let id = u128::from_be_bytes(id);
    let start = partition_start().unwrap_or(0);
    Ok(format!("saved {id:032x} {start}\n"))
}

const SETTINGS: &CStr16 = cstr16!("SETTINGS.DAT");
const REPORT: &CStr16 = cstr16!("HARDWARE.TXT");

fn open(folder: &mut Directory, name: &CStr16, mode: FileMode) -> Option<RegularFile> {
    let file = folder.open(name, mode, FileAttribute::empty()).ok()?;
    file.into_regular_file()
}

/// `None` if there is no file of this size.
fn read(folder: &mut Directory, name: &CStr16, size: usize) -> Option<Vec<u8>> {
    let mut file = open(folder, name, FileMode::Read)?;
    if file.get_boxed_info::<FileInfo>().ok()?.file_size() != size as u64 {
        return None;
    }
    let mut data = vec![0; size];
    let mut done = 0;
    while done < data.len() {
        match file.read(&mut data[done..]) {
            Ok(bytes) if bytes > 0 => done += bytes,
            _ => return None,
        }
    }
    Some(data)
}

/// Replaces a file that cannot be used.
fn write(folder: &mut Directory, name: &CStr16, data: &[u8]) -> Option<()> {
    if let Some(broken) = open(folder, name, FileMode::ReadWrite) {
        broken.delete().ok()?;
    }
    let mut file = open(folder, name, FileMode::CreateReadWrite)?;
    file.write(data).ok()?;
    file.flush().ok()
}

fn write_report(folder: &mut Directory, about: &str) -> Option<()> {
    let data = fill_report(&unfinished_report(about))?;
    if read(folder, REPORT, REPORT_BYTES).is_none() {
        return write(folder, REPORT, &data);
    }
    let mut file = open(folder, REPORT, FileMode::ReadWrite)?;
    file.write(&data).ok()?;
    file.flush().ok()
}

/// `None` if there is no file that can be used.
fn read_id(folder: &mut Directory) -> Option<Id> {
    let data = read(folder, SETTINGS, SETTINGS_BYTES)?;
    let records = data.chunks(HALF).filter_map(Record::read);
    let newest = records.max_by_key(|record| record.counter)?;
    Some(newest.id)
}

fn create(folder: &mut Directory) -> Option<Id> {
    let record = Record {
        id: random(),
        counter: 1,
        content: Vec::new(),
    };
    let mut data = record.write()?;
    data.resize(SETTINGS_BYTES, 0);
    write(folder, SETTINGS, &data)?;
    read_id(folder)
}

/// The clock alone is enough to tell a few sticks apart.
fn random() -> Id {
    let mut id = [0; 16];
    if let Ok(handle) = boot::get_handle_for_protocol::<Rng>()
        && let Ok(mut source) = boot::open_protocol_exclusive::<Rng>(handle)
    {
        let _ = source.get_rng(None, &mut id);
    }
    // SAFETY: Every processor with 64 bits has this counter.
    let ticks = unsafe { _rdtsc() };
    let time = runtime::get_time().map_or(0, |time| {
        [time.day(), time.hour(), time.minute(), time.second()]
            .into_iter()
            .fold(u64::from(time.nanosecond()), |sum, part| {
                sum.wrapping_mul(61).wrapping_add(part.into())
            })
    });
    let mixed = u128::from(ticks) << 64 | u128::from(time);
    (u128::from_le_bytes(id) ^ mixed).to_le_bytes()
}

/// First block of the partition this program comes from.
fn partition_start() -> Option<u64> {
    let image = boot::open_protocol_exclusive::<LoadedImage>(boot::image_handle()).ok()?;
    let device = OpenProtocolParams {
        handle: image.device()?,
        agent: boot::image_handle(),
        controller: None,
    };
    // SAFETY: The device stays, and exclusive access could stop its drivers.
    let path = unsafe {
        boot::open_protocol::<DevicePath>(device, OpenProtocolAttributes::GetProtocol).ok()?
    };
    path.node_iter().find_map(|node| match node.as_enum() {
        Ok(DevicePathNodeEnum::MediaHardDrive(drive)) => Some(drive.partition_start()),
        _ => None,
    })
}
