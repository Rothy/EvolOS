//! The view "EvolOS Setup": everything that can be chosen, and what this PC
//! has. A program shows it beside its own view and does what it asks for.
#![cfg_attr(not(test), no_std)]

extern crate alloc;

mod called;
pub mod clock;
mod disks;
mod drivers;
pub mod hardware;
mod install;
mod jobs;
pub mod keyboard;
mod keys;
mod kiosk;
mod library;
pub mod map;
mod marks;
pub mod models;
pub mod network;
mod other_keys;
mod parts;
mod question;
mod reach;
mod sections;
mod settings;
mod sharing;
mod sound;
mod state;
mod updates;
mod values;
mod view;
mod wifi;

pub use called::{DriverWish, ModelAt, ModelWish};
pub use drivers::{DriverState, KeptDriver, Origin, listed::Search};
pub use jobs::section_of;
pub use marks::{Mark, Marked};
pub use parts::{install_text, install_title};
pub use question::key_of;
pub use sections::LOSES_NETWORK;
pub use sharing::{Consent, Consents, Part};
pub use state::{LONGEST_PASSPHRASE, Setup};
pub use values::shown;
pub use view::{Known, OwnModel, layout_name};

use alloc::{format, string::String};
use evolos_actions::Call;
use evolos_protocol::{
    ChosenDisk, DeviceIds, FetchRequest, KeysRequest, LibraryRequest, MixerRequest, ModelsRequest,
    NetworkRequest, SettingsRequest, SystemPart, TimeRequest, UpdateMode, UpdateRequest,
    WifiRequest,
};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Section {
    Keyboard,
    Zone,
    Model,
    Network,
    Hardware,
    Sound,
    /// What may be given away of what EvolOS builds.
    Sharing,
    /// Which parts of EvolOS are here.
    Parts,
    /// Where EvolOS runs.
    Place,
    /// New versions of EvolOS.
    Updates,
    Power,
}

impl Section {
    pub const ALL: [Section; 11] = [
        Section::Keyboard,
        Section::Zone,
        Section::Model,
        Section::Network,
        Section::Hardware,
        Section::Sound,
        Section::Sharing,
        Section::Parts,
        Section::Place,
        Section::Updates,
        Section::Power,
    ];
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Field {
    /// To try the keyboard.
    Try,
    Zone,
    /// Of a computer that has models.
    Computer,
    /// Of the file with the keys.
    Passphrase,
    /// Of the chosen network.
    WifiPassword,
    /// Of a file for the keys that does not exist yet.
    NewPassphrase,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Action {
    Open(Section),
    /// Closes Setup, and from now on it does not open by itself.
    Finish,
    Close,
    /// The program decides whether it asks first.
    Run(Call),
    /// Puts the cursor into a field.
    Write(Field),
    /// By its place in the table of all zones.
    Zone(usize),
    AllZones,
    CheckTime,
    /// The details of a model in the list.
    Show(usize),
    /// Opens the question whether to load it.
    Load(usize),
    /// Takes the next step to the model that is recommended.
    Recommended,
    StopLoading,
    /// Uses it now and after every start.
    Next(usize),
    Remove(usize),
    /// Lets a model answer that does not run here, after a question if its
    /// computer or provider is new.
    UseModel(usize),
    RemoveModel(usize),
    /// Lets no other model answer.
    UseThisPc,
    FindOnComputer,
    /// Tries the passphrase.
    Unlock,
    /// Asks the projects in the cloud again which models they have.
    LookAgain,
    CheckNetwork,
    Share(Part, Consent),
    Update(UpdateMode),
    FindUpdate,
    InstallUpdate,
    StopUpdate,
    TrySound,
    /// Opens the question whether to install or remove this part of EvolOS.
    Part(SystemPart),
    /// Opens the question whether to erase the disk with this number.
    Install(u32),
    /// Opens the question whether to copy the keys of a stick.
    CopyKeys,
    /// Shows the picture of a camera without a driver, by its place in
    /// [`Setup::all_unused`]. The program does it.
    OpenCamera(usize),
    /// Builds a driver for such a device. The program does it.
    Build(usize),
    /// Starts the kept driver of such a device again. The program does it.
    StartAgain(usize),
    /// Looks in the list for a driver for such a device. The program does it.
    LookForDriver(usize),
    /// Asks whether to load the driver that the list has for such a device.
    LoadDriver(usize),
    /// Shares the kept driver for these numbers. The program does it.
    ShareDriver(DeviceIds),
    /// Asks whether to remove the kept driver for these numbers.
    RemoveDriver(DeviceIds),
    /// Shows more about this network in the list, or joins it.
    ChooseWifi(usize),
    /// With the password in the field.
    JoinWifi,
    LookForWifi,
    LeaveWifi,
    /// Makes a file for the keys, with the password of the network in it.
    MakeKeys,
    /// Does what the open question asks.
    Agree,
    Cancel,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Effect {
    Models(ModelsRequest),
    Network(NetworkRequest),
    Wifi(WifiRequest),
    Fetch(FetchRequest),
    Settings(SettingsRequest),
    Library(LibraryRequest),
    Time(TimeRequest),
    Keys(KeysRequest),
    Updates(UpdateRequest),
    Sound(MixerRequest),
    /// A person agreed to erase this disk.
    Install(ChosenDisk),
    /// Whether this part of EvolOS is here from now on.
    Part(SystemPart, bool),
}

/// As on the packaging of disks, such as "2.5 GB".
fn size(bytes: u64) -> String {
    const MEGABYTE: u64 = 1_000_000;
    match bytes / MEGABYTE {
        megabytes @ 0..1000 => format!("{megabytes} MB"),
        megabytes @ 1000..1_000_000 => rounded(megabytes + 50, 1000, "GB"),
        megabytes => rounded(megabytes + 50_000, 1_000_000, "TB"),
    }
}

/// As memory is sold, such as "16 GB".
fn memory(mebibytes: u32) -> String {
    match mebibytes {
        0..1024 => format!("{mebibytes} MB"),
        _ => rounded(mebibytes.into(), 1024, "GB"),
    }
}

fn rounded(value: u64, unit: u64, name: &str) -> String {
    let tenths = value.saturating_mul(10) / unit;
    match (tenths / 10, tenths % 10) {
        (whole, 0) => format!("{whole} {name}"),
        (whole @ 100.., _) => format!("{whole} {name}"),
        (whole, rest) => format!("{whole}.{rest} {name}"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sizes_are_easy_to_read() {
        for (bytes, expected) in [
            (0, "0 MB"),
            (999_999_999, "999 MB"),
            (1_100_000_000, "1.1 GB"),
            (2_497_281_312, "2.5 GB"),
            (32_000_000_000, "32 GB"),
            (500_107_862_016, "500 GB"),
            (2_000_398_934_016, "2 TB"),
            (u64::MAX, "18446744 TB"),
        ] {
            assert_eq!(size(bytes), expected);
        }
        for (mebibytes, expected) in [(512, "512 MB"), (7900, "7.7 GB"), (16384, "16 GB")] {
            assert_eq!(memory(mebibytes), expected);
        }
    }
}
