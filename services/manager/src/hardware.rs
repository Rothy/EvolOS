//! The report about the devices in this PC. It shows which drivers are missing.
//!
//! People may publish it, so it holds no serial numbers.

use alloc::{
    collections::{BTreeMap, BTreeSet},
    format,
    string::{String, ToString},
    vec::Vec,
};
use core::time::Duration;
use evolos_protocol::{
    Computer, MAX_ABOUT, MAX_CLASSES, MAX_DEVICE_NAME, MAX_ENDPOINTS, MAX_PLACE, UsbDevice, maker,
    pci_port,
};
use evolos_saved::{REPORT_BYTES, REPORT_HEADER};

use crate::pci::Device;

/// Devices often come and go together, and each report is written to the stick.
const DELAY: Duration = Duration::from_secs(3);
/// More than anybody plugs in.
const MAX_USB: usize = 64;
/// Devices without a driver that are told one by one.
const MAX_UNUSED: usize = 2 * MAX_USB;
const MAX_DISKS: usize = 32;
const MAX_PROBLEMS: usize = 8;
const CUT: &str = "More devices: not shown\n";

pub struct Hardware {
    /// With the name of the cell that drives it.
    pci: Vec<(Device, Option<&'static str>)>,
    /// By the cell that reported them and their place.
    usb: BTreeMap<(usize, Vec<u8>), UsbDevice>,
    /// PCI devices that the manager can lend.
    offered: Vec<UsbDevice>,
    /// Lines by the cell that reported them and its number for the disk.
    disks: BTreeMap<(usize, u32), String>,
    /// With the cells that reported them.
    problems: BTreeSet<(usize, String)>,
    due: Option<Duration>,
    text: Option<String>,
}

impl Hardware {
    pub fn new(pci: Vec<(Device, Option<&'static str>)>, now: Duration) -> Self {
        Hardware {
            pci,
            usb: BTreeMap::new(),
            offered: Vec::new(),
            disks: BTreeMap::new(),
            problems: BTreeSet::new(),
            due: Some(now + DELAY),
            text: None,
        }
    }

    pub fn attached(&mut self, cell: usize, mut device: UsbDevice, now: Duration) {
        let key = (cell, device.place.clone());
        let has_room = self.usb.contains_key(&key) || self.usb.len() < MAX_USB;
        if device.place.len() > MAX_PLACE || !has_room {
            return;
        }
        device.classes.truncate(MAX_CLASSES);
        device.endpoints.truncate(MAX_ENDPOINTS);
        for text in [&mut device.name, &mut device.used_as] {
            *text = clean(text, MAX_DEVICE_NAME);
        }
        self.usb.insert(key, device);
        self.changed(now);
    }

    pub fn detached(&mut self, cell: usize, place: &[u8], now: Duration) {
        if let Some(device) = self.usb.remove(&(cell, place.into())) {
            if device.needs_driver() {
                // It can be back before the next report, and needs its driver again.
                self.text = None;
            }
            self.changed(now);
        }
    }

    pub fn offer(&mut self, devices: Vec<UsbDevice>) {
        self.offered = devices;
    }

    /// Devices that wait for a driver.
    pub fn unused(&self) -> impl Iterator<Item = &UsbDevice> {
        let all = self.usb.values().chain(&self.offered);
        all.filter(|device| device.needs_driver()).take(MAX_UNUSED)
    }

    /// The cell whose controller has such a USB device at this place.
    pub fn owner(&self, place: &[u8]) -> Option<usize> {
        let mut all = self.usb.iter();
        all.find(|((_, known), device)| known == place && device.needs_driver())
            .map(|((cell, _), _)| *cell)
    }

    pub fn disk(&mut self, cell: usize, number: u32, name: &str, about: &str, now: Duration) {
        let key = (cell, number);
        if !self.disks.contains_key(&key) && self.disks.len() == MAX_DISKS {
            return;
        }
        let mut name = clean(name, MAX_DEVICE_NAME);
        if name.is_empty() {
            name = "Disk".into();
        }
        let line = format!("{name}: {}", clean(about, MAX_ABOUT));
        self.disks.insert(key, line);
        self.changed(now);
    }

    pub fn disk_gone(&mut self, cell: usize, number: u32, now: Duration) {
        if self.disks.remove(&(cell, number)).is_some() {
            self.changed(now);
        }
    }

    pub fn problem(&mut self, cell: usize, problem: &str, now: Duration) {
        let problem = (cell, clean(problem, MAX_ABOUT));
        if self.problems.len() < MAX_PROBLEMS && self.problems.insert(problem) {
            self.changed(now);
        }
    }

    /// The cell ended, so nobody would say when its devices go.
    pub fn forget(&mut self, cell: usize, now: Duration) {
        let known =
            |hardware: &Self| hardware.usb.len() + hardware.disks.len() + hardware.problems.len();
        let before = known(self);
        self.usb.retain(|(owner, _), _| *owner != cell);
        self.disks.retain(|(owner, _), _| *owner != cell);
        self.problems.retain(|(owner, _)| *owner != cell);
        if known(self) != before {
            self.changed(now);
        }
    }

    fn changed(&mut self, now: Duration) {
        self.due.get_or_insert(now + DELAY);
    }

    /// When to call `update`.
    pub fn due(&self) -> Option<Duration> {
        self.due
    }

    /// Returns whether there is a new report.
    pub fn update(&mut self, about: &About, now: Duration) -> bool {
        if self.due.is_none_or(|due| now < due) {
            return false;
        }
        self.due = None;
        let new = Some(self.write(about));
        let is_new = new != self.text;
        self.text = new;
        is_new
    }

    pub fn text(&self) -> Option<&str> {
        self.text.as_deref()
    }

    fn write(&self, about: &About) -> String {
        let (mut missing, mut driven, mut unneeded) = (Vec::new(), Vec::new(), Vec::new());
        for (device, driver) in &self.pci {
            let line = pci_line(device);
            match driver {
                Some(driver) => driven.push(format!("{line}, driver {driver}")),
                None if needs_driver(device.class) => missing.push(line),
                None => unneeded.push(line),
            }
        }
        for device in self.usb.values() {
            // The driver of a camera only runs while a person sees its picture.
            let has_driver = !device.used_as.is_empty() || device.is_camera();
            let lines = if has_driver {
                &mut driven
            } else {
                &mut missing
            };
            lines.push(usb_line(device));
        }
        // Their numbers depend on which one was faster.
        let mut disks: Vec<_> = self.disks.values().cloned().collect();
        disks.sort();
        let problems = self.problems.iter().map(|(_, problem)| problem.clone());
        let sections = [
            ("Problems", problems.collect()),
            ("No driver yet", missing),
            ("Disks", disks),
            ("With a driver", driven),
            ("Needs no driver", unneeded),
        ];

        let mut text = format!("{REPORT_HEADER}\nThis PC\n{}", about.lines());
        for (heading, lines) in sections {
            if lines.is_empty() {
                continue;
            }
            text += &format!("\n{heading}\n");
            for line in lines {
                if text.len() + line.len() + 2 * CUT.len() > REPORT_BYTES {
                    return text + CUT;
                }
                text += &line;
                text.push('\n');
            }
        }
        text
    }
}

fn clean(text: &str, letters: usize) -> String {
    let printable = text.chars().filter(|letter| !letter.is_control());
    let cut: String = printable.take(letters).collect();
    cut.trim().to_string()
}

/// Facts for the first section.
pub struct About<'a> {
    pub computer: &'a Computer,
    /// The names the maker gave them. Empty if unknown.
    pub model: &'a str,
    pub board: &'a str,
    /// Which memory they reach.
    pub devices: &'a str,
}

impl About<'_> {
    fn lines(&self) -> String {
        let computer = self.computer;
        let processor = format!("{}, {} cores", computer.processor, computer.cores);
        let facts = [
            ("EvolOS", &*computer.version),
            ("Model", self.model),
            ("Board", self.board),
            ("Processor", &processor),
            ("Memory", &format!("{} MB", computer.memory_mib)),
            ("Screen", &computer.screen),
            ("Firmware", &computer.firmware),
            ("Secure Boot", &computer.secure_boot),
            ("Devices", self.devices),
        ];
        let known = facts.iter().filter(|(_, value)| !value.is_empty());
        known
            .map(|(name, value)| format!("{name}: {value}\n"))
            .collect()
    }
}

