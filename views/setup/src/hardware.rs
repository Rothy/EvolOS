//! Reads the report about the hardware.

use alloc::string::String;

/// The path in the words of a person who puts the stick into another PC.
pub const FILE: &str = "EVOLOS/SAVED/HARDWARE.TXT";
pub const THIS_PC: &str = "This PC";
pub const MISSING: &str = "No driver yet";

/// A device that EvolOS brings no driver for, and that a person can build one for.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Undriven {
    /// As the report writes its place.
    pub port: String,
    /// What the person built or loaded for it.
    pub own_driver: Option<OwnDriver>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum OwnDriver {
    Runs,
    Stands,
}

/// The headings of the report with their lines, split into a name and the rest.
pub fn sections(report: &str) -> impl Iterator<Item = (&str, impl Iterator<Item = (&str, &str)>)> {
    report.split("\n\n").skip(1).filter_map(|section| {
        let (heading, lines) = section.split_once('\n')?;
        let lines = lines.lines().filter(|line| !line.is_empty());
        let lines = lines.map(|line| line.split_once(": ").unwrap_or((line, "")));
        Some((heading, lines))
    })
}

/// A program may drive a PCI device only if the device reaches no memory of others.
pub(crate) fn limits_devices(report: &str) -> bool {
    let mut sections = sections(report);
    let this_pc = sections.find(|(heading, _)| *heading == THIS_PC);
    this_pc.is_some_and(|(_, mut lines)| {
        lines.any(|(name, detail)| name == "Devices" && detail.starts_with("reach only "))
    })
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use alloc::{format, vec::Vec};

    pub const REPORT: &str = "EvolOS hardware report 1\n\
        \nThis PC\nModel: Maker: Book 5\n\
        \nNo driver yet\nSound: Intel, 8086:a348\nUnknown\n\
        \nWith a driver\nUSB controller: Intel, 8086:a36d, driver usb\n";

    #[test]
    fn the_report_says_what_devices_reach() {
        for (line, limits) in [
            ("Devices: reach only the memory of their drivers", true),
            ("Devices: can reach all memory: this PC has no VT-d", false),
            ("Model: Maker: Devices", false),
        ] {
            let report = format!(
                "EvolOS hardware report 1

This PC
{line}
"
            );
            assert_eq!(limits_devices(&report), limits, "{line}");
        }
    }

    #[test]
    fn the_report_has_sections() {
        let sections: Vec<(&str, Vec<(&str, &str)>)> = sections(REPORT)
            .map(|(heading, lines)| (heading, lines.collect()))
            .collect();
        assert_eq!(sections.len(), 3);
        assert_eq!(sections[0], (THIS_PC, [("Model", "Maker: Book 5")].into()));
        let missing = [("Sound", "Intel, 8086:a348"), ("Unknown", "")];
        assert_eq!(sections[1], ("No driver yet", missing.into()));
        for nonsense in ["", "\n\n", "\n\n\n\n\n", "a\n\nb", "a\n\nb\n"] {
            super::sections(nonsense).for_each(|(_, lines)| assert_eq!(lines.count(), 0));
        }
    }
}
