//! What the view says, in plain words.

use alloc::{
    format,
    string::{String, ToString},
};
use core::time::Duration;
use evolos_device::{
    Caution, Change, Function, Kind, Link, NetworkProblem, NetworkStatus, Problem, Pull, Refusal,
    Right, Start, Task, Value,
};
use evolos_elements::font::with_boxes;
use evolos_protocol::{DeviceInfo, DeviceKind, DeviceProblem, Standing};

/// Why something did not happen, and what helps.
pub fn explain(problem: &DeviceProblem) -> String {
    match problem {
        DeviceProblem::UnknownDevice => "This device is not in the list any more.".into(),
        DeviceProblem::UnknownFunction => "The device has no function with this name.".into(),
        DeviceProblem::NotAnOutput => "This can only be read, not switched.".into(),
        DeviceProblem::Missing(right) => format!(
            "EvolOS may not do this here. Turn on \"{}\" for this device first.",
            right_name(*right)
        ),
        DeviceProblem::Consent => "This needs your yes first.".into(),
        DeviceProblem::Changed => {
            "The device has other functions than before. Look at them first.".into()
        }
        DeviceProblem::Unreachable => {
            "The device was not reached, so nothing happened. Is it switched on?".into()
        }
        DeviceProblem::Unconfirmed => "The device got the order but did not answer, so its state \
                                       is not known."
            .into(),
        DeviceProblem::Passive => {
            "This EvolOS keeps a copy for its unit. Do this on the active manager.".into()
        }
        DeviceProblem::Busy => "The device has too much to do. Try again in a moment.".into(),
        DeviceProblem::TooMany => "A device cannot have so many functions.".into(),
        DeviceProblem::Refused(Refusal::NotAllowed(right)) => format!(
            "The device itself does not allow \"{}\". Only its cable can change that.",
            right_name(*right)
        ),
        DeviceProblem::Refused(Refusal::OtherVersion) => {
            "The firmware of the device does not fit this version of EvolOS.".into()
        }
        DeviceProblem::Refused(Refusal::Bus) => {
            "Many parts are connected here. Each has values of its own, on the page of the device."
                .into()
        }
        DeviceProblem::Refused(Refusal::Name) => {
            "The device does not take this name. Use letters, digits, spaces, - and _.".into()
        }
        DeviceProblem::Refused(Refusal::Access) => {
            "No Wi-Fi can have such a name or password.".into()
        }
        DeviceProblem::Refused(Refusal::NotSaved) => {
            "The device could not save this. Nothing was changed.".into()
        }
        DeviceProblem::Refused(Refusal::Description { problem, .. }) => wrong(*problem),
        DeviceProblem::Refused(Refusal::NotLeading { .. }) => {
            "The device obeys another EvolOS now. Nothing was changed.".into()
        }
        DeviceProblem::Refused(Refusal::Signature) => {
            "The device does not take firmware from this EvolOS yet. Plug it in over USB and pair it \
             again."
                .into()
        }
        DeviceProblem::Refused(Refusal::Length) => {
            "The device has no room for this firmware.".into()
        }
        DeviceProblem::Refused(Refusal::Bootloader) => {
            "The device could not go back if the new firmware failed. Install EvolOS Embedded once \
             more over the cable."
                .into()
        }
        DeviceProblem::NoUpdate => "There is no newer firmware for this device.".into(),
        DeviceProblem::NeverUpdates => {
            "This device never gets new firmware. You can change that on its page.".into()
        }
        DeviceProblem::BadFile => "The file on the stick is damaged or changed.".into(),
        DeviceProblem::OldFirmware => "This device needs newer firmware for it.".into(),
        DeviceProblem::SameDevice => "Choose two different devices.".into(),
        DeviceProblem::AlreadyIntroduced => "The device uses this output already.".into(),
        DeviceProblem::NameTaken => "Something on this device has this name already.".into(),
        DeviceProblem::NoRule => "This cannot be the name of a Wi-Fi or of a group.".into(),
        DeviceProblem::TooManyRules => {
            "There is no room for another Wi-Fi. Remove the one of another group first.".into()
        }
        DeviceProblem::NothingToMove => {
            "The groups or their Wi-Fi changed, so no device was moved. Look at them again.".into()
        }
        DeviceProblem::OtherMove => {
            "Other devices are moving to another Wi-Fi. Wait for them, or stop it first.".into()
        }
        DeviceProblem::NotReached => {
            "The computer that keeps your list does not answer at the moment, so this was not \
             changed. Try again."
                .into()
        }
        DeviceProblem::LineEnded => {
            "The connection to the computer that keeps your list ended before the answer, so \
             nobody knows whether this was done. You see it here once it answers."
                .into()
        }
        DeviceProblem::ChangedMeanwhile => {
            "Somebody changed this on another computer in the meantime. Look at it again, and then \
             save."
                .into()
        }
        DeviceProblem::Name => "Another device has this name.".into(),
        DeviceProblem::UnknownIntroduction => {
            "The devices do not know each other any more.".into()
        }
        DeviceProblem::Refused(_) => "The device refused this. Nothing was changed.".into(),
        DeviceProblem::Nonsense => {
            "The device answered something that makes no sense, so its state is not known.".into()
        }
    }
}

