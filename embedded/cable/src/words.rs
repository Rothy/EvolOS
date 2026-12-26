//! What a device says, in words for people.

use evolos_device::{
    About, Change, Functions, Kept, LastUpdate, Link, NetworkProblem, NetworkStatus, Problem,
    Refusal, Right, Start, Task,
};

pub fn about(about: &About) -> String {
    let id: Vec<_> = about.id.iter().map(|byte| format!("{byte:02x}")).collect();
    let start = match about.start {
        Start::Power => "power on",
        Start::Cable => "over the cable",
        Start::Update => "a new firmware",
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
    let update = match about.update {
        LastUpdate::Fine => "",
        LastUpdate::Trial => "\nThis firmware is new and on trial",
        LastUpdate::WentBack => "\nThe last update did not work, so this is the old firmware again",
    };
    let name = if about.name.is_empty() {
        "none yet"
    } else {
        &about.name
    };
    format!(
        "Name: {name}\nChip: {}\nFirmware: {}\nId: {}\nRunning for: {} s\nFree memory: {} KB\n\
         Last start: {start}\nDescription: {description}{update}",
        about.chip,
        about.firmware,
        id.join(":"),
        about.uptime_seconds,
        about.free_memory / 1024,
    )
}

pub fn network(status: &NetworkStatus) -> String {
    let link = match &status.link {
        Link::Off => "no network".into(),
        Link::Connecting(None) => "connecting".into(),
        Link::Connecting(Some(problem)) => format!("trying again, {}", why(*problem)),
        Link::Connected {
            name,
            addresses,
            signal,
        } => {
            let addresses: Vec<_> = addresses.iter().map(ToString::to_string).collect();
            let addresses = addresses.join(" and ");
            format!("connected to \"{name}\" as {addresses}, signal {signal} dBm")
        }
    };
    let change = match &status.change {
        Change::None => String::new(),
        Change::Trying(name) => format!("\nTrying: \"{name}\""),
        Change::Accepted(name) => format!("\nLast change: \"{name}\" works and is saved"),
        Change::Failed(name, problem) => {
            format!("\nLast change: \"{name}\" was not used, {}", why(*problem))
        }
    };
    let kept = status
        .kept
        .as_deref()
        .map_or("none".into(), |name| format!("\"{name}\""));
    format!("Wi-Fi: {link}\nSaved network: {kept}{change}")
}

fn why(problem: NetworkProblem) -> &'static str {
    match problem {
        NetworkProblem::NotFound => "the network was not found (only 2.4 GHz is possible)",
        NetworkProblem::Password => "the password is probably wrong",
        NetworkProblem::NoAddress => "the network assigned no address",
        NetworkProblem::NotSaved => "the device could not save it",
        NetworkProblem::Other => "the connection failed",
    }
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
        Refusal::Access => {
            "A network needs a name, and a password of 8 to 63 characters or none.".into()
        }
        Refusal::Name => {
            "A name needs letters or digits, with spaces, - and _ between them.".into()
        }
        Refusal::NotAllowed(right) => format!(
            "This PC may not do this. It needs the right to {}.",
            match right {
                Right::Observe => "observe",
                Right::Control => "control",
                Right::Develop => "develop",
            }
        ),
        Refusal::OnlyCable => "This is only possible over the cable.".into(),
        Refusal::Key => "This key cannot belong to anybody.".into(),
        Refusal::TooManyOwners => "The device has four owners already.".into(),
        Refusal::TooManyPublishers => "The device trusts four publishers already.".into(),
        Refusal::Signature => {
            "The device does not trust whoever signed this firmware. Trust is given over the cable."
                .into()
        }
        Refusal::OtherChip => "This firmware is for another chip.".into(),
        Refusal::Length => "This firmware does not fit.".into(),
        Refusal::NoUpdate => "The device knows nothing of this update. Start it again.".into(),
        Refusal::Damaged => "The firmware arrived damaged and was not used. Try it again.".into(),
        Refusal::Bootloader => {
            "This device could not go back to its old firmware if the new one failed. Install \
             once over the cable, see embedded/README.md."
                .into()
        }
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
