//! Which cells exist and what each of them may do. Nothing else decides this.
//! The drivers come from their `driver.toml`.

use crate::pci::Device;
use evolos_cell::api::{MAX_WAIT, Priority};
use evolos_protocol::{DRIVER_CELLS, Service, TaskPart, VIEW_CELLS, ViewKind};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Grant {
    Screen,
    /// The devices that match and that no other driver matches better.
    Device(&'static [Match]),
    /// Memory for devices. If the PC cannot limit them, they reach all memory.
    Dma,
    ModelFile,
    /// These files from the stick, for a device that needs them.
    DeviceFiles(&'static [&'static str]),
    /// The list of network cards.
    NetworkCards,
    /// Where on the stick the saved files are.
    SavedFiles,
    /// The report about all devices.
    Hardware,
    Date,
    /// A seed for numbers that nobody can guess, if the processor makes none.
    Random,
    /// Facts about the PC and the list of cells.
    Overview,
    /// Asking the manager to end cells and to switch off.
    Control,
    /// Driving the device that a person chose, once per program.
    Loan,
    /// Handing over the files of a new version, which the manager checks.
    Updates,
    /// Writing to the disk that a person chose, once per start.
    Install,
    /// Restarting this PC for a manager of the unit, and showing it this screen. With
    /// it comes what the PC is, because the managers see its version.
    Remote,
}

impl Grant {
    /// Shown to the user, so it names the risk.
    pub const fn description(self, limits_devices: bool) -> &'static str {
        match self {
            Grant::Screen => "draw on the screen",
            Grant::Device(matches) => matches[0].description(),
            Grant::Dma if limits_devices => "device memory (its devices reach nothing else)",
            Grant::Dma => "device memory (its devices can reach all memory)",
            Grant::ModelFile => "read the model file",
            Grant::DeviceFiles(_) => "read the programs for its device",
            Grant::NetworkCards => "see the list of network cards",
            Grant::SavedFiles => "save where EvolOS runs from (can write to USB disks)",
            Grant::Hardware => "see the list of devices",
            Grant::Date => "know the date",
            Grant::Random => "get random numbers",
            Grant::Overview => "see the list of cells",
            Grant::Control => "ask to end cells and to switch off",
            Grant::Loan => "use the one device you chose, a network card for the network",
            Grant::Updates => "hand over new versions of EvolOS",
            Grant::Install => "erase and write the one disk you chose",
            Grant::Remote => {
                "restart this PC for another EvolOS of your unit and show it this screen, if you allow it"
            }
        }
    }
}

/// Whether a cell with these rights may ask for a restart. Everything else that
/// [`Grant::Control`] allows stays with the chat.
pub fn may_restart(grants: &[Grant]) -> bool {
    grants.contains(&Grant::Control) || grants.contains(&Grant::Remote)
}

/// Which devices a driver is for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Match {
    Pci {
        vendor: u16,
        device: u16,
    },
    /// Class, subclass and interface.
    PciClass(u32),
    /// The kind of a VirtIO device, whatever way it is connected.
    Virtio(u16),
    /// The old controller for keyboards and mice at fixed ports.
    Ps2,
}

impl Match {
    const fn description(self) -> &'static str {
        match self {
            Match::PciClass(0x0C_0330) => "USB controllers",
            Match::PciClass(0x01_0802) => "NVMe disks",
            Match::PciClass(0x04_0300) => "built-in sound",
            Match::PciClass(_) => "devices of one class",
            Match::Virtio(1) => "virtual network card",
            Match::Virtio(_) => "virtual device",
            Match::Pci { .. } => "its own device",
            Match::Ps2 => "keyboard ports",
        }
    }

    /// How exactly it names a device. More is better.
    fn exactness(self, found: &Device) -> Option<u8> {
        const VIRTIO: u16 = 0x1AF4;
        const OLD_NETWORK_CARD: u16 = 0x1000;
        let (fits, exactness) = match self {
            Match::Pci { vendor, device } => ((vendor, device) == (found.vendor, found.device), 2),
            Match::Virtio(kind) => {
                let is_old = kind == 1 && found.device == OLD_NETWORK_CARD;
                let is_kind = is_old || found.device.checked_sub(0x1040) == Some(kind);
                (found.vendor == VIRTIO && is_kind, 2)
            }
            Match::PciClass(class) => (class == found.class, 1),
            Match::Ps2 => (false, 0),
        };
        fits.then_some(exactness)
    }
}

/// The cell that drives a device and what it matched, the most exact one.
pub fn driver_for(device: &Device) -> Option<(usize, Match)> {
    claims(device)
        .max_by_key(|(_, _, exactness)| *exactness)
        .map(|(cell, entry, _)| (cell, entry))
}

fn claims(device: &Device) -> impl Iterator<Item = (usize, Match, u8)> {
    CELLS.iter().enumerate().flat_map(move |(index, cell)| {
        let matches = cell.grants.iter().flat_map(|grant| match grant {
            Grant::Device(matches) => *matches,
            _ => &[],
        });
        matches.filter_map(move |entry| Some((index, *entry, entry.exactness(device)?)))
    })
}

#[derive(Clone, Copy)]
pub struct Manifest {
    pub name: &'static str,
    /// File in the folder EVOLOS of the stick.
    pub file: &'static str,
    pub priority: Priority,
    pub memory_limit: u64,
    pub grants: &'static [Grant],
    /// Without this cell nobody can use the PC.
    pub essential: bool,
}

impl Manifest {
    /// A driver without its device would only take the place of another one, and
    /// a view only runs once somebody opens it, or looks at this screen.
    pub fn is_needed(&self, has_device: bool) -> bool {
        if VIEW_CELLS.contains(&self.name) || self.name == REMOTE_CELL {
            return false;
        }
        self.grants.iter().all(|grant| match grant {
            Grant::Device(matches) => has_device || matches.contains(&Match::Ps2),
            Grant::Loan | Grant::Install => false,
            _ => true,
        })
    }

    /// Only a person can start it, each time again. For the cell `remote`, that is
    /// somebody at another computer.
    pub fn is_for_a_person(&self) -> bool {
        let mut grants = self.grants.iter();
        let is_given = grants.any(|grant| matches!(grant, Grant::Loan | Grant::Install));
        is_given || self.name == REMOTE_CELL
    }

    /// Whether a crash says something about the version of EvolOS. A web page or
    /// a driver that a model wrote can fail in any version.
    pub fn speaks_for_the_version(&self) -> bool {
        !self.is_for_a_person() && !VIEW_CELLS.contains(&self.name)
    }
}

