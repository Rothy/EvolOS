//! What the view says, in plain words.

use alloc::{
    format,
    string::{String, ToString},
};
use core::time::Duration;
use evolos_device::{Function, Kind, Pull, Refusal, Right};
use evolos_protocol::{DeviceInfo, DeviceKind, DeviceProblem};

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
            "Sensors and screens are connected here. EvolOS cannot show their values yet.".into()
        }
        DeviceProblem::Refused(_) => "The device refused this. Nothing was changed.".into(),
        DeviceProblem::Nonsense => {
            "The device answered something that makes no sense, so its state is not known.".into()
        }
    }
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
        Right::Develop => "Change how it is set up, such as its name, network and connections.",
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
        Kind::Bus { clock } => format!("Sensors and screens at pins {pin} and {clock}"),
    }
}

pub(crate) fn since(contact: Option<Duration>, now: Duration) -> String {
    let Some(contact) = contact else {
        return "Not since EvolOS started".into();
    };
    let count = |number: u64, unit: &str| {
        let ending = if number == 1 { "" } else { "s" };
        format!("{number} {unit}{ending} ago")
    };
    match now.saturating_sub(contact).as_secs() {
        0..60 => "Just now".to_string(),
        seconds @ 60..3600 => count(seconds / 60, "minute"),
        seconds @ 3600..86_400 => count(seconds / 3600, "hour"),
        seconds => count(seconds / 86_400, "day"),
    }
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
