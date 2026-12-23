//! Which cells exist and what each of them may do. Nothing else decides this.

use evolos_cell::api::Priority;
use evolos_protocol::Service;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Grant {
    Screen,
    KeyboardPorts,
    UsbControllers,
    /// Memory for devices. Without an IOMMU, such a device can reach all memory.
    Dma,
    ModelFile,
    /// Facts about the PC and the list of cells.
    Overview,
    /// Asking the manager to end cells and to switch off.
    Control,
}

impl Grant {
    /// Shown to the user, so it names the risk.
    pub const fn description(self) -> &'static str {
        match self {
            Grant::Screen => "draw on the screen",
            Grant::KeyboardPorts => "keyboard ports",
            Grant::UsbControllers => "USB controllers",
            Grant::Dma => "device memory (can reach all memory, no IOMMU yet)",
            Grant::ModelFile => "read the model file",
            Grant::Overview => "see the list of cells",
            Grant::Control => "ask to end cells and to switch off",
        }
    }
}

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

const MIB: u64 = 1 << 20;

pub const CELLS: &[Manifest] = &[
    Manifest {
        name: "display",
        file: "DISPLAY.ELF",
        priority: Priority::Driver,
        memory_limit: 64 * MIB,
        grants: &[Grant::Screen],
        essential: true,
    },
    Manifest {
        name: "ps2",
        file: "PS2.ELF",
        priority: Priority::Driver,
        memory_limit: 4 * MIB,
        grants: &[Grant::KeyboardPorts],
        essential: false,
    },
    Manifest {
        name: "usb",
        file: "USB.ELF",
        priority: Priority::Driver,
        memory_limit: 16 * MIB,
        grants: &[Grant::UsbControllers, Grant::Dma],
        essential: false,
    },
    Manifest {
        name: "chat",
        file: "CHAT.ELF",
        priority: Priority::Interactive,
        memory_limit: 64 * MIB,
        grants: &[Grant::Overview, Grant::Control],
        essential: true,
    },
    Manifest {
        name: "model",
        file: "MODEL.ELF",
        priority: Priority::Batch,
        memory_limit: 1024 * MIB,
        grants: &[Grant::ModelFile],
        essential: false,
    },
];

pub struct Connection {
    pub cells: [&'static str; 2],
    pub service: Service,
}

pub const CONNECTIONS: &[Connection] = &[
    Connection {
        cells: ["ps2", "display"],
        service: Service::Input,
    },
    Connection {
        cells: ["usb", "display"],
        service: Service::Input,
    },
    Connection {
        cells: ["display", "chat"],
        service: Service::Window,
    },
    Connection {
        cells: ["chat", "model"],
        service: Service::Model,
    },
];

pub const MODEL_FILE: &str = "MODEL.NRM";

/// Names of the cells a cell can talk to.
pub fn neighbours(name: &str) -> impl Iterator<Item = &'static str> {
    CONNECTIONS.iter().filter_map(move |connection| {
        let [a, b] = connection.cells;
        if a == name {
            Some(b)
        } else if b == name {
            Some(a)
        } else {
            None
        }
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use evolos_cell::api::MAX_NAME;
    use std::collections::HashSet;

    fn holders(grant: Grant) -> Vec<&'static str> {
        CELLS
            .iter()
            .filter(|cell| cell.grants.contains(&grant))
            .map(|cell| cell.name)
            .collect()
    }

    #[test]
    fn dangerous_rights_stay_where_they_belong() {
        assert_eq!(holders(Grant::Dma), ["usb"]);
        assert_eq!(holders(Grant::UsbControllers), ["usb"]);
        assert_eq!(holders(Grant::KeyboardPorts), ["ps2"]);
        assert_eq!(holders(Grant::Screen), ["display"]);
        assert_eq!(holders(Grant::Control), ["chat"]);
    }

    #[test]
    fn the_model_only_reads_its_file_and_talks_to_the_chat() {
        assert_eq!(holders(Grant::ModelFile), ["model"]);
        let model = CELLS.iter().find(|cell| cell.name == "model").unwrap();
        assert_eq!(model.grants, [Grant::ModelFile]);
        assert_eq!(neighbours("model").collect::<Vec<_>>(), ["chat"]);
    }

    #[test]
    fn names_and_connections_fit_together() {
        let names: HashSet<&str> = CELLS.iter().map(|cell| cell.name).collect();
        assert_eq!(names.len(), CELLS.len());
        for cell in CELLS {
            assert!(cell.name.len() <= MAX_NAME);
            assert_eq!(cell.file, format!("{}.ELF", cell.name.to_uppercase()));
        }
        for connection in CONNECTIONS {
            let [a, b] = connection.cells;
            assert!(a != b && names.contains(a) && names.contains(b));
        }
    }
}