fn pci_line(device: &Device) -> String {
    let maker = maker(device.vendor).map_or(String::new(), |maker| format!("{maker}, "));
    let subsystem = device.subsystem.map_or(String::new(), |(vendor, id)| {
        format!(", subsystem {vendor:04x}:{id:04x}")
    });
    format!(
        "{}: {maker}{:04x}:{:04x}, class {:06x}, revision {:02x}{subsystem}, {}",
        pci_kind(device.class),
        device.vendor,
        device.device,
        device.class,
        device.revision,
        pci_port((device.address >> 16) as u8, (device.address >> 8) as u8),
    )
}

fn usb_line(device: &UsbDevice) -> String {
    let mut kinds = device.classes.iter().map(|&class| usb_kind(class));
    let kind = match device.classes.as_slice() {
        [] => "USB device without an answer",
        _ => kinds.find(|&kind| kind != OTHER).unwrap_or(OTHER),
    };
    let mut line = format!("{kind}: ");
    if !device.name.is_empty() {
        line += &format!("{}, ", device.name);
    }
    if device.vendor != 0 {
        line += &format!("{:04x}:{:04x}, ", device.vendor, device.product);
    }
    if !device.classes.is_empty() {
        let classes = device.classes.iter().map(|class| format!(" {class:06x}"));
        line += &format!("class{}, ", classes.collect::<String>());
    }
    line += &device.port();
    if !device.used_as.is_empty() {
        line += &format!(", used as {}", device.used_as);
    }
    line
}

