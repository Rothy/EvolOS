//! Turns every `driver.toml` into an entry of `DRIVERS`, see
//! `drivers/README.md`.

use serde::Deserialize;
use std::{
    env,
    fmt::Write,
    fs,
    path::{Path, PathBuf},
};

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Driver {
    /// The file `program.js` in the same folder.
    #[serde(skip)]
    program: Option<PathBuf>,
    name: String,
    /// For the signed list of drivers, see `tools/drivers.py`.
    version: Option<u32>,
    interface: Option<u32>,
    memory_mib: u64,
    rights: Vec<Right>,
    provides: Vec<Provides>,
    /// Files from the stick that the device needs, see `tools/firmware.py`.
    #[serde(default)]
    files: Vec<String>,
    r#match: Vec<Match>,
}

#[derive(Deserialize, PartialEq)]
#[serde(rename_all = "kebab-case")]
enum Right {
    Device,
    DeviceMemory,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "kebab-case")]
enum Provides {
    Input,
    Frames,
    Blocks,
    Serial,
    Radio,
    Speakers,
}

#[derive(Deserialize)]
struct Match {
    #[serde(flatten)]
    device: Device,
    #[serde(rename = "status")]
    _status: Status,
}

#[derive(Deserialize)]
#[serde(tag = "bus", rename_all = "kebab-case", deny_unknown_fields)]
enum Device {
    Pci {
        class: Option<String>,
        vendor: Option<String>,
        device: Option<String>,
    },
    Virtio {
        id: u16,
    },
    Platform {
        id: String,
    },
    Usb {
        vendor: String,
        device: String,
    },
}

#[derive(Deserialize)]
#[serde(rename_all = "kebab-case")]
enum Status {
    Tested,
    Reported,
    Untested,
}

fn main() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../drivers");
    println!("cargo::rerun-if-changed=build.rs");
    println!("cargo::rerun-if-changed={}", root.display());
    let mut files = Vec::new();
    for function in folders(&root) {
        for driver in folders(&function) {
            files.push(driver.join("driver.toml"));
        }
    }
    // The manifest names the driver for cameras itself.
    files.retain(|file| file.exists());
    files.sort();

    let mut code = String::from("pub const DRIVERS: &[Driver] = &[\n");
    for file in files {
        let text =
            fs::read_to_string(&file).unwrap_or_else(|error| panic!("{}: {error}", file.display()));
        let mut driver: Driver =
            toml::from_str(&text).unwrap_or_else(|error| panic!("{}: {error}", file.display()));
        driver.program = Some(file.with_file_name("program.js")).filter(|file| file.exists());
        if !is_shared(&driver, &file) {
            write_driver(&mut code, &driver);
        }
    }
    code.push_str("];\n");
    let target = Path::new(&env::var("OUT_DIR").unwrap()).join("drivers.rs");
    fs::write(target, code).unwrap();
}

fn folders(path: &Path) -> Vec<PathBuf> {
    fs::read_dir(path)
        .unwrap()
        .map(|entry| entry.unwrap().path())
        .filter(|path| path.is_dir())
        .collect()
}

/// A program for a device on USB or PCI belongs to the people who have it, so it
/// is no part of EvolOS.
fn is_shared(driver: &Driver, file: &Path) -> bool {
    let is_there = |entry: &Match| match &entry.device {
        Device::Usb { vendor, device } => Some((hex(vendor, 4), hex(device, 4))),
        Device::Pci {
            class: None,
            vendor: Some(vendor),
            device: Some(device),
        } if is_in_folder(file, "pci") => Some((hex(vendor, 4), hex(device, 4))),
        _ => None,
    };
    let count = driver.r#match.iter().filter_map(is_there).count();
    let rights: &[Right] = if is_in_folder(file, "pci") {
        &[Right::Device, Right::DeviceMemory]
    } else {
        &[Right::Device]
    };
    let is_fine = driver.program.is_some()
        && driver.provides.is_empty()
        && driver.rights == rights
        && driver.r#match.len() == count;
    assert!(count == 0 || is_fine, "{} asks for too much", driver.name);
    let numbers = [driver.version, driver.interface];
    let is_listed = |number: &Option<u32>| number.is_some();
    assert!(
        count > 0 || !numbers.iter().any(is_listed),
        "{} is part of EvolOS and has no version of its own",
        driver.name
    );
    assert!(!numbers.contains(&Some(0)), "{} begins with 1", driver.name);
    count > 0
}

fn is_in_folder(file: &Path, name: &str) -> bool {
    let folder = file.ancestors().nth(2).and_then(Path::file_name);
    folder.is_some_and(|folder| folder == name)
}

fn hex(text: &str, digits: usize) -> u32 {
    assert_eq!(text.len(), digits, "{text} needs {digits} digits");
    u32::from_str_radix(text, 16).unwrap_or_else(|_| panic!("{text} is not hexadecimal"))
}

fn write_driver(code: &mut String, driver: &Driver) {
    let name = &driver.name;
    let file = format!("{}.ELF", name.to_uppercase());
    assert!(
        driver.rights.contains(&Right::Device) && !driver.r#match.is_empty(),
        "{name} needs a device"
    );
    let devices: String = driver.r#match.iter().map(describe).collect();
    let mut grants = format!("Grant::Device(&[{devices}]), ");
    if !driver.files.is_empty() {
        write!(grants, "Grant::DeviceFiles(&{:?}), ", driver.files).unwrap();
    }
    // The driver may take this as the sign that it has everything.
    if driver.rights.contains(&Right::DeviceMemory) {
        grants.push_str("Grant::Dma");
    }
    assert!(!driver.provides.is_empty(), "{name} provides nothing");
    let services = driver
        .provides
        .iter()
        .map(|it| format!("Service::{it:?}, "));
    let services: String = services.collect();
    let is_fixed = |entry: &Match| matches!(entry.device, Device::Platform { .. });
    // Where VT-d is missing, a device on PCI could be told to change any memory.
    assert!(
        driver.program.is_none() || driver.r#match.iter().all(is_fixed),
        "{name} cannot be a program yet"
    );
    let program = match &driver.program {
        Some(file) => format!("Some(include_str!({file:?}))"),
        None => "None".into(),
    };
    writeln!(
        code,
        "Driver {{ cell: Manifest {{ name: {name:?}, file: {file:?}, \
         priority: Priority::Driver, memory_limit: {} * MIB, grants: &[{grants}], \
         essential: false }}, provides: &[{services}], program: {program} }},",
        driver.memory_mib
    )
    .unwrap();
}

fn describe(entry: &Match) -> String {
    match &entry.device {
        Device::Pci {
            class: Some(class),
            vendor: None,
            device: None,
        } => format!("Match::PciClass({:#x}), ", hex(class, 6)),
        Device::Pci {
            class: None,
            vendor: Some(vendor),
            device: Some(device),
        } => format!(
            "Match::Pci {{ vendor: {:#x}, device: {:#x} }}, ",
            hex(vendor, 4),
            hex(device, 4)
        ),
        Device::Pci { .. } => panic!("a match needs either a class or a vendor and a device"),
        Device::Virtio { id } => format!("Match::Virtio({id}), "),
        Device::Platform { id } if id == "ps2" => "Match::Ps2, ".into(),
        Device::Usb { .. } => panic!("a driver for USB has only such devices"),
        Device::Platform { id } => panic!("{id} is no known device"),
    }
}
