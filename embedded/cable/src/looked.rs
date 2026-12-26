//! What a look at a port found, in words for people.

use evolos_recognize::{Answer, Details, Firmware};

use crate::about;

pub fn looked(answer: &Answer) -> String {
    match answer {
        Answer::Evolos(Some(facts)) => format!("EvolOS Embedded\n{}", about(facts)),
        Answer::Evolos(None) => "EvolOS Embedded in another version".into(),
        Answer::Chip(details) => chip(details),
        Answer::Silent => "nothing answered. If the board has a button BOOT, hold it while you \
                           connect the cable, and look again."
            .into(),
    }
}

fn chip(details: &Details) -> String {
    let mut lines = vec![match details.chip {
        Some(chip) => chip.name.into(),
        None => String::from("a chip of Espressif that is not known yet"),
    }];
    if let Some(id) = details.id {
        let id: Vec<_> = id.iter().map(|byte| format!("{byte:02x}")).collect();
        lines.push(format!("Id: {}", id.join(":")));
    }
    if let Some(memory) = details.memory {
        lines.push(match memory >> 20 {
            0 => format!("Memory: {} KB", memory >> 10),
            more => format!("Memory: {more} MB"),
        });
    }
    lines.push(match &details.firmware {
        Firmware::None => "Firmware: none".into(),
        // The rest is about the library, not about the program.
        arduino if arduino.title() == "Arduino program" => {
            "Firmware: an Arduino program, which does not say more".into()
        }
        Firmware::Named {
            name,
            version,
            date,
            tools,
        } => {
            // Firmware that was not built with the tools of the manufacturer says so.
            let tools = match tools.trim_matches(['v', '0', '.']) {
                "" => String::new(),
                _ => format!(" with {tools}"),
            };
            format!("Firmware: \"{name}\", version \"{version}\", built {date}{tools}")
        }
        Firmware::Unknown => "Firmware: there is one, but it does not say what it is".into(),
        Firmware::Unreadable => "Firmware: cannot be read".into(),
    });
    lines.push(
        match (details.is_locked, details.is_encrypted) {
            (true, _) => "Locked: it takes only firmware of whoever locked it",
            (false, true) => "Encrypted: the firmware cannot be saved",
            (false, false) => match details.chip {
                Some(chip) if chip.is_supported => "EvolOS Embedded runs on this chip",
                _ => "EvolOS Embedded does not run on this chip yet",
            },
        }
        .into(),
    );
    lines.join("\n")
}
