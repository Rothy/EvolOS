//! What a model is asked, one question for each step.

use alloc::{format, string::String, vec::Vec};
use evolos_protocol::{Bus, UsbDevice, UsbKind};

/// Longer questions do not fit into a post once their text is packed.
pub const LONGEST_QUESTION: usize = 88 << 10;
const RULES: &str = include_str!("rules.md");
pub const EXAMPLE: &str = include_str!("example.js");
const ANSWER: &str = "First write one or two short sentences to the owner of the device, who is \
                      no programmer. The driver runs already when they read them. Say in plain \
                      words what they do with the device now, and which line they then see if it \
                      works. Do not explain the driver. Then write the whole program in one block \
                      that begins with ```js and ends with ```.";
const CAMERA: &str = include_str!("camera.js");
/// How much of the last lines of a try goes along.
const LONGEST_LOG: usize = 6 << 10;

/// What differs between the buses.
struct Words {
    functions: &'static str,
    can: &'static str,
    cannot: &'static str,
    example: &'static str,
    /// In the source code of FreeBSD.
    file: &'static str,
}

const USB: Words = Words {
    functions: include_str!("usb.md"),
    can: "It talks to one USB device with control requests, and with endpoints of the kinds bulk \
          and interrupt.",
    cannot: "Isochronous endpoints, except for the pictures of a camera. Most microphones, \
             speakers and headsets send their sound through them.",
    example: EXAMPLE,
    file: "sys/dev/usb/serial/uftdi.c",
};
const PCI: Words = Words {
    functions: include_str!("pci.md"),
    can: "It reads and sets the registers in one range of one PCI device, and the device \
          reads and writes memory that the driver takes for it.",
    cannot: "Interrupts, so the driver looks at the device about 200 times in a second. That is \
             too slow for smooth sound.",
    example: include_str!("pci.js"),
    file: "sys/dev/vr/if_vrreg.h",
};

fn words(device: &UsbDevice) -> &'static Words {
    match device.ids().bus {
        Bus::Usb => &USB,
        Bus::Pci => &PCI,
    }
}

/// Cameras that do not follow the standard say that only their manufacturer knows
/// what they are, or that they are cameras after all.
fn can_be_camera(device: &UsbDevice) -> bool {
    let mut classes = device.classes.iter().map(|class| class >> 16);
    device.pci.is_none() && classes.any(|class| matches!(class, 0x0E | 0xFF))
}

/// What a driver can do for a person today.
fn limits(device: &UsbDevice) -> String {
    let Words { can, cannot, .. } = words(device);
    let (network, a_network) = match device.is_network_card() {
        true => (
            "- It is the driver of a network card. Once the owner keeps it, EvolOS uses the card \
             for its network.\n",
            "",
        ),
        false => ("", "a network, "),
    };
    let (camera, a_camera) = match can_be_camera(device) {
        true => (
            "- If the device is a camera, its owner sees its live picture. The camera has to send \
             YUY2, NV12 or JPEG by itself.\n",
            "",
        ),
        false => ("", "a camera, "),
    };
    format!(
        include_str!("limits.md"),
        can = can,
        cannot = cannot,
        network = network,
        camera = camera,
        a_camera = a_camera,
        a_network = a_network
    )
}

fn functions(device: &UsbDevice) -> String {
    let more = match device {
        _ if device.is_network_card() => include_str!("network.md"),
        _ if can_be_camera(device) => include_str!("camera.md"),
        _ => "",
    };
    format!("{RULES}{}{more}", words(device).functions)
}

/// The papers on the desk of the workshop.
#[derive(Default)]
pub struct Known {
    pub device: UsbDevice,
    /// What the driver is for, as the model and the person agreed.
    pub goal: String,
    pub source: String,
    pub description: String,
    pub program: String,
    pub log: String,
    /// What is wrong with the program.
    pub mistake: String,
    /// What the reviewer says about it.
    pub review: String,
    /// What the reviewer says about the description.
    pub check: String,
    /// Why the model thinks that it cannot be done.
    pub obstacle: Option<String>,
}