pub struct Driver {
    pub cell: Manifest,
    /// Decides which services the driver is connected to.
    pub provides: &'static [Service],
    /// The same driver as a program. It runs if the file of the cell is not on
    /// the stick.
    pub program: Option<&'static str>,
}

/// Runs the programs, each in a cell of its own.
pub const INTERPRETER: &str = "DRIVER.ELF";
/// For the values of a program, for the interpreter itself, and for the pictures of
/// a camera as soon as somebody opens it.
pub const PROGRAM_MEMORY: u64 = 30 * MIB;

/// The driver of this cell, if it can run as a program.
pub fn program(cell: usize) -> Option<&'static Driver> {
    let driver = DRIVERS.get(cell.checked_sub(SERVICES.len())?);
    driver.filter(|driver| driver.program.is_some())
}

impl Driver {
    const fn connection(&self, index: usize) -> Connection {
        let service = self.provides[index];
        let user = match service {
            Service::Frames => "network",
            Service::Blocks => "storage",
            Service::Serial => "devices",
            Service::Radio => "wifi",
            Service::Speakers => "sound",
            _ => "display",
        };
        Connection {
            cells: [self.cell.name, user],
            service,
        }
    }
}

const MIB: u64 = 1 << 20;

include!(concat!(env!("OUT_DIR"), "/drivers.rs"));

/// The manager waits for each cell and for its messages.
const _: () = assert!(2 * CELLS.len() <= MAX_WAIT);

pub const CELLS: &[Manifest] = &{
    let mut all = [SERVICES[0]; SERVICES.len() + DRIVERS.len()];
    let mut index = 0;
    while index < all.len() {
        all[index] = if index < SERVICES.len() {
            SERVICES[index]
        } else {
            DRIVERS[index - SERVICES.len()].cell
        };
        index += 1;
    }
    all
};

const SERVICES: &[Manifest] = &[
    Manifest {
        name: "display",
        file: "DISPLAY.ELF",
        priority: Priority::Driver,
        // The window, and a copy of it while somebody sees it from another computer.
        memory_limit: 100 * MIB,
        grants: &[Grant::Screen],
        essential: true,
    },
    Manifest {
        name: "chat",
        file: "CHAT.ELF",
        priority: Priority::Interactive,
        // With a picture as large as the screen for each open view.
        memory_limit: 200 * MIB,
        grants: &[Grant::Overview, Grant::Hardware, Grant::Control],
        essential: true,
    },
    Manifest {
        name: "model",
        file: "MODEL.ELF",
        priority: Priority::Batch,
        // The largest file on the stick, and the conversation.
        memory_limit: 5 * 1024 * MIB,
        grants: &[Grant::ModelFile],
        essential: false,
    },
    Manifest {
        name: "picker",
        file: "PICKER.ELF",
        priority: Priority::Interactive,
        memory_limit: 16 * MIB,
        grants: &[],
        essential: false,
    },
    Manifest {
        name: "network",
        file: "NETWORK.ELF",
        priority: Priority::Interactive,
        memory_limit: 16 * MIB,
        grants: &[Grant::NetworkCards],
        essential: false,
    },
    Manifest {
        name: "fetcher",
        file: "FETCHER.ELF",
        priority: Priority::Interactive,
        memory_limit: 24 * MIB,
        grants: &[Grant::Date, Grant::Random],
        essential: false,
    },
    Manifest {
        name: "clock",
        file: "CLOCK.ELF",
        priority: Priority::Interactive,
        memory_limit: 16 * MIB,
        grants: &[Grant::Date],
        essential: false,
    },
    Manifest {
        name: "storage",
        file: "STORAGE.ELF",
        priority: Priority::Interactive,
        memory_limit: 48 * MIB,
        grants: &[Grant::SavedFiles, Grant::Hardware],
        essential: false,
    },
    Manifest {
        name: "library",
        file: "LIBRARY.ELF",
        priority: Priority::Interactive,
        memory_limit: 16 * MIB,
        grants: &[],
        essential: false,
    },
    Manifest {
        name: "sharing",
        file: "SHARING.ELF",
        priority: Priority::Interactive,
        memory_limit: 16 * MIB,
        grants: &[],
        essential: false,
    },
    Manifest {
        name: "keys",
        file: "KEYS.ELF",
        // Opening the keys keeps a processor busy for seconds.
        priority: Priority::Batch,
        // A passphrase usually costs 64 MiB and at most 256, so that guessing
        // is expensive. The cell keeps both.
        memory_limit: 352 * MIB,
        grants: &[Grant::Random, Grant::Date],
        essential: false,
    },
    Manifest {
        name: "devices",
        file: "DEVICES.ELF",
        priority: Priority::Interactive,
        memory_limit: 32 * MIB,
        grants: &[
            Grant::Random,
            Grant::DeviceFiles(&["ESP32C3.EFW"]),
            Grant::Remote,
        ],
        essential: false,
    },
    Manifest {
        name: "automate",
        file: "AUTOMATE.ELF",
        priority: Priority::Interactive,
        memory_limit: 16 * MIB,
        grants: &[],
        essential: false,
    },
    Manifest {
        name: "tasks",
        file: "TASKS.ELF",
        priority: Priority::Interactive,
        memory_limit: 16 * MIB,
        grants: &[],
        essential: false,
    },
    Manifest {
        name: "workshop",
        file: "WORKSHOP.ELF",
        priority: Priority::Interactive,
        memory_limit: 16 * MIB,
        grants: &[],
        essential: false,
    },
    // A photo of a phone needs this much while it is made smaller.
    Manifest {
        name: "analysis",
        file: "ANALYSIS.ELF",
        priority: Priority::Interactive,
        memory_limit: 64 * MIB,
        grants: &[],
        essential: false,
    },
    Manifest {
        name: "updates",
        file: "UPDATES.ELF",
        priority: Priority::Interactive,
        memory_limit: 16 * MIB,
        grants: &[Grant::Updates],
        essential: false,
    },
    // It reads what servers of any site send, so it shares no cell with what
    // EvolOS fetches for itself.
    Manifest {
        name: "web",
        file: "FETCHER.ELF",
        priority: Priority::Interactive,
        memory_limit: 24 * MIB,
        grants: &[Grant::Date, Grant::Random],
        essential: false,
    },
    // It reads what everybody nearby can send, so it reaches no card, no disk
    // and no network.
    Manifest {
        name: "wifi",
        file: "WIFI.ELF",
        priority: Priority::Interactive,
        memory_limit: 24 * MIB,
        grants: &[Grant::Random],
        essential: false,
    },
    // It hears everything that plays, so it reaches nothing else.
    Manifest {
        name: "sound",
        file: "SOUND.ELF",
        priority: Priority::Driver,
        memory_limit: 8 * MIB,
        grants: &[],
        essential: false,
    },
    // It reads files that strangers made, so it reaches only the open one. Its
    // heap grows in large steps.
    Manifest {
        name: "player",
        file: "PLAYER.ELF",
        priority: Priority::Interactive,
        memory_limit: 64 * MIB,
        grants: &[],
        essential: false,
    },
    // It holds a copy of the screen and talks to another computer, so it reaches
    // nothing else. It starts for one session.
    Manifest {
        name: REMOTE_CELL,
        file: "REMOTE.ELF",
        priority: Priority::Interactive,
        memory_limit: 16 * MIB,
        grants: &[],
        essential: false,
    },
    // The picture and one that arrives, with the packets of the camera.
    Manifest {
        name: "camera",
        file: "CAMERA.ELF",
        priority: Priority::Driver,
        memory_limit: 16 * MIB,
        grants: &[Grant::Loan],
        essential: false,
    },
    view(0),
    view(1),
    view(2),
    view(3),
    Manifest {
        name: "install",
        file: "INSTALL.ELF",
        priority: Priority::Interactive,
        memory_limit: 32 * MIB,
        grants: &[Grant::Install],
        essential: false,
    },
    Manifest {
        name: "trial",
        file: INTERPRETER,
        priority: Priority::Driver,
        memory_limit: PROGRAM_MEMORY,
        grants: &[Grant::Loan],
        essential: false,
    },
    kept_driver(0),
    kept_driver(1),
    kept_driver(2),
    kept_driver(3),
];

