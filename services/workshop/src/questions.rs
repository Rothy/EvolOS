//! What a model is asked, one question for each step.

use alloc::{format, string::String, vec::Vec};
use evolos_protocol::{UsbDevice, UsbKind};

/// Longer questions do not fit into a post once their text is packed.
pub const LONGEST_QUESTION: usize = 88 << 10;
const RULES: &str = include_str!("rules.md");
pub const EXAMPLE: &str = include_str!("example.js");
/// How much of the last lines of a try goes along.
const LONGEST_LOG: usize = 6 << 10;

/// The papers on the desk of the workshop.
#[derive(Default)]
pub struct Known {
    pub device: UsbDevice,
    pub source: String,
    pub description: String,
    pub program: String,
    pub log: String,
    /// What is wrong with the program.
    pub problem: String,
}

pub fn find(device: &UsbDevice) -> String {
    format!(
        "A USB device has no driver yet. Its driver will be written from the source code of \
         FreeBSD, whose license allows it.\n\n{}\n\
         Name the one or two files below sys/dev/ in the source tree of FreeBSD that say most \
         about this device or its chip family: registers, requests and what they answer. The \
         most useful one comes first, short files are better. Write only their paths, one on \
         each line, such as sys/dev/usb/serial/uftdi.c. If you do not know a file that exists, \
         write only: none",
        about(device)
    )
}

pub fn describe(known: &Known) -> String {
    let task = "Do not write a program yet. Write down how this device works, in at most 80 short \
                lines, so that a person can check it and a program can be written from it:\n\
                1. What the device is, and which parts of the documents are about it.\n\
                2. How it is prepared, step by step, with the exact requests.\n\
                3. How data comes and goes: endpoints, the layout of each message byte by byte.\n\
                4. Every number that is needed, one on each line: name, value, and its source as \
                file and name in it.\n\
                5. What could harm the device or change it for good, so that the program leaves \
                it out.\n\
                6. What the documents do not say.";
    ask(known, task, &[])
}

pub fn write(known: &Known) -> String {
    let task = "Write the driver for this device from the description and the documents. A first \
                version is enough if it shows in the log that the device answers and does its \
                main work. Answer with the whole program in one block that begins with ```js and \
                ends with ```.";
    let papers = [
        ("A driver for another device", EXAMPLE),
        (
            "The description, which a person has read",
            &known.description,
        ),
    ];
    ask(known, task, &papers)
}

pub fn correct(known: &Known) -> String {
    let task = "Correct the driver for this device. First say in one or two sentences what was \
                wrong. Then write the whole program again in one block that begins with ```js \
                and ends with ```.";
    let papers = [
        (
            "The description, which a person has read",
            &*known.description,
        ),
        ("The program so far", &known.program),
        ("What went wrong", &known.problem),
        ("The last lines of its log", end_of(&known.log, LONGEST_LOG)),
    ];
    ask(known, task, &papers)
}

/// The documents come last and get the room that is left.
fn ask(known: &Known, task: &str, papers: &[(&str, &str)]) -> String {
    let mut text = format!("{RULES}\n{}", about(&known.device));
    let papers = papers.iter().filter(|(_, paper)| !paper.is_empty());
    for (title, paper) in papers {
        text += &format!("\n# {title}\n\n{}\n", paper.trim_end());
    }
    text += &format!("\n# Your task\n\n{task}\n\n# The documents\n\n");
    let room = LONGEST_QUESTION.saturating_sub(text.len());
    let source = start_of(&known.source, room);
    text += source;
    text
}

pub fn about(device: &UsbDevice) -> String {
    let mut text = format!(
        "# The device\n\nUSB device {:04x}:{:04x}",
        device.vendor, device.product
    );
    let name = device.name.replace(char::is_control, " ");
    if !name.trim().is_empty() {
        text += &format!(", it calls itself \"{}\"", name.trim());
    }
    let classes: Vec<_> = device
        .classes
        .iter()
        .map(|it| format!("{it:06x}"))
        .collect();
    if !classes.is_empty() {
        text += &format!("\nClass, subclass and protocol: {}", classes.join(", "));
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
    use evolos_protocol::UsbEndpoint;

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

    #[test]
    fn the_example_follows_the_rules() {
        assert_eq!(evolos_driver::check_usb(EXAMPLE), Ok(()));
    }

    #[test]
    fn a_model_gets_what_it_needs_and_not_more() {
        let known = Known {
            device: reader(),
            source: "#define STATUS 0x65\n".into(),
            description: "It answers 0x81.".into(),
            program: "function start() {}".into(),
            log: "Nothing came\n".into(),
            problem: "It does not work.".into(),
        };
        let find = find(&known.device);
        assert!(find.contains("08e6:4433, it calls itself \"Card reader\""));
        assert!(find.contains("0b0000") && find.contains("Endpoint 0x81: interrupt, from"));

        let describe = describe(&known);
        assert!(describe.contains("never from memory") && describe.contains("STATUS 0x65"));
        assert!(!describe.contains("It answers 0x81"));
        let write = write(&known);
        assert!(write.contains("GET_PORT_STATUS") && write.contains("It answers 0x81"));
        assert!(!write.contains("Nothing came"));
        let correct = correct(&known);
        for needed in [
            "It answers 0x81",
            "function start() {}",
            "Nothing came",
            "0x65",
        ] {
            assert!(correct.contains(needed), "{needed}");
        }
        assert!(correct.contains("It does not work.") && !correct.contains("PORT_STATUS"));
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
            problem: "It does not work.".into(),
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
