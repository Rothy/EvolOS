//! A list of drivers that a person can load, as text like the [`List`] of a
//! version. See `docs/adr/0054-drivers-from-a-signed-list.md`.
//!
//! ```text
//! EvolOS drivers 1
//! number 3
//! publisher EvolOS
//! driver card-reader
//! version 1
//! interface 1
//! usb 08e6:4433
//! rights device
//! tested 0.1.0
//! file 812 9f86d081884c7d65...
//! ```
//!
//! Each `driver` begins an entry, and `untested` stands where nobody confirmed
//! it. Unknown lines mean nothing to this version.
//!
//! [`List`]: crate::List

use alloc::{collections::BTreeSet, format, string::String, vec::Vec};

use crate::list::{MAX_LIST, MAX_WORD, Sum, read_sum, sum, word};

/// The list of the drivers, beside their programs.
pub const DRIVERS_FILE: &str = "DRIVERS.LST";
/// What the list of drivers is signed for.
pub const DRIVERS_NAMESPACE: &str = "evolos-drivers";
/// What programs can ask of EvolOS, see `drivers/README.md`. A driver that needs
/// a higher one waits for a newer EvolOS.
pub const INTERFACE: u32 = 1;
/// The longest program. The stick keeps it like a view, which has 64 KiB.
pub const MAX_PROGRAM: u32 = 60 << 10;