/// Shows web pages.
const PAGE: &str = "PAGE.ELF";
/// Shows views that EvolOS made.
const MADE: &str = "MADE.ELF";
/// Shows a camera.
const VIEWER: &str = "VIEWER.ELF";
/// Shows the screen of another computer.
const AFAR: &str = "AFAR.ELF";
/// Sends this screen to another computer. It has no rights, so its name decides.
const REMOTE_CELL: &str = "remote";

/// What runs in the cell of a view, and how much memory it may take.
pub const fn program_of_view(kind: ViewKind) -> (&'static str, u64) {
    match kind {
        ViewKind::Page => (PAGE, 256 * MIB),
        ViewKind::Made => (MADE, 48 * MIB),
        ViewKind::Camera => (VIEWER, 32 * MIB),
        ViewKind::Remote => (AFAR, 64 * MIB),
    }
}

/// The program and its memory depend on the view.
const fn view(place: usize) -> Manifest {
    let (file, memory_limit) = program_of_view(ViewKind::Made);
    Manifest {
        name: VIEW_CELLS[place],
        file,
        priority: Priority::Interactive,
        memory_limit,
        grants: &[],
        essential: false,
    }
}

const fn kept_driver(number: usize) -> Manifest {
    Manifest {
        name: DRIVER_CELLS[number],
        file: INTERPRETER,
        priority: Priority::Driver,
        memory_limit: PROGRAM_MEMORY,
        grants: &[Grant::Loan],
        essential: false,
    }
}

/// The first cell for a driver that a person keeps.
pub const KEPT: usize = SERVICES.len() - DRIVER_CELLS.len();
/// The cell of a driver that a person tries.
pub const TRIAL: usize = KEPT - 1;
/// Installs EvolOS on a disk.
pub const INSTALLER: usize = TRIAL - 1;
/// The first cell for a view.
pub const VIEWS: usize = INSTALLER - VIEW_CELLS.len();
/// The driver of the camera that a person opened.
pub const CAMERA: usize = VIEWS - 1;
/// Sends this screen to a manager of the unit while it looks.
pub const REMOTE: usize = CAMERA - 1;
/// Those that the cell [`REMOTE`] talks to. It ends with any of them.
pub const AROUND_REMOTE: [&str; 3] = ["display", "network", "devices"];
pub const STORAGE: usize = 7;
/// The driver of the disks inside the PC.
pub const INNER_DISKS: usize = SERVICES.len() + {
    let mut index = 0;
    while !is_same(DRIVERS[index].cell.name, "nvme") {
        index += 1;
    }
    index
};

const fn is_same(one: &str, other: &str) -> bool {
    let (one, other) = (one.as_bytes(), other.as_bytes());
    let mut index = 0;
    while index < one.len() && index < other.len() && one[index] == other[index] {
        index += 1;
    }
    index == one.len() && index == other.len()
}

