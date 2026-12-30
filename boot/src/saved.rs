//! Creates the files in which EvolOS saves, because only the firmware can do
//! that without a risk for the other files beside them. Later they are only
//! overwritten.

use alloc::{format, string::String, vec, vec::Vec};
use core::arch::x86_64::_rdtsc;
use evolos_saved::{
    AUTOMATE, BLOCK, DEVICES, Id, Layout, ModelFile, REPORT_BYTES, RESTART, Record, SETTINGS,
    TASKS, UNIT, VIEWS_BYTES, belongs_to, chosen, fill_report, model_name, unfinished_report,
};
use uefi::{
    CString16,
    boot::{self, OpenProtocolAttributes, OpenProtocolParams},
    prelude::*,
    proto::{
        device_path::{DevicePath, DevicePathNodeEnum, media::PartitionSignature},
        loaded_image::LoadedImage,
        media::file::{Directory, File, FileAttribute, FileInfo, FileMode, RegularFile},
        rng::Rng,
    },
    runtime,
};

use crate::console::println;

/// Returns the line about them for the boot information. Without the settings
/// the disk cannot be recognized, but the lines about this PC still help.
pub fn prepare(about: &str) -> Result<String, &'static str> {
    let mut folder = crate::open_folder(FileMode::ReadWrite)
        .ok_or("where it started from is write-protected")?;
    let mode = FileMode::CreateReadWrite;
    let mut folder = folder
        .open(cstr16!("SAVED"), mode, FileAttribute::DIRECTORY)
        .ok()
        .and_then(|folder| folder.into_directory())
        .ok_or("there is no room for a new folder")?;
    // Otherwise it could be the one of another PC.
    if write_report(&mut folder, about).is_none() {
        println!("the hardware report cannot be saved");
    }
    let id = match newest(&mut folder, SETTINGS) {
        Some(record) => record.id,
        None => create(&mut folder, SETTINGS, random()).ok_or("there is no room for a new file")?,
    };
    // It stays as it is, because it can hold views of the user.
    if size(&mut folder, VIEWS) != Some(VIEWS_BYTES as u64)
        && write(&mut folder, VIEWS, &vec![0; VIEWS_BYTES]).is_none()
    {
        println!("the views cannot be saved");
    }
    // Without these files, EvolOS works but forgets what would be in them.
    for (layout, lost) in [
        (DEVICES, "paired devices cannot be saved"),
        (AUTOMATE, "the state of Automation cannot be saved"),
        (UNIT, "what managers may do here cannot be saved"),
        (RESTART, "Wi-Fi is lost by a restart from far away"),
        (TASKS, "tasks cannot be saved"),
    ] {
        let is_there = is_complete(&mut folder, layout, &id);
        if !is_there && create(&mut folder, layout, id).is_none() {
            println!("{lost}");
        }
    }
    let id = u128::from_be_bytes(id);
    let (start, inside) = partition().unwrap_or_default();
    let inside = inside.map(|id| format!(" {:032x}", u128::from_be_bytes(id)));
    let inside = inside.unwrap_or_default();
    Ok(format!("saved {id:032x} {start}{inside}\n"))
}

/// The model the user chose, and its file if it is complete.
pub fn chosen_model() -> Option<(String, Option<(ModelFile, RegularFile)>)> {
    let mut folder = crate::open_folder(FileMode::Read)?
        .open(cstr16!("SAVED"), FileMode::Read, FileAttribute::empty())
        .ok()?
        .into_directory()?;
    let (id, model) = chosen(&newest(&mut folder, SETTINGS)?.content)?;
    let model = model.and_then(|model| {
        let mut file = open(&mut folder, &model_name(model.slot), FileMode::Read)?;
        let bytes = file.get_boxed_info::<FileInfo>().ok()?.file_size();
        (bytes == u64::from(model.bytes)).then_some((model, file))
    });
    Some((id, model))
}

const REPORT: &str = "HARDWARE.TXT";
const VIEWS: &str = "VIEWS.DAT";

pub fn open(folder: &mut Directory, name: &str, mode: FileMode) -> Option<RegularFile> {
    let name = CString16::try_from(name).ok()?;
    let file = folder.open(&name, mode, FileAttribute::empty()).ok()?;
    file.into_regular_file()
}

pub fn size(folder: &mut Directory, name: &str) -> Option<u64> {
    let mut file = open(folder, name, FileMode::Read)?;
    Some(file.get_boxed_info::<FileInfo>().ok()?.file_size())
}

/// `None` if there is no file with so many bytes.
pub fn read(folder: &mut Directory, name: &str, bytes: usize) -> Option<Vec<u8>> {
    if size(folder, name)? != bytes as u64 {
        return None;
    }
    let mut file = open(folder, name, FileMode::Read)?;
    let mut data = vec![0; bytes];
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
fn write(folder: &mut Directory, name: &str, data: &[u8]) -> Option<()> {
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
fn newest(folder: &mut Directory, layout: Layout) -> Option<Record> {
    let data = read(folder, layout.name, layout.bytes())?;
    let halves = data.chunks(layout.half);
    let records = halves.filter_map(|half| Record::read(half, layout.most));
    records.max_by_key(|record| record.counter)
}

/// Whether the file belongs to this disk. Looks only at its size and the start
/// of both halves, because reading everything would slow down each start.
fn is_complete(folder: &mut Directory, layout: Layout, id: &Id) -> bool {
    let Some(mut file) = open(folder, layout.name, FileMode::Read) else {
        return false;
    };
    let size = file.get_boxed_info::<FileInfo>();
    if !size.is_ok_and(|info| info.file_size() == layout.bytes() as u64) {
        return false;
    }
    let mut half_is_ours = |half: usize| {
        let mut start = vec![0; BLOCK];
        file.set_position((half * layout.half) as u64).is_ok()
            && file.read(&mut start).is_ok_and(|bytes| bytes == BLOCK)
            && belongs_to(&start, id)
    };
    half_is_ours(0) || half_is_ours(1)
}

fn create(folder: &mut Directory, layout: Layout, id: Id) -> Option<Id> {
    let record = Record {
        id,
        counter: 1,
        content: Vec::new(),
    };
    let mut data = record.write(layout.most)?;
    data.resize(layout.bytes(), 0);
    write(folder, layout.name, &data)?;
    Some(newest(folder, layout)?.id)
}

/// The clock alone is enough to tell a few disks apart.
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

/// First block of the partition this program comes from, and its random number
/// if it is on an NVMe disk. Nothing else inside the PC is opened later.
fn partition() -> Option<(u64, Option<[u8; 16]>)> {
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
    let mut is_nvme = false;
    path.node_iter().find_map(|node| match node.as_enum() {
        Ok(DevicePathNodeEnum::MessagingNvmeNamespace(_)) => {
            is_nvme = true;
            None
        }
        Ok(DevicePathNodeEnum::MediaHardDrive(drive)) => {
            let id = match drive.partition_signature() {
                PartitionSignature::Guid(id) if is_nvme => Some(id.to_bytes()),
                _ => None,
            };
            Some((drive.partition_start(), id))
        }
        _ => None,
    })
}
