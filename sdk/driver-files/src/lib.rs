//! The files that a driver becomes when a person shares it. The program shows
//! them, and the sharing cell writes the same ones.
#![cfg_attr(not(test), no_std)]

extern crate alloc;

use alloc::{
    format,
    string::{String, ToString},
    vec::Vec,
};
use evolos_protocol::{
    Bus, DriverPart, MAX_DEVICE_NAME, MAX_SOURCE, SharingProblem, SharingRequest, TriedDevice,
    parts,
};

/// In bytes, as in `tools/shared.py`.
pub const LONGEST_SOURCES: usize = 32 << 10;
const LONGEST_NAME: usize = 32;

const DOCUMENTS: &str = "# Sources

A model wrote the program in the workshop of EvolOS from these documents:

";
const KNOWLEDGE: &str = "# Sources

A model wrote the program in the workshop of EvolOS from what it knows, without documents.
";
const WORKS: &str = "A person used this driver with this device and confirmed that it works.";
const UNKNOWN: &str = "Nobody has confirmed yet that it works.";

/// A driver from the workshop, and all that others get to know about it.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct SharedDriver {
    pub device: TriedDevice,
    /// One on each line, as the workshop names them.
    pub documents: String,
    pub description: String,
    pub guesses: String,
    pub program: String,
}

pub struct File {
    pub name: &'static str,
    /// Without a line break at the end.
    pub text: String,
}

/// Whether this program is the driver of a camera.
pub fn is_camera(program: &str) -> bool {
    program.contains("camera.modes")
}

impl SharedDriver {
    /// What the sharing cell has to get, in this order.
    pub fn requests(&self, id: u32) -> Vec<SharingRequest> {
        let mut all = Vec::from([DriverPart::Device(self.device.clone())]);
        let mut add = |text, part: fn(String) -> DriverPart| {
            all.extend(parts(text).map(|text| part(text.into())));
        };
        add(&self.documents, DriverPart::Documents);
        add(&self.description, DriverPart::Description);
        add(&self.guesses, DriverPart::Guesses);
        add(&self.program, DriverPart::Program);
        let count = all.len();
        let numbered = all.into_iter().zip(1..);
        let requests = numbered.map(|(part, number)| SharingRequest::Driver {
            id,
            part,
            last: number == count,
        });
        requests.collect()
    }

    pub fn add(&mut self, part: DriverPart) -> Result<(), SharingProblem> {
        let (text, new) = match part {
            DriverPart::Device(device) => {
                self.device = device;
                return Ok(());
            }
            DriverPart::Documents(new) => (&mut self.documents, new),
            DriverPart::Description(new) => (&mut self.description, new),
            DriverPart::Guesses(new) => (&mut self.guesses, new),
            DriverPart::Program(new) => (&mut self.program, new),
        };
        if text.len() + new.len() > MAX_SOURCE {
            return Err(SharingProblem::TooLong);
        }
        *text += &new;
        Ok(())
    }

    /// For people, in one line.
    pub fn title(&self) -> String {
        format!("{} ({})", self.device_name(), self.id())
    }

    /// All that others will see, letter by letter.
    pub fn files(&self) -> Result<[File; 4], SharingProblem> {
        let program = self.program.replace("\r\n", "\n");
        let program = String::from(program.trim_end().trim_start_matches('\n'));
        let sources = self.sources()?;
        // Another program than this one was tried, so nothing is taken out.
        let is_open = program == clean(&program);
        let is_known = is_version(&self.device.evolos);
        if self.device.vendor == 0 || program.is_empty() || !is_open || !is_known {
            return Err(SharingProblem::Driver);
        }
        if program.len() > MAX_SOURCE || sources.len() > LONGEST_SOURCES {
            return Err(SharingProblem::TooLong);
        }
        let file = |name, text| File { name, text };
        Ok([
            file("driver.toml", self.manifest()),
            file("program.js", program),
            file("SOURCES.md", sources),
            file("REPORT.md", self.report()),
        ])
    }

    fn id(&self) -> String {
        format!("{:04x}:{:04x}", self.device.vendor, self.device.product)
    }

    fn device_name(&self) -> String {
        let name = clean(&self.device.name).replace('`', "'");
        let words: Vec<&str> = name.split_whitespace().collect();
        let name: String = words.join(" ").chars().take(MAX_DEVICE_NAME).collect();
        if name.is_empty() {
            return format!("{} device", self.device.bus.name().to_uppercase());
        }
        name.trim_end().into()
    }