/// The only question to the person before a driver runs comes from here.
pub fn guess(device: &UsbDevice) -> String {
    format!(
        "Somebody wants a driver for a device at their computer. It runs EvolOS, an independent \
         operating system, and you will write the driver.\n\n{}\n# The limits\n\n{}\n\
         # Your task\n\n\
         Ask the owner one short question to agree on what will be built. They are no \
         programmer, so write no numbers and no technical words, at most three short sentences. \
         Say what you think the device is, and what they will be able to do with it once the \
         driver is there. If its main use is not possible yet but something useful is, say both \
         plainly. End with: Is that right?\n\
         If nothing useful is possible within the limits, only say what the device is, and ask \
         nothing.\n\n\
         The last line of your answer is one of these two:\n\
         BUILD\n\
         STOP: why it is not possible yet, in one or two short sentences for the owner",
        about(device),
        limits(device)
    )
}

pub fn find(known: &Known) -> String {
    format!(
        "A device has no driver yet. The source code of FreeBSD may help to write one, and \
         its license allows that.\n\n{}\n# What the driver is for\n\n{}\n\n\
         Name the one or two files below sys/dev/ in the source tree of FreeBSD that say most \
         about this device or its chip family: registers, requests and what they answer. The \
         most useful one comes first, short files are better. Write only their paths, one on \
         each line, such as {}. If you do not know a file that exists, write only: none",
        about(&known.device),
        known.goal,
        words(&known.device).file
    )
}

pub fn describe(known: &Known) -> String {
    let task = format!(
        "Do not write a program yet. Write down how this device works, in at most 80 short \
         lines, so that a reviewer can check it and a program can be written from it:\n\
         1. What the device is, its chip family, and the standards it follows.\n\
         2. How it is prepared, step by step, with the exact requests or registers.\n\
         3. How data comes and goes: endpoints or rings, the layout of each message byte by \
         byte.\n\
         4. Every number that is needed, one on each line: name, value, where it comes from, and \
         whether you are sure of it.\n\
         5. What could harm the device or change it for good, so that the program leaves it \
         out.\n\
         6. What you do not know, and how careful reading from the device finds it out.\n\n\
         {}\n\
         The last line of your answer is one of these two:\n\
         BUILD\n\
         STOP: why nothing of what the owner wants is possible within these limits, in one or \
         two short sentences without technical words",
        limits(&known.device)
    );
    let papers = [
        ("The description so far", &*known.description),
        ("What a reviewer said about it", &known.check),
    ];
    ask(known, &task, &papers)
}

pub fn check(known: &Known) -> String {
    let decision = match &known.obstacle {
        Some(reason) => format!("It says that this cannot be built: {reason}"),
        None => "It says that this can be built.".into(),
    };
    let task = format!(
        "Another model wrote this description, and you review it before anybody writes a program \
         from it. The owner of the device cannot do that. Compare it with what you know:\n\
         1. Is it the right device, and is it about what the owner wants?\n\
         2. Are the requests, registers, numbers, byte orders and layouts right?\n\
         3. Could a step harm the device or change it for good?\n\
         4. What is missing that the program surely needs?\n\
         5. Is this decision right? {decision}\n\n\
         {}\n\
         Name at most ten findings, the most serious first, each in one or two sentences with \
         the correct value if you know it. Leave out style and praise. If there is none, write: \
         Nothing found.\n\
         The last line of your answer is one word, FAIL or PASS. Write FAIL if a finding is \
         harmful, or if a program could not work because of it. An uncertain number that the \
         description calls uncertain is no reason for FAIL.",
        limits(&known.device)
    );
    ask(known, &task, &[("The description", &*known.description)])
}

pub fn write(known: &Known) -> String {
    let task = format!(
        "Write the driver for this device. The description says how it works. A first version is \
         enough if it shows in the log that the device answers and does what the owner wants. \
         {ANSWER}"
    );
    let papers = [
        ("A driver for another device", words(&known.device).example),
        (
            "A driver for a camera",
            match can_be_camera(&known.device) {
                true => CAMERA,
                false => "",
            },
        ),
        ("The description", &known.description),
        ("What a reviewer said about it", &known.check),
    ];
    ask(known, &task, &papers)
}

