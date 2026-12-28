//! What a model is asked, one question for each step.

use alloc::{format, string::String, vec::Vec};
use evolos_protocol::{UsbDevice, UsbKind};

/// Longer questions do not fit into a post once their text is packed.
pub const LONGEST_QUESTION: usize = 88 << 10;
const RULES: &str = include_str!("rules.md");
/// What a driver can do for a person today.
const LIMITS: &str = include_str!("limits.md");
pub const EXAMPLE: &str = include_str!("example.js");
const ANSWER: &str = "First write one or two short sentences to the owner of the device, who is \
                      no programmer. The driver runs already when they read them. Say in plain \
                      words what they do with the device now, and which line they then see if it \
                      works. Do not explain the driver. Then write the whole program in one block \
                      that begins with ```js and ends with ```.";
/// How much of the last lines of a try goes along.
const LONGEST_LOG: usize = 6 << 10;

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
         operating system, and you will write the driver.\n\n{}\n# The limits\n\n{LIMITS}\n\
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
        about(device)
    )
}

pub fn find(known: &Known) -> String {
    format!(
        "A USB device has no driver yet. The source code of FreeBSD may help to write one, and \
         its license allows that.\n\n{}\n# What the driver is for\n\n{}\n\n\
         Name the one or two files below sys/dev/ in the source tree of FreeBSD that say most \
         about this device or its chip family: registers, requests and what they answer. The \
         most useful one comes first, short files are better. Write only their paths, one on \
         each line, such as sys/dev/usb/serial/uftdi.c. If you do not know a file that exists, \
         write only: none",
        about(&known.device),
        known.goal
    )
}

pub fn describe(known: &Known) -> String {
    let task = format!(
        "Do not write a program yet. Write down how this device works, in at most 80 short \
         lines, so that a reviewer can check it and a program can be written from it:\n\
         1. What the device is, its chip family, and the standards it follows.\n\
         2. How it is prepared, step by step, with the exact requests.\n\
         3. How data comes and goes: endpoints, the layout of each message byte by byte.\n\
         4. Every number that is needed, one on each line: name, value, where it comes from, and \
         whether you are sure of it.\n\
         5. What could harm the device or change it for good, so that the program leaves it \
         out.\n\
         6. What you do not know, and how careful reading from the device finds it out.\n\n\
         {LIMITS}\n\
         The last line of your answer is one of these two:\n\
         BUILD\n\
         STOP: why nothing of what the owner wants is possible within these limits, in one or \
         two short sentences without technical words"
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
         2. Are the requests, numbers, byte orders and layouts right?\n\
         3. Could a step harm the device or change it for good?\n\
         4. What is missing that the program surely needs?\n\
         5. Is this decision right? {decision}\n\n\
         {LIMITS}\n\
         Name at most ten findings, the most serious first, each in one or two sentences with \
         the correct value if you know it. Leave out style and praise. If there is none, write: \
         Nothing found.\n\
         The last line of your answer is one word, FAIL or PASS. Write FAIL if a finding is \
         harmful, or if a program could not work because of it. An uncertain number that the \
         description calls uncertain is no reason for FAIL."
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
        ("A driver for another device", EXAMPLE),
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
                clocks, and requests of the manufacturer whose effect nobody knows.\n\
                2. Harm to others: radio or data that leaves the device without need, and writing \
                that never ends.\n\
                3. Wrong requests, endpoints, lengths, checksums or byte orders.\n\
                4. Mistakes that surely keep it from working: functions that EvolOS does not \
                have, waits that are too long.\n\
                Name at most ten findings, the most serious first, each in one or two sentences \
                with the function it is in. Leave out style and praise. If there is none, write: \
                Nothing found.\n\
                The last line of your answer is one word, FAIL or PASS. Write FAIL if the program \
                could harm the device for good or surely cannot work. Write PASS if trying it is \
                safe, even if you are not sure that it works. An uncertain number in a request \
                that only reads is no reason for FAIL.";
    let papers = [
        ("The description", &*known.description),
        ("The program", &known.program),
    ];
    ask(known, task, &papers)
}

/// The documents come last and get the room that is left.
fn ask(known: &Known, task: &str, papers: &[(&str, &str)]) -> String {
    let mut text = format!("{RULES}\n{}", about(&known.device));
    if !known.goal.is_empty() {
        text += &format!("\n# What the driver is for\n\n{}\n", known.goal);
    }
    let papers = papers.iter().filter(|(_, paper)| !paper.is_empty());
    for (title, paper) in papers {
        text += &format!("\n# {title}\n\n{}\n", paper.trim_end());
    }
    text += &format!("\n# Your task\n\n{task}\n\n# The documents\n\n");
    let room = LONGEST_QUESTION.saturating_sub(text.len());
    text += match start_of(&known.source, room) {
        "" => "There are none. Work from what you know.",
        source => source,
    };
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
    fn a_model_can_work_without_documents() {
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
