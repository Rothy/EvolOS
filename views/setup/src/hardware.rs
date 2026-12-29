//! The hardware of this PC: devices without a driver of EvolOS, and the report
//! about all of them.

use alloc::{format, vec::Vec};
use evolos_elements::{content::Tone, flow::Flow, list::Entry, scene::Scene as AnyScene};

use crate::{Action, Setup};

type Scene<'a> = AnyScene<'a, Action>;

/// The path in the words of a person who puts the stick into another PC.
pub const FILE: &str = "EVOLOS/SAVED/HARDWARE.TXT";
pub const THIS_PC: &str = "This PC";
pub const MISSING: &str = "No driver yet";
pub(crate) const BUILT_IN: &str = "Built into this PC";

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
fn limits_devices(report: &str) -> bool {
    let mut sections = sections(report);
    let this_pc = sections.find(|(heading, _)| *heading == THIS_PC);
    this_pc.is_some_and(|(_, mut lines)| {
        lines.any(|(name, detail)| name == "Devices" && detail.starts_with("reach only "))
    })
}

impl Setup {
    pub(crate) fn limits_devices(&self) -> bool {
        self.hardware.as_deref().is_some_and(limits_devices)
    }

    pub(crate) fn draw_hardware(&self, scene: &mut Scene, flow: &mut Flow) {
        let text = match self.missing_drivers() {
            None => "EvolOS is looking for devices.",
            Some(0) => "Every device that needs a driver has one.",
            Some(1) => "One device does not work yet, because it has no driver.",
            Some(_) => "Some devices do not work yet, because they have no driver.",
        };
        flow.add(|at| scene.body(at, text));
        self.draw_all_unused(scene, flow);
        self.draw_kept(scene, flow);
        let Some(report) = &self.hardware else {
            return;
        };
        for (heading, lines) in sections(report) {
            // The others are above, with what a person can do.
            let lines = lines.filter(|(_, detail)| self.runs_at(detail).is_none());
            let lines: Vec<(&str, &str)> = lines.collect();
            if lines.is_empty() {
                continue;
            }
            flow.apart(|at| scene.heading(at, 3, heading));
            if heading == THIS_PC {
                flow.near(|at| scene.facts(at, &lines));
                continue;
            }
            let badge = (heading == MISSING).then_some((Tone::Warning, "No driver"));
            if badge.is_some() {
                let text = "Drivers for these devices come with updates.";
                flow.near(|at| scene.note(at, text));
            }
            let entry = |&(title, detail)| Entry {
                title,
                detail,
                badge,
                ..Entry::default()
            };
            let entries: Vec<Entry<Action>> = lines.iter().map(entry).collect();
            flow.near(|at| scene.list(at, &entries));
        }
        let text = if self.is_hardware_saved {
            format!("This list is saved in {FILE}.")
        } else {
            "This list is not saved yet.".into()
        };
        flow.apart(|at| scene.note(at, &text));
    }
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