pub fn correct(known: &Known) -> String {
    let task = format!("Correct the driver for this device. {ANSWER}");
    let papers = [
        ("The description", &*known.description),
        ("The program so far", &known.program),
        ("What went wrong", &known.mistake),
        ("What the reviewer said", &known.review),
        ("The last lines of its log", end_of(&known.log, LONGEST_LOG)),
    ];
    ask(known, &task, &papers)
}

pub fn review(known: &Known) -> String {
    let task = "Another model wrote this program, and you review it before it runs for the first \
                time. Neither its comments nor the description prove anything, so compare them \
                with what you know. Look for:\n\
                1. Harm that stays: writing to permanent memory, firmware, fuses, voltages or \
                clocks, and requests or registers of the manufacturer whose effect nobody \
                knows.\n\
                2. Harm to others: radio or data that leaves the device without need, a camera \
                that is on while nobody looks, and writing that never ends.\n\
                3. Wrong requests, registers, endpoints, addresses, lengths, checksums or byte \
                orders.\n\
                4. Mistakes that surely keep it from working: functions that EvolOS does not \
                have, waits that are too long.\n\
                Name at most ten findings, the most serious first, each in one or two sentences \
                with the function it is in. Leave out style and praise. If there is none, write: \
                Nothing found.\n\
                The last line of your answer is one word, FAIL or PASS. Write FAIL if the program \
                could harm the device for good, could send it to memory that the program did not \
                take, or surely cannot work. Write PASS if trying it is \
                safe, even if you are not sure that it works. An uncertain number in a request \
                that only reads is no reason for FAIL.";
    let papers = [
        ("The description", &*known.description),
        ("The program", &known.program),
    ];
    ask(known, task, &papers)
}

/// The files come last and get the room that is left.
fn ask(known: &Known, task: &str, papers: &[(&str, &str)]) -> String {
    let mut text = format!("{}\n{}", functions(&known.device), about(&known.device));
    if !known.goal.is_empty() {
        text += &format!("\n# What the driver is for\n\n{}\n", known.goal);
    }
    let papers = papers.iter().filter(|(_, paper)| !paper.is_empty());
    for (title, paper) in papers {
        text += &format!("\n# {title}\n\n{}\n", paper.trim_end());
    }
    text += &format!("\n# Your task\n\n{task}\n\n# Files of FreeBSD\n\n");
    let room = LONGEST_QUESTION.saturating_sub(text.len());
    text += match start_of(&known.source, room) {
        "" => "There are none. Work from what you know.",
        source => source,
    };
    text
}

pub fn about(device: &UsbDevice) -> String {
    let (bus, says) = match device.pci {
        None => ("USB", "it calls itself"),
        Some(_) => ("PCI", "it looks like a"),
    };
    let mut text = format!(
        "# The device\n\n{bus} device {:04x}:{:04x}",
        device.vendor, device.product
    );
    let name = device.name.replace(char::is_control, " ");
    if !name.trim().is_empty() {
        text += &format!(", {says} \"{}\"", name.trim());
    }
    let classes: Vec<_> = device
        .classes
        .iter()
        .map(|it| format!("{it:06x}"))
        .collect();
    if !classes.is_empty() {
        text += &format!("\nClass, subclass and protocol: {}", classes.join(", "));
    }
    if let Some(range) = device.pci {
        let kind = if range.are_ports {
            "I/O ports"
        } else {
            "memory range"
        };
        text += &format!(
            "\nIts registers are in {kind} {} (BAR{0}), which has {} bytes",
            range.bar, range.bytes
        );
        if range.reaches_all_memory {
            text += "\nNothing on this PC keeps the device from the memory of other programs, so \
                     every address that it gets has to be right";
        }
    }
    for endpoint in &device.endpoints {
        let kind = match endpoint.kind {
            UsbKind::Bulk => "bulk",
            UsbKind::Interrupt => "interrupt",
        };
        let way = match endpoint.address & 0x80 {
            0 => "to the device",
            _ => "from the device",
        };
        text += &format!(
            "\nEndpoint 0x{:02x}: {kind}, {way}, {} bytes, interface {}",
            endpoint.address, endpoint.size, endpoint.interface
        );
    }
    text + "\n"
}