/// The others are parts of the board that work as the firmware left them.
pub(crate) fn needs_driver(class: u32) -> bool {
    match class >> 16 {
        0x08 => class >> 8 == 0x0805,
        class => !matches!(class, 0x05 | 0x06 | 0x0A | 0x0B),
    }
}

const OTHER: &str = "Other device";

/// Source: PCI Code and ID Assignment Specification, checked against the list
/// on pci-ids.ucw.cz.
pub fn pci_kind(class: u32) -> &'static str {
    match (class >> 16, class >> 8 & 0xFF, class & 0xFF) {
        (0x01, 0x01, _) => "IDE disk controller",
        (0x01, 0x04, _) => "RAID disk controller",
        (0x01, 0x06, _) => "SATA disk controller",
        (0x01, 0x08, _) => "NVMe disk",
        (0x01, ..) => "Disk controller",
        (0x02, 0x80, _) | (0x0D, 0x20 | 0x21, _) => "Wi-Fi card",
        (0x02, ..) => "Network card",
        (0x03, ..) => "Graphics",
        (0x04, 0x00, _) => "Video device",
        (0x04, ..) => "Sound",
        (0x05, ..) => "Memory controller",
        (0x06, ..) => "Bridge",
        (0x07, 0x00, _) => "Serial port",
        (0x07, 0x01, _) => "Parallel port",
        (0x07, 0x03, _) => "Modem",
        (0x07, ..) => "Communication controller",
        (0x08, 0x05, _) => "Memory card reader",
        (0x08, ..) => "System device",
        (0x09, ..) => "Input device",
        (0x0B, ..) => "Processor",
        (0x0C, 0x00, _) => "FireWire controller",
        (0x0C, 0x03, 0x00..=0x20) => "USB controller, old",
        (0x0C, 0x03, 0x40) => "USB4 controller",
        (0x0C, 0x03, _) => "USB controller",
        (0x0C, 0x05, _) => "SMBus controller",
        (0x0C, ..) => "Serial bus controller",
        (0x0D, 0x11, _) => "Bluetooth",
        (0x0D, ..) => "Wireless device",
        (0x10, ..) => "Encryption device",
        (0x11, ..) => "Signal processor",
        (0x12, ..) => "Accelerator",
        _ => OTHER,
    }
}