const HEADER: &str = "EvolOS drivers 1";

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DriverList {
    /// Only grows.
    pub number: u32,
    /// Who signed it, for the person who decides.
    pub publisher: String,
    pub drivers: Vec<DriverEntry>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DriverEntry {
    pub name: String,
    pub version: u32,
    pub interface: u32,
    /// Vendor and product of each device it is for.
    pub usb: Vec<(u16, u16)>,
    pub rights: Vec<String>,
    /// The version of EvolOS that a person used it with, and it worked.
    pub tested: Option<String>,
    pub bytes: u32,
    pub sum: Sum,
}

impl DriverList {
    /// `None` if anything in it is missing, twice or makes no sense.
    pub fn read(text: &str) -> Option<DriverList> {
        let mut lines = text.lines();
        if text.len() > MAX_LIST || lines.next()? != HEADER {
            return None;
        }
        let (mut number, mut publisher) = (None, None);
        let mut parts: Vec<Part> = Vec::new();
        for line in lines {
            let (key, value) = line.split_once(' ').unwrap_or((line, ""));
            let is_new = match (key, parts.last_mut()) {
                ("driver", _) => {
                    let name = word(value)?;
                    let is_new = parts.iter().all(|part| part.name != name);
                    parts.push(Part {
                        name,
                        ..Part::default()
                    });
                    is_new
                }
                (_, Some(part)) => part.add(key, value)?,
                ("number", None) => number.replace(positive(value)?).is_none(),
                ("publisher", None) => publisher.replace(title(value)?).is_none(),
                (key, None) => !Part::KEYS.contains(&key),
            };
            if !is_new {
                return None;
            }
        }
        let drivers: Option<Vec<_>> = parts.into_iter().map(Part::end).collect();
        let drivers = drivers?;
        let mut known = BTreeSet::new();
        let mut devices = drivers.iter().flat_map(|driver| &driver.usb);
        if !devices.all(|device| known.insert(*device)) {
            return None;
        }
        Some(DriverList {
            number: number?,
            publisher: publisher?,
            drivers,
        })
    }

    pub fn for_device(&self, device: (u16, u16)) -> Option<&DriverEntry> {
        let mut all = self.drivers.iter();
        all.find(|driver| driver.usb.contains(&device))
    }

    pub fn named(&self, name: &str, version: u32) -> Option<&DriverEntry> {
        let mut all = self.drivers.iter();
        all.find(|driver| driver.name == name && driver.version == version)
    }
}

impl DriverEntry {
    /// Whether this EvolOS has all it needs and may give it all it wants.
    pub fn is_usable(&self) -> bool {
        self.interface <= INTERFACE && self.rights == ["device"]
    }

    pub fn file(&self) -> String {
        format!("{}-{}.js", self.name, self.version)
    }

    pub fn fits(&self, program: &[u8]) -> bool {
        program.len() == self.bytes as usize && sum(program) == self.sum
    }
}

/// An entry while its lines are read.
#[derive(Default)]
struct Part {
    name: String,
    version: Option<u32>,
    interface: Option<u32>,
    usb: Vec<(u16, u16)>,
    rights: Option<Vec<String>>,
    tested: Option<Option<String>>,
    file: Option<(u32, Sum)>,
}

impl Part {
    const KEYS: [&str; 7] = [
        "version",
        "interface",
        "usb",
        "rights",
        "tested",
        "untested",
        "file",
    ];

    /// Whether this line may stand here, `None` if it makes no sense.
    fn add(&mut self, key: &str, value: &str) -> Option<bool> {
        Some(match key {
            "version" => self.version.replace(positive(value)?).is_none(),
            "interface" => self.interface.replace(positive(value)?).is_none(),
            "usb" => {
                self.usb.push(device(value)?);
                true
            }
            "rights" => {
                let rights: Option<_> = value.split(' ').map(word).collect();
                self.rights.replace(rights?).is_none()
            }
            "tested" => self.tested.replace(Some(word(value)?)).is_none(),
            "untested" => self.tested.replace(None).is_none(),
            "file" => {
                let (bytes, hex) = value.split_once(' ')?;
                let bytes = positive(bytes).filter(|bytes| *bytes <= MAX_PROGRAM)?;
                self.file.replace((bytes, read_sum(hex)?)).is_none()
            }
            "number" | "publisher" => false,
            _ => true,
        })
    }

    fn end(self) -> Option<DriverEntry> {
        let (bytes, sum) = self.file?;
        if self.usb.is_empty() {
            return None;
        }
        Some(DriverEntry {
            name: self.name,
            version: self.version?,
            interface: self.interface?,
            usb: self.usb,
            rights: self.rights?,
            tested: self.tested?,
            bytes,
            sum,
        })
    }
}

fn positive(value: &str) -> Option<u32> {
    let is_plain = value.bytes().all(|byte| byte.is_ascii_digit());
    value.parse().ok().filter(|number| is_plain && *number > 0)
}

/// A name for a person, who has to be able to tell it from others.
fn title(value: &str) -> Option<String> {
    let is_good = |byte: u8| byte.is_ascii_alphanumeric() || b" .-".contains(&byte);
    let is_title = (1..=MAX_WORD).contains(&value.len())
        && value.bytes().all(is_good)
        && value.trim() == value;
    is_title.then(|| value.into())
}

fn device(value: &str) -> Option<(u16, u16)> {
    let id = |hex: &str| {
        let is_digit = |byte| matches!(byte, b'0'..=b'9' | b'a'..=b'f');
        let is_id = hex.len() == 4 && hex.bytes().all(is_digit);
        u16::from_str_radix(hex, 16).ok().filter(|_| is_id)
    };
    let (vendor, product) = value.split_once(':')?;
    let device = (id(vendor)?, id(product)?);
    (device.0 != 0).then_some(device)
}

#[cfg(test)]
mod tests {
    use std::fmt::Write;

    use super::*;

    const PROGRAM: &[u8] = b"go()";

    fn entry(name: &str, usb: &str) -> String {
        let mut text = format!("driver {name}\nversion 2\ninterface 1\nusb {usb}\nrights device\n");
        let hex = sum(PROGRAM)
            .iter()
            .fold(String::new(), |hex, byte| format!("{hex}{byte:02x}"));
        writeln!(text, "tested 0.1.0\nfile {} {hex}", PROGRAM.len()).unwrap();
        text
    }

    fn text(entries: &[String]) -> String {
        let entries = entries.concat();
        format!("{HEADER}\nnumber 3\npublisher EvolOS\n{entries}")
    }

    #[test]
    fn a_list_says_what_a_person_has_to_know() {
        let entries = [entry("reader", "08e6:4433"), entry("lamp", "08e6:0001")];
        let list = DriverList::read(&text(&entries)).unwrap();
        assert_eq!((list.number, &*list.publisher), (3, "EvolOS"));
        let reader = list.for_device((0x08E6, 0x4433)).unwrap();
        assert_eq!(reader.name, "reader");
        assert_eq!(reader.tested.as_deref(), Some("0.1.0"));
        assert_eq!(reader.file(), "reader-2.js");
        assert!(reader.is_usable() && reader.fits(PROGRAM));
        assert!(!reader.fits(b"no()") && !reader.fits(b"go();"));
        assert_eq!(list.for_device((0x08E6, 2)), None);
        assert_eq!(list.named("reader", 2), Some(reader));
        assert_eq!(list.named("reader", 1), None);
        assert_eq!(DriverList::read(&text(&[])).unwrap().drivers, []);
    }

    #[test]
    fn a_driver_can_serve_several_devices() {
        let list = text(&[entry("reader", "08e6:4433\nusb 08e6:4434")]);
        let list = DriverList::read(&list).unwrap();
        let both = [0x4433, 0x4434].map(|product| list.for_device((0x08E6, product)));
        assert!(both[0].is_some() && both[0] == both[1]);
    }

    #[test]
    fn nobody_claims_that_an_untested_driver_works() {
        let list = text(&[entry("reader", "08e6:4433")]).replace("tested 0.1.0", "untested");
        assert_eq!(DriverList::read(&list).unwrap().drivers[0].tested, None);
    }

    #[test]
    fn a_driver_that_needs_more_leaves_the_others_alone() {
        let newer = entry("reader", "08e6:4433").replace("interface 1", "interface 2");
        let greedy = entry("disk", "08e6:0002").replace("rights device", "rights device files");
        let list = [newer, greedy, entry("lamp", "08e6:0001")];
        let list = DriverList::read(&(text(&list) + "color red\n")).unwrap();
        let usable = list.drivers.iter().map(DriverEntry::is_usable);
        assert_eq!(usable.collect::<Vec<_>>(), [false, false, true]);
    }

    #[test]
    fn a_list_without_sense_is_refused() {
        let good = text(&[entry("reader", "08e6:4433")]);
        let hex = good.trim_end().rsplit(' ').next().unwrap();
        let (tested, file) = ("tested 0.1.0\n", format!("file 4 {hex}\n"));
        let changes = [
            ("drivers 1", "drivers 2"),
            ("number 3", "number 0"),
            ("number 3", "number +3"),
            ("number 3", "number 4294967296"),
            ("number 3\n", ""),
            ("number 3\n", "number 3\nnumber 4\n"),
            ("publisher EvolOS\n", ""),
            ("publisher EvolOS", "publisher "),
            ("publisher EvolOS", "publisher Evol\u{200b}OS"),
            ("driver reader", "driver ../reader"),
            ("driver reader", "driver "),
            ("driver reader\n", ""),
            ("version 2\n", ""),
            ("version 2\n", "version 2\nversion 3\n"),
            ("version 2", "version 0.2"),
            ("interface 1\n", ""),
            ("usb 08e6:4433\n", ""),
            ("usb 08e6:4433", "usb 08E6:4433"),
            ("usb 08e6:4433", "usb 0000:4433"),
            ("usb 08e6:4433", "usb 8e6:4433"),
            ("usb 08e6:4433", "usb 08e6"),
            ("usb 08e6:4433", "usb 08e6:4433\nusb 08e6:4433"),
            ("rights device\n", ""),
            ("rights device", "rights "),
            (tested, ""),
            (tested, "tested 0.1.0\nuntested\n"),
            (&file, ""),
            (&file, "number 4\n"),
            ("file 4", "file 0"),
            ("file 4", "file 65537"),
            (hex, &hex[1..]),
        ];
        assert!(DriverList::read(&good).is_some());
        for (old, new) in changes {
            let changed = good.replace(old, new);
            assert_ne!(changed, good, "{old}");
            assert_eq!(DriverList::read(&changed), None, "{old} -> {new}");
        }
        assert_eq!(DriverList::read(""), None);
        assert_eq!(DriverList::read(&(good + &" ".repeat(MAX_LIST))), None);
    }

    #[test]
    fn it_is_clear_which_driver_a_device_gets() {
        for second in [entry("lamp", "08e6:4433"), entry("reader", "08e6:0001")] {
            let both = text(&[entry("reader", "08e6:4433"), second]);
            assert_eq!(DriverList::read(&both), None);
        }
    }
}