#[derive(Clone, Copy)]
pub struct Connection {
    pub cells: [&'static str; 2],
    pub service: Service,
}

pub const CONNECTIONS: &[Connection] = &{
    let mut all = [BETWEEN_SERVICES[0]; BETWEEN_SERVICES.len() + PROVIDED];
    let mut index = 0;
    while index < BETWEEN_SERVICES.len() {
        all[index] = BETWEEN_SERVICES[index];
        index += 1;
    }
    let mut driver = 0;
    while driver < DRIVERS.len() {
        let mut service = 0;
        while service < DRIVERS[driver].provides.len() {
            all[index] = DRIVERS[driver].connection(service);
            index += 1;
            service += 1;
        }
        driver += 1;
    }
    all
};

/// Services of all drivers together.
const PROVIDED: usize = {
    let mut count = 0;
    let mut driver = 0;
    while driver < DRIVERS.len() {
        count += DRIVERS[driver].provides.len();
        driver += 1;
    }
    count
};

const FOR_PAGES: Connection = Connection {
    cells: ["chat", "web"],
    service: Service::Web,
};

const BETWEEN_SERVICES: &[Connection] = &[
    Connection {
        cells: ["display", "chat"],
        service: Service::Window,
    },
    Connection {
        cells: ["chat", "picker"],
        service: Service::Model,
    },
    Connection {
        cells: ["chat", "picker"],
        service: Service::Models,
    },
    Connection {
        cells: ["picker", "model"],
        service: Service::LocalModel,
    },
    Connection {
        cells: ["chat", "network"],
        service: Service::Network,
    },
    Connection {
        cells: ["picker", "network"],
        service: Service::Connections,
    },
    Connection {
        cells: ["chat", "fetcher"],
        service: Service::Files,
    },
    Connection {
        cells: ["chat", "storage"],
        service: Service::Settings,
    },
    Connection {
        cells: ["fetcher", "network"],
        service: Service::Internet,
    },
    Connection {
        cells: ["chat", "clock"],
        service: Service::Time,
    },
    Connection {
        cells: ["fetcher", "clock"],
        service: Service::Time,
    },
    Connection {
        cells: ["clock", "network"],
        service: Service::TimeServers,
    },
    Connection {
        cells: ["chat", "library"],
        service: Service::Library,
    },
    Connection {
        cells: ["library", "fetcher"],
        service: Service::Files,
    },
    Connection {
        cells: ["library", "storage"],
        service: Service::ModelFiles,
    },
    Connection {
        cells: ["chat", "sharing"],
        service: Service::Sharing,
    },
    Connection {
        cells: ["sharing", "fetcher"],
        service: Service::Posts,
    },
    Connection {
        cells: ["chat", "keys"],
        service: Service::Keys,
    },
    Connection {
        cells: ["storage", "keys"],
        service: Service::KeyFile,
    },
    Connection {
        cells: ["picker", "keys"],
        service: Service::CloudModels,
    },
    Connection {
        cells: ["keys", "fetcher"],
        service: Service::CloudPosts,
    },
    Connection {
        cells: ["model", "storage"],
        service: Service::ModelFile,
    },
    Connection {
        cells: ["chat", "storage"],
        service: Service::Views,
    },
    Connection {
        cells: ["chat", "devices"],
        service: Service::Devices,
    },
    Connection {
        cells: ["devices", "network"],
        service: Service::DeviceConnections,
    },
    Connection {
        cells: ["devices", "network"],
        service: Service::UnitConnections,
    },
    Connection {
        cells: ["devices", "storage"],
        service: Service::DeviceList,
    },
    // So it can say when a manager saw this screen, also if the chat hangs.
    Connection {
        cells: ["devices", "clock"],
        service: Service::Time,
    },
    Connection {
        cells: ["automate", "devices"],
        service: Service::Control,
    },
    Connection {
        cells: ["chat", "automate"],
        service: Service::Automation,
    },
    Connection {
        cells: ["tasks", "storage"],
        service: Service::TaskFile,
    },
    Connection {
        cells: ["tasks", "clock"],
        service: Service::Time,
    },
    Connection {
        cells: ["chat", "tasks"],
        service: Service::Tasks,
    },
    // One for each part that can have tasks. The service says which part it is, so
    // each of them comes only once.
    Connection {
        cells: ["automate", "tasks"],
        service: Service::TasksOf(TaskPart::AUTOMATION),
    },
    Connection {
        cells: ["automate", "clock"],
        service: Service::Time,
    },
    Connection {
        cells: ["chat", "workshop"],
        service: Service::Workshop,
    },
    Connection {
        cells: ["workshop", "fetcher"],
        service: Service::Files,
    },
    Connection {
        cells: ["chat", "analysis"],
        service: Service::Analysis,
    },
    Connection {
        cells: ["analysis", "storage"],
        service: Service::Photos,
    },
    Connection {
        cells: ["chat", "updates"],
        service: Service::Updates,
    },
    Connection {
        cells: ["updates", "fetcher"],
        service: Service::Files,
    },
    // One for each file at a time.
    FOR_PAGES,
    FOR_PAGES,
    FOR_PAGES,
    FOR_PAGES,
    Connection {
        cells: ["web", "network"],
        service: Service::Sites,
    },
    Connection {
        cells: ["web", "clock"],
        service: Service::Time,
    },
    Connection {
        cells: ["chat", "wifi"],
        service: Service::Wifi,
    },
    Connection {
        cells: ["keys", "wifi"],
        service: Service::WifiKeys,
    },
    // Only for a network that a person let devices have.
    Connection {
        cells: ["devices", "keys"],
        service: Service::DeviceWifi,
    },
    Connection {
        cells: ["chat", "sound"],
        service: Service::Mixer,
    },
    Connection {
        cells: ["chat", "storage"],
        service: Service::OwnFiles,
    },
    Connection {
        cells: ["chat", "player"],
        service: Service::Player,
    },
    Connection {
        cells: ["storage", "player"],
        service: Service::OpenFile,
    },
    Connection {
        cells: ["player", "sound"],
        service: Service::Sound,
    },
    Connection {
        cells: ["install", "chat"],
        service: Service::Install,
    },
    Connection {
        cells: ["install", "storage"],
        service: Service::StartDisk,
    },
    Connection {
        cells: ["trial", "workshop"],
        service: Service::Trial,
    },
];

/// Names of the cells a cell can talk to. The channel of a view comes from the chat, and
/// those of the cell `remote` from the manager, for one session.
pub fn neighbours(name: &str) -> impl Iterator<Item = &'static str> {
    let given: &[&str] = match name {
        REMOTE_CELL => &AROUND_REMOTE,
        name if VIEW_CELLS.contains(&name) => &["chat"],
        _ => &[],
    };
    let is_first = |(index, connection): &(usize, &Connection)| {
        let mut before = CONNECTIONS[..*index].iter();
        !before.any(|other| other.cells == connection.cells)
    };
    let all = CONNECTIONS.iter().enumerate().filter(is_first);
    all.filter_map(move |(_, connection)| {
        let [a, b] = connection.cells;
        if a == name {
            Some(b)
        } else if b == name {
            Some(a)
        } else {
            None
        }
    })
    .chain(given.iter().copied())
}

#[cfg(test)]
mod tests {
    use super::*;
    use evolos_cell::api::{MAX_NAME, MAX_OBJECTS};
    use std::collections::HashSet;