/// Why a device does not take a function.
fn wrong(problem: Problem) -> String {
    match problem {
        Problem::Name => "The device does not take this name.".into(),
        Problem::NameTwice => "Something else here has this name.".into(),
        Problem::NoSuchPin => "This chip has no such pin.".into(),
        Problem::PinTwice => "Something else is at this pin already.".into(),
        Problem::PinNeeded(task) => {
            format!("The chip needs this pin itself, {}.", task_name(task))
        }
        Problem::SecondBus => "A device can have only one I2C bus.".into(),
    }
}

const fn task_name(task: Task) -> &'static str {
    match task {
        Task::Start => "to choose how it starts",
        Task::StartMessages => "for messages while it starts",
        Task::Flash => "for its memory",
        Task::Usb => "for USB",
    }
}

/// What to know about pins that work, but have a second task.
pub(crate) fn cautions(all: &[Caution]) -> Option<String> {
    let mut text = String::new();
    for one in all {
        let task = task_name(one.task);
        text += &format!("The chip also uses the pin of {} {task}. ", one.name);
    }
    (!text.is_empty()).then(|| format!("{text}What is connected there can disturb it."))
}

pub(crate) const fn right_name(right: Right) -> &'static str {
    match right {
        Right::Observe => "Observe",
        Right::Control => "Control",
        Right::Develop => "Change the setup",
    }
}

pub(crate) const fn right_text(right: Right) -> &'static str {
    match right {
        Right::Observe => "See the state of this device.",
        Right::Control => "Use what it offers, by a button or an order in the chat.",
        Right::Develop => {
            "Change how it is set up, such as its name, network, connections and firmware."
        }
    }
}

/// What the device was told about a function.
pub(crate) fn wiring(function: &Function) -> String {
    let pin = function.pin;
    match function.kind {
        Kind::Output { safe, .. } => {
            let safe = if safe { "on" } else { "off" };
            format!("Output at pin {pin}, {safe} after every start")
        }
        Kind::Input { pull, .. } => {
            let resistor = match pull {
                Pull::None => "",
                Pull::Up | Pull::Down => ", held by a resistor in the chip",
            };
            format!("Input at pin {pin}{resistor}")
        }
        Kind::Bus { clock } => format!("I2C bus for sensors and screens at pins {pin} and {clock}"),
    }
}

pub(crate) fn since(contact: Option<Duration>, now: Duration) -> String {
    let Some(contact) = contact else {
        return "Not since EvolOS started".into();
    };
    match now.saturating_sub(contact).as_secs() {
        0..60 => "Just now".to_string(),
        seconds => format!("{} ago", span(seconds)),
    }
}

pub(crate) fn count(number: u64, unit: &str) -> String {
    let ending = if number == 1 { "" } else { "s" };
    format!("{number} {unit}{ending}")
}

pub(crate) fn span(seconds: u64) -> String {
    match seconds {
        0..60 => count(seconds, "second"),
        60..3600 => count(seconds / 60, "minute"),
        3600..86_400 => count(seconds / 3600, "hour"),
        _ => count(seconds / 86_400, "day"),
    }
}

pub(crate) const fn start(start: Start) -> &'static str {
    match start {
        Start::Power => "It got power",
        Start::Cable => "Asked for over the cable",
        Start::Update => "New firmware",
        Start::Crash => "An error in the firmware",
        Start::Hang => "The firmware did not react any more",
        Start::LowVoltage => "Too little voltage",
        Start::Other => "Not known",
    }
}