/// Source: <https://www.usb.org/defined-class-codes>
fn usb_kind(class: u32) -> &'static str {
    match class >> 16 {
        0x01 => "Sound",
        0x02 | 0x0A => "Network or modem",
        0x03 => "Input device",
        0x06 => "Camera",
        0x07 => "Printer",
        0x08 => "Disk",
        0x09 => "Hub",
        0x0B => "Smart card reader",
        0x0E => "Webcam",
        0xE0 => "Bluetooth or wireless",
        _ => OTHER,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use evolos_protocol::PciRange;

    fn device(address: u32, class: u32) -> Device {
        Device {
            address,
            vendor: 0x8086,
            device: 0xA348,
            class,
            revision: 0x10,
            subsystem: Some((0x1462, 0x7B98)),
        }
    }

    fn usb(place: &[u8], class: u32, name: &str, used_as: &str) -> UsbDevice {
        UsbDevice {
            place: place.into(),
            vendor: 0x046D,
            product: 0x082D,
            classes: vec![class],
            name: name.into(),
            used_as: used_as.into(),
            ..UsbDevice::default()
        }
    }

    fn report(hardware: &mut Hardware, now: Duration) -> Option<String> {
        let computer = Computer {
            version: "0.2.0".into(),
            processor: "Some CPU".into(),
            cores: 4,
            memory_mib: 8192,
            ..Computer::default()
        };
        let about = About {
            computer: &computer,
            model: "Maker Book 5",
            board: "",
            devices: "can reach all memory",
        };
        let is_new = hardware.update(&about, now);
        is_new.then(|| hardware.text().unwrap().to_string())
    }

    const LATER: Duration = Duration::from_secs(3);

    #[test]
    fn the_report_shows_what_is_missing() {
        let sound = device(0x1F << 11 | 3 << 8, 0x04_0300);
        let bridge = Device {
            subsystem: None,
            vendor: 0x1234,
            ..device(1 << 16, 0x06_0400)
        };
        let usb_controller = device(0x14 << 11, 0x0C_0330);
        let found = vec![(bridge, None), (usb_controller, Some("usb")), (sound, None)];
        let mut hardware = Hardware::new(found, Duration::ZERO);
        let webcam = usb(&[1, 3, 2], 0x0E_0100, "HD\n Cam ", "");
        hardware.attached(8, webcam, Duration::ZERO);
        hardware.attached(8, usb(&[1, 4], 0x03_0101, "", "keyboard"), Duration::ZERO);
        assert_eq!(report(&mut hardware, LATER / 2), None);
        assert_eq!(
            report(&mut hardware, LATER).unwrap(),
            "EvolOS hardware report 1\n\
             \nThis PC\nEvolOS: 0.2.0\nModel: Maker Book 5\nProcessor: Some CPU, 4 cores\n\
             Memory: 8192 MB\nDevices: can reach all memory\n\
             \nNo driver yet\n\
             Sound: Intel, 8086:a348, class 040300, revision 10, subsystem 1462:7b98, PCI 00:1f.3\n\
             Webcam: HD Cam, 046d:082d, class 0e0100, USB 1-3.2\n\
             \nWith a driver\n\
             USB controller: Intel, 8086:a348, class 0c0330, revision 10, subsystem 1462:7b98, \
             PCI 00:14.0, driver usb\n\
             Input device: 046d:082d, class 030101, USB 1-4, used as keyboard\n\
             \nNeeds no driver\n\
             Bridge: 1234:a348, class 060400, revision 10, PCI 01:00.0\n"
        );
    }

    #[test]
    fn a_camera_has_a_driver_that_nobody_started_yet() {
        let mut hardware = Hardware::new(vec![], Duration::ZERO);
        hardware.attached(8, usb(&[1, 3], 0x0E_0200, "Cam", ""), Duration::ZERO);
        let text = report(&mut hardware, LATER).unwrap();
        let expected = "\nWith a driver\nWebcam: Cam, 046d:082d, class 0e0200, USB 1-3\n";
        assert!(text.ends_with(expected), "{text}");
        assert_eq!(hardware.unused().count(), 1, "a person can open it");
        assert_eq!(hardware.owner(&[1, 3]), Some(8));
    }

    #[test]
    fn a_device_that_does_not_answer_is_shown() {
        let mut hardware = Hardware::new(vec![], Duration::ZERO);
        let silent = UsbDevice {
            place: vec![1, 2],
            ..UsbDevice::default()
        };
        hardware.attached(8, silent, Duration::ZERO);
        let text = report(&mut hardware, LATER).unwrap();
        assert!(text.ends_with("\nNo driver yet\nUSB device without an answer: USB 1-2\n"));
    }

    #[test]
    fn disks_and_problems_are_shown() {
        let sound = device(0, 0x04_0300);
        let mut hardware = Hardware::new(vec![(sound, None)], Duration::ZERO);
        hardware.disk(5, 1, "Stick", "16 GB, MBR, FAT32 16 GB", Duration::ZERO);
        hardware.disk(
            5,
            2,
            "Fast\n SSD ",
            "250 GB, GPT, EFI 105 MB\n",
            Duration::ZERO,
        );
        hardware.disk(5, 3, " ", "1 GB, no partition table", Duration::ZERO);
        hardware.disk(5, 4, "Old", "1 GB", Duration::ZERO);
        hardware.disk_gone(5, 4, Duration::ZERO);
        for _ in 0..2 {
            hardware.problem(6, "NVMe disk 1: does not\n start", Duration::ZERO);
        }
        let text = report(&mut hardware, LATER).unwrap();
        let expected = "\nProblems\nNVMe disk 1: does not start\n\
             \nNo driver yet\nSound: Intel, 8086:a348, class 040300, revision 10, \
             subsystem 1462:7b98, PCI 00:00.0\n\
             \nDisks\nDisk: 1 GB, no partition table\nFast SSD: 250 GB, GPT, EFI 105 MB\n\
             Stick: 16 GB, MBR, FAT32 16 GB\n";
        assert!(text.ends_with(expected), "{text}");

        hardware.disk_gone(6, 1, LATER);
        hardware.disk_gone(5, 4, LATER);
        assert_eq!(hardware.due(), None, "not known");
        hardware.forget(6, LATER);
        assert!(
            !report(&mut hardware, 2 * LATER)
                .unwrap()
                .contains("Problems")
        );
        hardware.forget(5, 2 * LATER);
        assert!(!report(&mut hardware, 3 * LATER).unwrap().contains("Disks"));
    }

    #[test]
    fn a_report_comes_only_when_something_changed() {
        let mut hardware = Hardware::new(vec![], Duration::ZERO);
        let empty = report(&mut hardware, LATER).unwrap();
        assert_eq!((hardware.due(), hardware.text()), (None, Some(&*empty)));

        let stick = usb(&[1, 1], 0x08_0650, "Stick", "disk");
        hardware.attached(8, stick.clone(), LATER);
        hardware.attached(8, stick.clone(), 2 * LATER);
        assert_eq!(hardware.due(), Some(2 * LATER), "even if it never rests");
        let with_stick = report(&mut hardware, 2 * LATER).unwrap();
        assert_eq!(with_stick.matches("Stick").count(), 1);

        hardware.detached(8, &[1, 1], 2 * LATER);
        hardware.attached(8, stick.clone(), 2 * LATER);
        assert_eq!(report(&mut hardware, 3 * LATER), None, "it came back");
        hardware.detached(8, &[1, 2], 3 * LATER);
        hardware.detached(7, &[1, 1], 3 * LATER);
        hardware.forget(7, 3 * LATER);
        assert_eq!(hardware.due(), None, "not known");
        hardware.forget(8, 3 * LATER);
        assert_eq!(report(&mut hardware, 4 * LATER), Some(empty));
    }

    #[test]
    fn devices_that_wait_for_a_driver_are_listed() {
        let mut hardware = Hardware::new(vec![], Duration::ZERO);
        let reader = usb(&[1, 2], 0x0B_0000, "Reader", "");
        let silent = UsbDevice {
            vendor: 0,
            ..usb(&[1, 5], 0, "", "")
        };
        for device in [
            usb(&[1, 1], 0x03_0101, "Keyboard", "keyboard"),
            reader.clone(),
            usb(&[1, 3], 0x09_0000, "Hub", ""),
            silent,
        ] {
            hardware.attached(8, device, Duration::ZERO);
        }
        assert_eq!(hardware.unused().collect::<Vec<_>>(), [&reader]);
        let card = UsbDevice {
            pci: Some(PciRange::default()),
            ..usb(&[0, 1, 0x13], 0x02_0000, "Network card", "")
        };
        hardware.offer(vec![card.clone()]);
        assert_eq!(hardware.unused().collect::<Vec<_>>(), [&reader, &card]);
        assert_eq!(hardware.owner(&card.place), None, "no cell has it");
        assert_eq!(hardware.owner(&[1, 2]), Some(8));
        for place in [&[1, 1][..], &[1, 3], &[1, 5], &[1, 2, 1], &[]] {
            assert_eq!(hardware.owner(place), None, "{place:?}");
        }
        for port in 10..60 {
            hardware.attached(8, usb(&[1, port], 0xFF_0000, "", ""), Duration::ZERO);
        }
        assert_eq!(hardware.unused().count(), 52, "all of them");
        hardware.offer(vec![card; 100]);
        assert_eq!(hardware.unused().count(), MAX_UNUSED);
        hardware.detached(8, &[1, 2], Duration::ZERO);
        assert_eq!(hardware.owner(&[1, 2]), None);

        hardware.attached(8, reader.clone(), LATER);
        assert!(report(&mut hardware, LATER).is_some());
        hardware.detached(8, &[1, 2], LATER);
        hardware.attached(8, reader, LATER);
        let again = report(&mut hardware, 2 * LATER);
        assert!(again.is_some(), "it needs its driver again");
    }

    #[test]
    fn nonsense_does_not_fill_the_report() {
        let many = (0..5000).map(|address| (device(address << 8, 0x04_0300), None));
        let mut hardware = Hardware::new(many.collect(), Duration::ZERO);
        for port in 0..=255 {
            let name = "ä".repeat(MAX_DEVICE_NAME + 9);
            let device = UsbDevice {
                classes: vec![0xFF_FFFF; 100],
                ..usb(&[1, port], 0, &name, &name)
            };
            hardware.attached(8, device, Duration::ZERO);
        }
        hardware.attached(9, usb(&[1; MAX_PLACE + 1], 0, "", ""), Duration::ZERO);
        assert_eq!(hardware.usb.len(), MAX_USB);
        for number in 0..1000 {
            let long = format!("{number}{}", "ä".repeat(5000));
            hardware.disk(5, number, &long, &long, Duration::ZERO);
            hardware.problem(5, &long, Duration::ZERO);
        }
        let known = (hardware.disks.len(), hardware.problems.len());
        assert_eq!(known, (MAX_DISKS, MAX_PROBLEMS));
        let longest = MAX_DEVICE_NAME + ": ".len() + MAX_ABOUT;
        let lines = hardware.disks.values();
        assert!(lines.clone().all(|line| line.chars().count() == longest));
        let line = usb_line(hardware.usb.values().next().unwrap());
        assert_eq!(line.matches('ä').count(), 2 * MAX_DEVICE_NAME);
        assert_eq!(line.matches("ffffff").count(), MAX_CLASSES);
        let text = report(&mut hardware, LATER).unwrap();
        assert!(text.len() <= REPORT_BYTES && text.ends_with(CUT));
    }
}