    fn manifest(&self) -> String {
        let status = if self.device.works {
            "tested"
        } else {
            "untested"
        };
        let bus = self.device.bus.name();
        let interface = match is_camera(&self.program) {
            true => "interface = 2\n",
            false => "",
        };
        let rights = match self.device.bus {
            Bus::Usb => r#""device""#,
            Bus::Pci => r#""device", "device-memory""#,
        };
        format!(
            "name = \"{}\"\nmemory_mib = 16\nrights = [{rights}]\nprovides = []\n{interface}\n\
             [[match]]\nbus = \"{bus}\"\nvendor = \"{:04x}\"\ndevice = \"{:04x}\"\n\
             status = \"{status}\"",
            name_from(&self.device_name(), bus),
            self.device.vendor,
            self.device.product,
        )
    }

    fn sources(&self) -> Result<String, SharingProblem> {
        let documents = clean(&self.documents);
        let description = clean(&self.description);
        if description.is_empty() {
            return Err(SharingProblem::Driver);
        }
        let mut text = String::from(match documents.as_str() {
            "" => KNOWLEDGE,
            _ => DOCUMENTS,
        });
        let lines = documents.lines().map(str::trim);
        for line in lines.filter(|line| !line.is_empty()) {
            text += &format!("- {}\n", document(line));
        }
        text += &format!("\n## How the device works\n\n{description}");
        let is_between = |letter: char| !letter.is_ascii_alphanumeric();
        let guesses = self.guesses.split(is_between).filter(|it| !it.is_empty());
        let guesses: Vec<String> = guesses.map(|number| format!("`{number}`")).collect();
        if !guesses.is_empty() {
            text += &format!(
                "\n\n## Numbers without a source\n\n\
                 These are in the program, but in none of the documents: {}.",
                guesses.join(", ")
            );
        }
        Ok(text)
    }

    fn report(&self) -> String {
        let result = if self.device.works { WORKS } else { UNKNOWN };
        format!(
            "# Report\n\n- **Device:** `{}`\n- **Id:** `{}`\n- **EvolOS:** {}\n\
             - **Result:** {result}",
            self.device_name(),
            self.id(),
            self.device.evolos,
        )
    }
}

/// Such as 0.8.0, as `tools/shared.py` expects it.
fn is_version(text: &str) -> bool {
    let is_number =
        |it: &str| (1..=5).contains(&it.len()) && it.bytes().all(|it| it.is_ascii_digit());
    text.split('.').count() == 3 && text.split('.').all(is_number)
}

/// Nobody can agree to letters that nobody sees.
fn clean(text: &str) -> String {
    let is_seen = |letter: &char| {
        let is_private = matches!(letter, '\u{e000}'..='\u{f8ff}' | '\u{f0000}'..);
        matches!(letter, '\n' | '\t') || !letter.is_control() && !is_private
    };
    let text: String = evolos_views::visible(text)
        .chars()
        .filter(is_seen)
        .collect();
    text.trim_end().trim_start_matches('\n').into()
}

/// The workshop names files of FreeBSD by their path there.
fn document(line: &str) -> String {
    let (path, rest) = line.split_at(line.find(',').unwrap_or(line.len()));
    let is_plain = |letter: char| letter.is_ascii_alphanumeric() || "/._-".contains(letter);
    if path.starts_with("sys/dev/") && path.chars().all(is_plain) {
        let address = "https://github.com/freebsd/freebsd-src/blob/main";
        format!("[`{path}`]({address}/{path}) of FreeBSD{rest}")
    } else {
        line.to_string()
    }
}

/// Of the driver and its folder.
fn name_from(device: &str, bus: &str) -> String {
    let is_between = |letter: char| !letter.is_ascii_alphanumeric();
    let words: Vec<&str> = device
        .split(is_between)
        .filter(|it| !it.is_empty())
        .collect();
    let mut name = words.join("-").to_ascii_lowercase();
    if !name.starts_with(|letter: char| letter.is_ascii_lowercase()) {
        let rest = if name.is_empty() { "device" } else { &name };
        name = format!("{bus}-{rest}");
    }
    name.truncate(LONGEST_NAME);
    name.trim_end_matches('-').into()
}

#[cfg(test)]
mod tests;