pub(crate) fn wifi(status: &NetworkStatus) -> String {
    let link = match &status.link {
        Link::Off => "None".into(),
        Link::Connecting(None) => "Connecting".into(),
        Link::Connecting(Some(problem)) => format!("Not connected, {}", network(*problem)),
        Link::Connected { name, signal, .. } => {
            let strength = match signal {
                -60.. => "strong",
                -75..-60 => "good",
                _ => "weak",
            };
            format!("{}, {strength} signal ({signal} dBm)", plain(name))
        }
    };
    match &status.change {
        Change::None | Change::Accepted(_) => link,
        Change::Trying(name) => format!("{link}. Trying {}", plain(name)),
        Change::Failed(name, problem) => {
            let name = plain(name);
            format!("{link}. {name} did not work, {}", network(*problem))
        }
    }
}

pub(crate) const fn network(problem: NetworkProblem) -> &'static str {
    match problem {
        NetworkProblem::NotFound => "it was not found",
        NetworkProblem::Password => "most likely the password is wrong",
        NetworkProblem::NoAddress => "it gave no address",
        NetworkProblem::NotSaved => "it could not be saved",
        NetworkProblem::Silent => "because the network did not answer in time",
        NetworkProblem::Other | NetworkProblem::Reason(_) => "for an unknown reason",
    }
}

/// Anybody can give a network a name with characters that change the text, or that leave
/// nothing on the screen.
pub(crate) fn plain(name: &str) -> String {
    let letters = name.chars().filter(|letter| !letter.is_control());
    with_boxes(&letters.collect::<String>())
}

pub(crate) fn memory(bytes: u32) -> String {
    format!("{} KB free", bytes / 1024)
}

pub(crate) fn address(address: u8) -> String {
    format!("0x{address:02X}")
}

/// From the factory, as it is usually written.
pub(crate) fn id(id: [u8; 6]) -> String {
    id.map(|byte| format!("{byte:02X}")).join(":")
}

/// With one digit after the point.
pub(crate) fn measured(value: &Value) -> String {
    let rounded = (value.thousandths.unsigned_abs() + 50) / 100;
    let is_below = value.thousandths < 0 && rounded > 0;
    let minus = if is_below { "-" } else { "" };
    let (whole, tenth) = (rounded / 10, rounded % 10);
    let what = plain(&value.what);
    let mut letters = what.chars();
    let first = letters.next().map(|letter| letter.to_uppercase());
    let first: String = first.into_iter().flatten().collect();
    let unit = plain(&value.unit);
    format!("{first}{} {minus}{whole}.{tenth} {unit}", letters.as_str())
}

/// What it is, for people.
pub(crate) const fn kind_name(kind: DeviceKind) -> &'static str {
    match kind {
        DeviceKind::Embedded => "Embedded",
        DeviceKind::Computer => "EvolOS",
    }
}

pub(crate) fn version(info: &DeviceInfo) -> &str {
    match info.firmware.as_str() {
        "" => "Not known",
        version => version,
    }
}

/// Sorts "Sensor 2" before "Sensor 10": each number begins with its length.
pub(crate) fn in_order(name: &str) -> String {
    let name = name.to_lowercase();
    let mut key = String::new();
    let mut rest = name.as_str();
    while let Some(start) = rest.find(|letter: char| letter.is_ascii_digit()) {
        key.push_str(&rest[..start]);
        rest = rest[start..].trim_start_matches('0');
        let end = rest.find(|letter: char| !letter.is_ascii_digit());
        let (number, after) = rest.split_at(end.unwrap_or(rest.len()));
        key.push(char::from(b'0' + number.len().min(9) as u8));
        key.push_str(number);
        rest = after;
    }
    key + rest
}

/// How a device stands to the unit, `None` if there is nothing to say.
pub const fn standing(standing: Standing) -> Option<&'static str> {
    match standing {
        Standing::Unknown => None,
        Standing::Fine => Some("Knows all managers"),
        Standing::NeedsCable => Some("Pair it once more by USB, so that other managers can use it"),
        Standing::Other => Some("Obeys another EvolOS"),
        Standing::NoRoom => Some("Has no room for all managers"),
    }
}