    fn holders_of(is_meant: impl Fn(&Grant) -> bool) -> Vec<&'static str> {
        CELLS
            .iter()
            .filter(|cell| cell.grants.iter().any(&is_meant))
            .map(|cell| cell.name)
            .collect()
    }

    fn holders(grant: Grant) -> Vec<&'static str> {
        holders_of(|other| *other == grant)
    }

    fn drivers() -> Vec<&'static str> {
        DRIVERS.iter().map(|driver| driver.cell.name).collect()
    }

    fn device(vendor: u16, device: u16, class: u32) -> Device {
        Device {
            address: 0,
            vendor,
            device,
            class,
            revision: 0,
            subsystem: None,
        }
    }

    fn name_of_driver(device: Device) -> Option<&'static str> {
        driver_for(&device).map(|(index, _)| CELLS[index].name)
    }

    /// The manager creates both ends of each channel.
    #[test]
    fn all_cells_can_run_at_once() {
        let objects = 3 * CELLS.len() + 2 * CONNECTIONS.len();
        let for_devices_and_changes = MAX_OBJECTS / 4;
        assert!(
            objects + for_devices_and_changes <= MAX_OBJECTS,
            "{objects}"
        );
    }

    #[test]
    fn the_right_to_device_memory_names_the_risk() {
        assert!(Grant::Dma.description(false).contains("all memory"));
        assert!(Grant::Dma.description(true).contains("nothing else"));
    }

    #[test]
    fn dangerous_rights_stay_where_they_belong() {
        assert_eq!(
            holders(Grant::Dma),
            [
                "hda", "nvme", "e1000e", "igc", "iwm", "iwx", "virtnet", "usb"
            ]
        );
        assert_eq!(
            holders_of(|grant| matches!(grant, Grant::Device(_))),
            drivers()
        );
        assert_eq!(holders(Grant::Device(&[Match::Ps2])), ["ps2"]);
        assert_eq!(holders(Grant::Screen), ["display"]);
        assert_eq!(holders(Grant::Control), ["chat"]);
        assert_eq!(holders(Grant::Remote), ["devices"]);
        let restarts = CELLS.iter().filter(|cell| may_restart(cell.grants));
        let restarts: Vec<_> = restarts.map(|cell| cell.name).collect();
        assert_eq!(restarts, ["chat", "devices"]);
        assert_eq!(holders(Grant::Hardware), ["chat", "storage"]);
    }

    #[test]
    fn the_model_only_reads_its_file_and_answers_the_picker() {
        assert_eq!(holders(Grant::ModelFile), ["model"]);
        let model = CELLS.iter().find(|cell| cell.name == "model").unwrap();
        assert_eq!(model.grants, [Grant::ModelFile]);
        assert_eq!(
            neighbours("model").collect::<Vec<_>>(),
            ["picker", "storage"]
        );
        let between = |it: &&Connection| it.cells == ["model", "storage"];
        let mut all = CONNECTIONS.iter().filter(between);
        assert_eq!(all.next().unwrap().service, Service::ModelFile);
        assert!(all.next().is_none());
    }

    #[test]
    fn the_picker_holds_no_rights_at_all() {
        let picker = CELLS.iter().find(|cell| cell.name == "picker").unwrap();
        assert!(picker.grants.is_empty() && !picker.essential);
        assert_eq!(
            neighbours("picker").collect::<Vec<_>>(),
            ["chat", "model", "network", "keys"]
        );
        let chat: Vec<_> = neighbours("chat").collect();
        assert_eq!(
            chat,
            [
                "display", "picker", "network", "fetcher", "storage", "clock", "library",
                "sharing", "keys", "devices", "automate", "tasks", "workshop", "analysis",
                "updates", "web", "wifi", "sound", "player", "install"
            ]
        );
    }

    #[test]
    fn the_fetcher_and_the_clock_know_little() {
        assert_eq!(holders(Grant::Date), ["fetcher", "clock", "keys", "web"]);
        assert_eq!(
            holders(Grant::Random),
            ["fetcher", "keys", "devices", "web", "wifi"]
        );
        let around: [(&str, &[&str]); 3] = [
            (
                "fetcher",
                &[
                    "chat", "network", "clock", "library", "sharing", "keys", "workshop", "updates",
                ],
            ),
            (
                "clock",
                &[
                    "chat", "fetcher", "network", "devices", "tasks", "automate", "web",
                ],
            ),
            ("web", &["chat", "network", "clock"]),
        ];
        for (name, all) in around {
            let cell = CELLS.iter().find(|cell| cell.name == name).unwrap();
            let expected: &[Grant] = match name {
                "clock" => &[Grant::Date],
                _ => &[Grant::Date, Grant::Random],
            };
            assert_eq!(cell.grants, expected);
            assert!(!cell.essential);
            assert_eq!(neighbours(name).collect::<Vec<_>>(), all);
        }
    }

    #[test]
    fn updates_only_hands_files_to_the_manager() {
        assert_eq!(holders(Grant::Updates), ["updates"]);
        let updates = CELLS.iter().find(|cell| cell.name == "updates").unwrap();
        assert_eq!(updates.grants, [Grant::Updates]);
        assert!(!updates.essential);
        let around: Vec<_> = neighbours("updates").collect();
        assert_eq!(around, ["chat", "fetcher"]);
    }

    #[test]
    fn the_library_holds_no_rights_at_all() {
        let library = CELLS.iter().find(|cell| cell.name == "library").unwrap();
        assert!(library.grants.is_empty() && !library.essential);
        assert_eq!(
            neighbours("library").collect::<Vec<_>>(),
            ["chat", "fetcher", "storage"]
        );
    }

    #[test]
    fn only_the_sharing_cell_can_send_something_away() {
        let sharing = CELLS.iter().find(|cell| cell.name == "sharing").unwrap();
        assert!(sharing.grants.is_empty() && !sharing.essential);
        let around: Vec<_> = neighbours("sharing").collect();
        assert_eq!(around, ["chat", "fetcher"]);
        let mut posts = CONNECTIONS.iter().filter(|it| it.service == Service::Posts);
        assert_eq!(posts.next().unwrap().cells, ["sharing", "fetcher"]);
        assert!(posts.next().is_none());
    }

    #[test]
    fn only_the_keys_open_the_way_to_the_cloud() {
        let keys = CELLS.iter().find(|cell| cell.name == "keys").unwrap();
        assert_eq!(keys.grants, [Grant::Random, Grant::Date]);
        assert!(!keys.essential);
        let around: Vec<_> = neighbours("keys").collect();
        assert_eq!(
            around,
            ["chat", "storage", "picker", "fetcher", "wifi", "devices"]
        );
        for (service, cells) in [
            (Service::CloudPosts, ["keys", "fetcher"]),
            (Service::KeyFile, ["storage", "keys"]),
        ] {
            let mut all = CONNECTIONS.iter().filter(|it| it.service == service);
            assert_eq!(all.next().unwrap().cells, cells);
            assert!(all.next().is_none());
        }
    }

    /// It carries passwords, so neither a view nor Automation nor a web page gets it.
    #[test]
    fn only_device_management_gets_a_wifi_password_for_devices() {
        let is_meant = |it: &&Connection| it.service == Service::DeviceWifi;
        let mut all = CONNECTIONS.iter().filter(is_meant);
        assert_eq!(all.next().unwrap().cells, ["devices", "keys"]);
        assert!(all.next().is_none());
        // Nothing else goes between the two.
        let between = |it: &&Connection| {
            let mut cells = it.cells;
            cells.sort_unstable();
            cells == ["devices", "keys"]
        };
        assert_eq!(CONNECTIONS.iter().filter(between).count(), 1);
    }

    #[test]
    fn what_strangers_send_by_radio_reaches_no_device() {
        let wifi = CELLS.iter().find(|cell| cell.name == "wifi").unwrap();
        assert_eq!(wifi.grants, [Grant::Random]);
        assert!(!wifi.essential);
        let around: Vec<_> = neighbours("wifi").collect();
        assert_eq!(around, ["chat", "keys", "iwm", "iwx"]);
        for driver in ["iwm", "iwx"] {
            let around: Vec<_> = neighbours(driver).collect();
            assert_eq!(around, ["network", "wifi"]);
        }
        let readers = holders_of(|grant| matches!(grant, Grant::DeviceFiles(_)));
        assert_eq!(readers, ["devices", "iwm", "iwx"]);
        // None of them can read the files of another.
        for (driver, start) in [("iwm", "IWM"), ("iwx", "IWX")] {
            let driver = CELLS.iter().find(|cell| cell.name == driver).unwrap();
            assert!(driver.grants.iter().all(|grant| match grant {
                Grant::DeviceFiles(names) => names.iter().all(|name| name.starts_with(start)),
                _ => true,
            }));
        }
        for (service, expected) in [
            (Service::Radio, &[["iwm", "wifi"], ["iwx", "wifi"]][..]),
            (Service::Wifi, &[["chat", "wifi"]]),
            (Service::WifiKeys, &[["keys", "wifi"]]),
        ] {
            let all = CONNECTIONS.iter().filter(|it| it.service == service);
            assert_eq!(all.map(|it| it.cells).collect::<Vec<_>>(), expected);
        }
    }

    /// It hears calls and music, so it could tell nobody.
    #[test]
    fn the_sound_holds_no_rights_at_all() {
        let sound = CELLS.iter().find(|cell| cell.name == "sound").unwrap();
        assert!(sound.grants.is_empty() && !sound.essential);
        assert_eq!(
            neighbours("sound").collect::<Vec<_>>(),
            ["chat", "player", "hda"]
        );
        assert_eq!(neighbours("hda").collect::<Vec<_>>(), ["sound"]);
    }

    /// Without a connection, a cell has no channel to ask on.
    #[test]
    fn only_the_player_may_play_and_only_the_chat_sets_the_volume() {
        for (service, expected) in [
            (Service::Sound, ["player", "sound"]),
            (Service::Mixer, ["chat", "sound"]),
        ] {
            let all = CONNECTIONS.iter().filter(|it| it.service == service);
            let all: Vec<_> = all.map(|it| it.cells).collect();
            assert_eq!(all, [expected], "{service:?}");
        }
    }

    /// A damaged file could take it over.
    #[test]
    fn the_player_holds_no_rights_at_all() {
        let player = CELLS.iter().find(|cell| cell.name == "player").unwrap();
        assert!(player.grants.is_empty() && !player.essential);
        let around: Vec<_> = neighbours("player").collect();
        assert_eq!(around, ["chat", "storage", "sound"]);
    }

    #[test]
    fn a_driver_gets_device_memory_after_everything_else() {
        for driver in DRIVERS {
            let mut grants = driver.cell.grants.iter();
            let place = grants.position(|grant| *grant == Grant::Dma);
            assert!(place.is_none_or(|place| place + 1 == driver.cell.grants.len()));
        }
    }

    #[test]
    fn the_devices_only_reach_the_home_network_and_what_is_plugged_in() {
        let devices = CELLS.iter().find(|cell| cell.name == "devices").unwrap();
        // The firmware for new boards is the only file it can read.
        let firmware = Grant::DeviceFiles(&["ESP32C3.EFW"]);
        assert_eq!(devices.grants, [Grant::Random, firmware, Grant::Remote]);
        assert!(!devices.essential);
        let around: Vec<_> = neighbours("devices").collect();
        let expected = [
            "chat", "network", "storage", "clock", "automate", "keys", "usb",
        ];
        assert_eq!(around, expected);
        let mut ports = CONNECTIONS
            .iter()
            .filter(|it| it.service == Service::Serial);
        assert!(ports.all(|it| it.cells == ["usb", "devices"]));
    }

    #[test]
    fn automation_reaches_devices_only_through_device_management() {
        let automate = CELLS.iter().find(|cell| cell.name == "automate").unwrap();
        assert!(automate.grants.is_empty() && !automate.essential);
        let around: Vec<_> = neighbours("automate").collect();
        assert_eq!(around, ["devices", "chat", "tasks", "clock"]);
        let between = |it: &&Connection| it.cells == ["automate", "devices"];
        let mut all = CONNECTIONS.iter().filter(between);
        assert_eq!(all.next().unwrap().service, Service::Control);
        assert!(all.next().is_none());
    }

    /// The cell `tasks` cannot tell two parts apart if both come with the same
    /// service, and a part must not come with that of another one.
    #[test]
    fn each_part_has_its_own_way_to_its_tasks() {
        let tasks = CELLS.iter().find(|cell| cell.name == "tasks").unwrap();
        assert!(tasks.grants.is_empty() && !tasks.essential);
        let around: Vec<_> = neighbours("tasks").collect();
        assert_eq!(around, ["storage", "clock", "chat", "automate"]);
        let parts = CONNECTIONS.iter().filter_map(|it| match it.service {
            Service::TasksOf(part) => Some((it.cells, part)),
            _ => None,
        });
        let expected = [(["automate", "tasks"], TaskPart::AUTOMATION)];
        assert_eq!(parts.collect::<Vec<_>>(), expected);
        for (service, cells) in [
            (Service::Tasks, ["chat", "tasks"]),
            (Service::TaskFile, ["tasks", "storage"]),
        ] {
            let mut all = CONNECTIONS.iter().filter(|it| it.service == service);
            assert_eq!(all.next().unwrap().cells, cells);
            assert!(all.next().is_none());
        }
    }

    #[test]
    fn the_workshop_reaches_no_device_and_a_trial_nothing_else() {
        let workshop = CELLS.iter().find(|cell| cell.name == "workshop").unwrap();
        assert!(workshop.grants.is_empty() && !workshop.essential);
        let around: Vec<_> = neighbours("workshop").collect();
        assert_eq!(around, ["chat", "fetcher", "trial"]);

        assert_eq!(CELLS[TRIAL].name, "trial");
        assert_eq!(neighbours("trial").collect::<Vec<_>>(), ["workshop"]);
        let kept = KEPT..KEPT + DRIVER_CELLS.len();
        for (index, name) in kept.clone().zip(DRIVER_CELLS) {
            assert_eq!(CELLS[index].name, name);
            assert_eq!(neighbours(name).count(), 0);
        }
        assert_eq!(holders(Grant::Loan).len(), 2 + kept.len());
        for index in kept.chain([TRIAL, CAMERA]) {
            assert_eq!(CELLS[index].grants, [Grant::Loan]);
            assert!(program(index).is_none());
        }
        // The manager gives this one together with the device.
        assert!(CONNECTIONS.iter().all(|it| it.service != Service::Usb));
    }

    /// It reads photos of any origin and answers from the web.
    #[test]
    fn the_analysis_only_reads_photos_and_answers_the_chat() {
        let analysis = CELLS.iter().find(|cell| cell.name == "analysis").unwrap();
        assert!(analysis.grants.is_empty() && !analysis.essential);
        let around: Vec<_> = neighbours("analysis").collect();
        assert_eq!(around, ["chat", "storage"]);
        let mut all = CONNECTIONS
            .iter()
            .filter(|it| it.cells == ["analysis", "storage"]);
        assert_eq!(all.next().unwrap().service, Service::Photos);
        assert!(all.next().is_none());
    }

    #[test]
    fn a_view_has_nothing_but_the_way_to_the_chat() {
        for (index, name) in (VIEWS..INSTALLER).zip(VIEW_CELLS) {
            let cell = &CELLS[index];
            assert_eq!(cell.name, name);
            assert!(cell.grants.is_empty() && !cell.essential);
            assert_eq!(neighbours(name).collect::<Vec<_>>(), ["chat"]);
            assert!(program(index).is_none());
        }
        assert_eq!(CELLS[CAMERA].name, "camera");
        assert_eq!(neighbours("camera").count(), 0);
        // The chat opens this one, and the manager passes it on. For a camera, it
        // adds one between its two cells.
        assert!(CONNECTIONS.iter().all(|it| it.service != Service::Camera));
        assert!(CONNECTIONS.iter().all(|it| it.service != Service::View));
    }

    /// It sees everything on this screen, and another computer talks to it.
    #[test]
    fn whatever_shows_this_screen_to_others_holds_no_rights_at_all() {
        let remote = &CELLS[REMOTE];
        assert_eq!((remote.name, remote.file), ("remote", "REMOTE.ELF"));
        assert!(remote.grants.is_empty() && !remote.essential);
        assert!(program(REMOTE).is_none());
        // Nobody starts it but the manager for one session, and never again by itself.
        assert!(!remote.is_needed(true) && remote.is_for_a_person());
        let around: Vec<_> = neighbours("remote").collect();
        assert_eq!(around, ["display", "network", "devices"]);
        let mut around = AROUND_REMOTE.iter();
        assert!(around.all(|name| CELLS.iter().any(|cell| cell.name == *name)));
        // Nobody has these channels all the time.
        let is_for_a_session = |service| {
            matches!(
                service,
                Service::PassedLine(_) | Service::Session(_) | Service::Show | Service::Operate
            )
        };
        let mut all = CONNECTIONS.iter();
        assert!(all.all(|it| !is_for_a_session(it.service) && !it.cells.contains(&"remote")));
        assert_eq!(
            program_of_view(ViewKind::Remote),
            ("AFAR.ELF", 64 * MIB),
            "the other side has the cell of a view, and so no rights either"
        );
    }

    /// The display holds the window and one copy, also of the largest screen that is
    /// shown to others.
    #[test]
    fn the_display_has_room_for_a_copy_of_the_screen() {
        let display = CELLS.iter().find(|cell| cell.name == "display").unwrap();
        let picture = 4096 * 2304 * 4;
        assert!(2 * picture + 8 * MIB <= display.memory_limit);
    }

    #[test]
    fn what_a_person_opens_says_nothing_about_a_version() {
        let cells = CELLS.iter().filter(|cell| !cell.speaks_for_the_version());
        let mut silent = vec!["remote", "camera"];
        silent.extend(VIEW_CELLS);
        silent.extend(["install", "trial"]);
        silent.extend(DRIVER_CELLS);
        assert_eq!(cells.map(|cell| cell.name).collect::<Vec<_>>(), silent);
    }

    #[test]
    fn only_the_storage_writes_to_disks() {
        assert_eq!(holders(Grant::SavedFiles), ["storage"]);
        let storage = CELLS.iter().find(|cell| cell.name == "storage").unwrap();
        assert_eq!(storage.grants, [Grant::SavedFiles, Grant::Hardware]);
        assert_eq!(
            neighbours("storage").collect::<Vec<_>>(),
            [
                "chat", "library", "keys", "model", "devices", "tasks", "analysis", "player",
                "install", "nvme", "usb"
            ]
        );
        assert_eq!(neighbours("nvme").collect::<Vec<_>>(), ["storage"]);
        assert_eq!(
            neighbours("usb").collect::<Vec<_>>(),
            ["display", "storage", "devices"]
        );
        let mut disks = CONNECTIONS.iter();
        assert!(disks.all(|it| it.service != Service::Blocks || it.cells[1] == "storage"));
        assert_eq!(CELLS[STORAGE].name, "storage");
    }

    #[test]
    fn the_installer_gets_only_the_disk_that_a_person_chose() {
        let installer = &CELLS[INSTALLER];
        assert_eq!(installer.name, "install");
        assert_eq!(installer.grants, [Grant::Install]);
        assert_eq!(holders(Grant::Install), ["install"]);
        assert!(!installer.essential && program(INSTALLER).is_none());
        assert_eq!(
            neighbours("install").collect::<Vec<_>>(),
            ["chat", "storage"]
        );
        // The manager gives it the disk.
        let mut around = CONNECTIONS.iter().filter(|it| it.cells[0] == "install");
        assert!(around.all(|it| [Service::Install, Service::StartDisk].contains(&it.service)));
        let inner = Grant::Device(&[Match::PciClass(0x01_0802)]);
        assert!(CELLS[INNER_DISKS].grants.contains(&inner));
    }

    #[test]
    fn the_network_holds_no_rights_to_hardware() {
        let network = CELLS.iter().find(|cell| cell.name == "network").unwrap();
        assert_eq!(network.grants, [Grant::NetworkCards]);
        assert_eq!(
            neighbours("network").collect::<Vec<_>>(),
            [
                "chat", "picker", "fetcher", "clock", "devices", "web", "e1000e", "igc", "iwm",
                "iwx", "virtnet"
            ]
        );
        assert_eq!(neighbours("virtnet").collect::<Vec<_>>(), ["network"]);
    }

    #[test]
    fn a_program_drives_nothing_that_reaches_all_memory() {
        let cells = (0..CELLS.len()).filter(|cell| program(*cell).is_some());
        let names: Vec<&str> = cells.map(|cell| CELLS[cell].name).collect();
        assert_eq!(names, ["ps2"]);
        for driver in DRIVERS.iter().filter(|driver| driver.program.is_some()) {
            assert!(!driver.cell.grants.contains(&Grant::Dma));
        }
    }

    #[test]
    fn devices_get_their_driver() {
        assert_eq!(
            name_of_driver(device(0x8086, 0xA12F, 0x0C_0330)),
            Some("usb")
        );
        assert_eq!(
            name_of_driver(device(0x1AF4, 0x1000, 0x02_0000)),
            Some("virtnet")
        );
        assert_eq!(
            name_of_driver(device(0x1AF4, 0x1041, 0x02_0000)),
            Some("virtnet")
        );
        let disk = device(0x144D, 0xA804, 0x01_0802);
        assert_eq!(name_of_driver(disk), Some("nvme"));
        assert_eq!(
            name_of_driver(device(0x8086, 0xA2F0, 0x04_0300)),
            Some("hda")
        );
        assert_eq!(name_of_driver(device(0x8086, 0xA282, 0x01_0601)), None);
        for id in [0x10D3, 0x15B8, 0x15BE] {
            assert_eq!(
                name_of_driver(device(0x8086, id, 0x02_0000)),
                Some("e1000e")
            );
        }
        for id in [0x15F2, 0x5502, 0x125C] {
            assert_eq!(name_of_driver(device(0x8086, id, 0x02_0000)), Some("igc"));
        }
        for id in [0x2723, 0x2725, 0xA0F0, 0x51F0] {
            assert_eq!(name_of_driver(device(0x8086, id, 0x02_8000)), Some("iwx"));
        }
        for id in [0x08B1, 0x095A, 0x3166, 0x24FB] {
            assert_eq!(name_of_driver(device(0x8086, id, 0x02_8000)), Some("iwm"));
        }
        assert_eq!(name_of_driver(device(0x1AF4, 0x1042, 0x01_0000)), None);
        assert_eq!(name_of_driver(device(0x8086, 0x1041, 0x02_0000)), None);
        assert_eq!(name_of_driver(device(0x8086, 0x1000, 0x02_0000)), None);
        assert_eq!(name_of_driver(device(0x8086, 0x0001, 0x0C_0320)), None);
    }

    #[test]
    fn drivers_are_only_needed_with_their_device() {
        let unneeded: Vec<&str> = CELLS
            .iter()
            .filter(|cell| !cell.is_needed(false))
            .map(|cell| cell.name)
            .collect();
        assert_eq!(unneeded[..2], ["remote", "camera"]);
        assert_eq!(unneeded[2..6], VIEW_CELLS);
        assert_eq!(unneeded[6..8], ["install", "trial"]);
        assert_eq!(unneeded[8..12], DRIVER_CELLS);
        assert_eq!(
            unneeded[12..],
            [
                "hda", "nvme", "e1000e", "igc", "iwm", "iwx", "virtnet", "usb"
            ]
        );
        let waits_for_a_person =
            |cell: &Manifest| cell.is_for_a_person() || VIEW_CELLS.contains(&cell.name);
        let is_right = |cell: &Manifest| cell.is_needed(true) != waits_for_a_person(cell);
        assert!(CELLS.iter().all(is_right));
    }

    #[test]
    fn the_more_exact_match_wins() {
        let found = device(0x8086, 0xA12F, 0x0C_0330);
        let exact = Match::Pci {
            vendor: 0x8086,
            device: 0xA12F,
        };
        assert!(exact.exactness(&found) > Match::PciClass(0x0C_0330).exactness(&found));
        assert_eq!(Match::PciClass(0x0C_0320).exactness(&found), None);
    }

    #[test]
    fn no_two_drivers_claim_the_same_device_equally() {
        let matches = CELLS
            .iter()
            .flat_map(|cell| cell.grants)
            .flat_map(|grant| match grant {
                Grant::Device(matches) => *matches,
                _ => &[],
            });
        let mut fixed = HashSet::new();
        for entry in matches {
            let examples = match *entry {
                Match::Pci { vendor, device: id } => vec![device(vendor, id, 0)],
                Match::PciClass(class) => vec![device(0xFFFF, 0, class)],
                Match::Virtio(1) => vec![device(0x1AF4, 0x1000, 0), device(0x1AF4, 0x1041, 0)],
                Match::Virtio(kind) => vec![device(0x1AF4, 0x1040 + kind, 0)],
                Match::Ps2 => {
                    assert!(fixed.insert("ps2"));
                    continue;
                }
            };
            for example in examples {
                assert_eq!(claims(&example).count(), 1, "{entry:?}");
            }
        }
    }

    #[test]
    fn names_and_connections_fit_together() {
        let names: HashSet<&str> = CELLS.iter().map(|cell| cell.name).collect();
        assert_eq!(names.len(), CELLS.len());
        for cell in CELLS {
            // The stick has file names with up to eight characters.
            assert!(cell.name.len() <= MAX_NAME.min(8));
            let file = match cell.grants {
                [Grant::Loan] if cell.name != "camera" => INTERPRETER.into(),
                _ if VIEW_CELLS.contains(&cell.name) => MADE.into(),
                _ if cell.name == "web" => "FETCHER.ELF".into(),
                _ => format!("{}.ELF", cell.name.to_uppercase()),
            };
            assert_eq!(cell.file, file);
        }
        for connection in CONNECTIONS {
            let [a, b] = connection.cells;
            assert!(a != b && names.contains(a) && names.contains(b));
        }
    }
}
