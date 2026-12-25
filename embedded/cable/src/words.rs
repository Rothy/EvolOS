//! What a device says, in words for people.

use evolos_device::{About, Functions, Kept, Problem, Refusal, Start, Task};

pub fn about(about: &About) -> String {
    let id: Vec<_> = about.id.iter().map(|byte| format!("{byte:02x}")).collect();
    let start = match about.start {
        Start::Power => "power on",
        Start::Cable => "over the cable",
        Start::Crash => "an error in the firmware",
        Start::Hang => "the firmware did not react",
        Start::LowVoltage => "too little voltage",
        Start::Other => "another reason",
    };
    let description = match about.description {
        Kept::Nothing => "none yet",
        Kept::Description => "saved",
        Kept::Damaged => "damaged or not possible with this firmware, no pin is used",
    };
    format!(
        "Chip: {}\nFirmware: {}\nId: {}\nRunning for: {} s\nFree memory: {} KB\n\
         Last start: {start}\nDescription: {description}",
        about.chip,
        about.firmware,
        id.join(":"),
        about.uptime_seconds,
        about.free_memory / 1024,
    )
}

pub fn task(task: Task) -> &'static str {
    match task {
        Task::Start => {
            "its level decides how the chip starts, so nothing connected may hold it during a start"
        }
        Task::StartMessages => "the chip writes messages there while it starts",
        Task::Flash => "the chip needs it for its memory",
        Task::Usb => "the chip needs it for USB",
    }
}

/// `sent` is the description that was refused, if it was one.
pub fn refusal(refusal: &Refusal, sent: Option<&Functions>) -> String {
    match refusal {
        Refusal::NotUnderstood => "The device did not understand this.".into(),
        Refusal::OtherVersion => "The device and this tool have different versions.".into(),
        Refusal::UnknownName => "The device has no function with this name.".into(),
        Refusal::NotAnOutput => "This is an input. It can only be read.".into(),
        Refusal::NotSaved => "The device could not save this. Nothing was changed.".into(),
        Refusal::Description { index, problem } => {
            let function = sent.and_then(|sent| sent.get(usize::from(*index)));
            let (name, pin) =
                function.map_or(("?", 0), |function| (function.name.as_str(), function.pin));
            let why = match problem {
                Problem::Name => {
                    "a name needs letters or digits, with spaces, - and _ between them".into()
                }
                Problem::NameTwice => "another function has the same name".into(),
                Problem::NoSuchPin => format!("this chip has no pin {pin}"),
                Problem::PinTwice => format!("another function uses pin {pin}"),
                Problem::PinNeeded(needed) => format!("pin {pin} is not free, {}", task(*needed)),
            };
            format!("\"{name}\" is not possible: {why}. Nothing was changed.")
        }
    }
}