/// Whole lines from the start.
pub fn start_of(text: &str, room: usize) -> &str {
    if text.len() <= room {
        return text;
    }
    let start = &text[..text.floor_char_boundary(room)];
    &start[..start.rfind('\n').map_or(0, |line| line + 1)]
}

/// Whole lines from the end.
pub fn end_of(text: &str, room: usize) -> &str {
    if text.len() <= room {
        return text;
    }
    let end = &text[text.ceil_char_boundary(text.len() - room)..];
    &end[end.find('\n').map_or(0, |line| line + 1)..]
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use evolos_protocol::{PciRange, UsbEndpoint};

    pub fn reader() -> UsbDevice {
        UsbDevice {
            vendor: 0x08E6,
            product: 0x4433,
            classes: vec![0x0B_0000],
            name: "Card\nreader".into(),
            endpoints: vec![UsbEndpoint {
                address: 0x81,
                kind: UsbKind::Interrupt,
                size: 64,
                interface: 0,
            }],
            ..UsbDevice::default()
        }
    }

    pub fn card() -> UsbDevice {
        UsbDevice {
            place: vec![0, 1, 0x10],
            vendor: 0x10EC,
            product: 0x8139,
            classes: vec![0x02_0000],
            name: "Network card from Realtek".into(),
            pci: Some(PciRange {
                bar: 1,
                bytes: 256,
                ..PciRange::default()
            }),
            ..UsbDevice::default()
        }
    }

    #[test]
    fn the_examples_follow_the_rules() {
        let usb = [USB.example, CAMERA].map(|example| (Bus::Usb, example));
        for (bus, example) in usb.into_iter().chain([(Bus::Pci, PCI.example)]) {
            assert_eq!(evolos_driver::check_for(bus, example), Ok(()));
        }
    }

    #[test]
    fn a_pci_device_has_rules_of_its_own() {
        let known = Known {
            device: card(),
            goal: "It shows its address.".into(),
            ..Known::default()
        };
        let all = [
            guess(&known.device),
            find(&known),
            describe(&known),
            check(&known),
            write(&known),
            review(&known),
        ];
        for question in &all {
            let device = "PCI device 10ec:8139, it looks like a \"Network card from Realtek\"";
            assert!(question.contains(device), "{question}");
            assert!(question.contains("memory range 1 (BAR1), which has 256 bytes"));
            for wrong in ["usb.", "USB", "Isochronous", "{can"] {
                assert!(!question.contains(wrong), "{wrong}: {question}");
            }
        }
        assert!(all[0].contains("Interrupts, so") && all[1].contains("if_vrreg.h"));
        for question in &all[2..] {
            assert!(question.contains("registers.read8(place)") && question.contains("Taboo"));
        }
        assert!(all[4].contains("Sound controllers") && !all[4].contains("GET_PORT_STATUS"));
    }

    #[test]
    fn the_model_learns_how_the_device_is_reached() {
        const DANGER: &str = "keeps the device from the memory of other programs";
        let mut device = card();
        assert!(!about(&device).contains(DANGER));
        device.pci = Some(PciRange {
            bar: 0,
            bytes: 8,
            are_ports: true,
            reaches_all_memory: true,
        });
        let text = about(&device);
        assert!(text.contains("in I/O ports 0 (BAR0), which has 8 bytes"));
        assert!(text.contains(DANGER));
    }

    #[test]
    fn only_a_network_card_gets_the_network() {
        let sound = UsbDevice {
            classes: vec![0x04_0300],
            ..card()
        };
        for (device, is_card) in [(card(), true), (sound, false), (reader(), false)] {
            let limits = guess(&device);
            assert_eq!(
                limits.contains("EvolOS uses the card for its network"),
                is_card
            );
            assert_eq!(limits.contains("a network, a disk"), !is_card);
            let known = Known {
                device,
                ..Known::default()
            };
            assert_eq!(write(&known).contains("network.receive("), is_card);
        }
    }

    #[test]
    fn only_what_can_be_a_camera_gets_its_rules() {
        let camera = UsbDevice {
            classes: vec![0xFF_0000],
            ..reader()
        };
        for (device, can_be) in [(camera, true), (reader(), false), (card(), false)] {
            let limits = guess(&device);
            assert_eq!(limits.contains("sees its live picture"), can_be);
            assert_eq!(limits.contains("programs a camera, sound"), !can_be);
            let known = Known {
                device,
                ..Known::default()
            };
            let write = write(&known);
            assert_eq!(write.contains("camera.modes(list)"), can_be);
            assert_eq!(write.contains("A made-up camera"), can_be);
            assert_eq!(review(&known).contains("begin(mode)"), can_be);
        }
    }

    #[test]
    fn a_model_gets_what_it_needs_and_not_more() {
        let known = Known {
            device: reader(),
            goal: "It tells whether there is a card.".into(),
            source: "#define STATUS 0x65\n".into(),
            description: "It answers 0x81.".into(),
            program: "function start() {}".into(),
            log: "Nothing came\n".into(),
            mistake: "It does not work.".into(),
            review: "It waits too long.".into(),
            check: "The answer has 10 bytes.".into(),
            obstacle: Some("It needs firmware.".into()),
        };
        for first in [guess(&known.device), find(&known)] {
            assert!(first.contains("08e6:4433, it calls itself \"Card reader\""));
            assert!(first.contains("0b0000") && first.contains("Endpoint 0x81: interrupt, from"));
        }
        assert!(guess(&known.device).contains("Isochronous"));

        let describe = describe(&known);
        assert!(describe.contains("from what you know") && describe.contains("STATUS 0x65"));
        assert!(describe.contains("The answer has 10 bytes.") && describe.contains("STOP"));
        let check = check(&known);
        assert!(check.contains("It answers 0x81") && check.contains("built: It needs firmware."));
        assert!(!check.contains("The answer has 10 bytes."), "a fresh look");
        let write = write(&known);
        assert!(write.contains("GET_PORT_STATUS") && write.contains("It answers 0x81"));
        assert!(!write.contains("Nothing came"));
        let correct = correct(&known);
        for needed in [
            "It answers 0x81",
            "function start() {}",
            "Nothing came",
            "0x65",
            "It waits too long.",
        ] {
            assert!(correct.contains(needed), "{needed}");
        }
        assert!(correct.contains("It does not work.") && !correct.contains("PORT_STATUS"));
        for question in [&describe, &check, &write, &correct, &find(&known)] {
            assert!(question.contains("It tells whether there is a card."));
        }

        let review = review(&known);
        for needed in ["It answers 0x81", "function start() {}", "0x65", "PASS"] {
            assert!(review.contains(needed), "{needed}");
        }
        assert!(!review.contains("It waits too long.") && !review.contains("Nothing came"));
    }

    #[test]
    fn a_model_can_work_without_files() {
        let known = Known {
            device: reader(),
            ..Known::default()
        };
        assert!(describe(&known).ends_with("There are none. Work from what you know."));
    }

    #[test]
    fn no_question_is_too_long() {
        let line = "#define NOTHING 0\n";
        let much = line.repeat((64 << 10) / line.len());
        let known = Known {
            device: reader(),
            source: much.clone(),
            description: much[..12 << 10].into(),
            program: much[..40 << 10].into(),
            log: much.clone(),
            mistake: "It does not work.".into(),
            ..Known::default()
        };
        assert!(describe(&known).contains(&*much), "everything fits");
        let correct = correct(&known);
        assert!(correct.len() <= LONGEST_QUESTION && correct.ends_with(line));
        assert!(correct.len() > LONGEST_QUESTION - 100);
    }

    #[test]
    fn papers_are_cut_between_lines() {
        assert_eq!(start_of("one\ntwo\n", 6), "one\n");
        assert_eq!(start_of("öööö", 3), "");
        assert_eq!(end_of("one\ntwo\n", 6), "two\n");
        assert_eq!(end_of("one", 3), "one");
    }
}
