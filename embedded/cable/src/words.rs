//! What a device says, in words for people.

use evolos_device::{
    About, Change, Functions, Health, Kept, Kind, LastUpdate, Link, MAX_RULES, NetworkName,
    NetworkProblem, NetworkStatus, Networks, Part, Problem, Refusal, Right, Start, Task, Trouble,
    Used, Value,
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

/// One line for a part, with what it measures.
/// Two rows of dots in one line of text. Every row starts with a new byte.
pub fn picture(width: usize, dots: &[u8]) -> String {
    let rows: Vec<_> = dots.chunks(width.div_ceil(8).max(1)).collect();
    let lit = |row: Option<&&[u8]>, x: usize| {
        let byte = row.and_then(|row| row.get(x / 8)).unwrap_or(&0);
        byte << (x % 8) & 0x80 != 0
    };
    let line = |pair: &[&[u8]]| {
        let dots = (0..width).map(|x| match (lit(pair.first(), x), lit(pair.get(1), x)) {
            (true, true) => '█',
            (true, false) => '▀',
            (false, true) => '▄',
            (false, false) => ' ',
        });
        dots.collect::<String>().trim_end().to_string()
    };
    let lines: Vec<_> = rows.chunks(2).map(line).collect();
    lines.join("\n")
}

pub fn part(part: &Part, values: &[Value]) -> String {
    let sure = if part.certain { "" } else { ", probably" };
    let state = match (part.works, values) {
        (false, _) => "no driver yet".into(),
        (true, []) => "works".into(),
        (true, values) => {
            let values: Vec<_> = values.iter().map(value).collect();
            values.join(", ")
        }
    };
    format!(
        "{} (address 0x{:02X}{sure}): {state}",
        part.name, part.address
    )
}

pub fn health(all: &[Health]) -> String {
    if all.is_empty() {
        return "No part has worked since the device started.".into();
    }
    let lines: Vec<_> = all
        .iter()
        .map(|one| {
            let state = if one.works { "works" } else { "gone" };
            let age = one
                .age
                .map_or(String::new(), |age| format!(", last new value {age} s ago"));
            format!(
                "{} (address 0x{:02X}): {state} for {} s{age}, times it went away: {}",
                one.name, one.address, one.since, one.losses
            )
        })
        .collect();
    lines.join("\n")
}

fn value(value: &Value) -> String {
    let number = f64::from(value.thousandths) / 1000.0;
    format!("{} {number:.1} {}", value.what, value.unit)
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
        Change::Trying(name) if matches!(status.link, Link::Connected { .. }) => format!(
            "\nOnly on trial: \"{name}\". The device goes back soon unless somebody confirms it: \
             wifi confirm trial"
        ),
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

pub fn networks(all: &Networks) -> String {
    let named = |name: &Option<NetworkName>| {
        name.as_deref()
            .map_or("none".into(), |name| format!("\"{name}\""))
    };
    let mut lines = vec![
        format!("First: {}", named(&all.first)),
        format!("Second: {}", named(&all.second)),
        match all.used {
            Some(Used::First) => "In use: the first".into(),
            Some(Used::Second) => "In use: the second".into(),
            Some(Used::Trial) => "In use: another one, on trial".into(),
            None => "In use: none".into(),
        },
    ];
    if let Some(seconds) = all.back_in {
        lines.push(format!("Goes back in {seconds} s unless somebody confirms"));
    }
    if let Some(failed) = &all.last {
        let which = match failed.which {
            Used::First => "the first",
            Used::Second => "the second",
            Used::Trial => "on trial",
        };
        let reason = match failed.trouble {
            Trouble::Problem(problem) => why(problem),
            Trouble::NotConfirmed => "nobody confirmed it in time".into(),
        };
        lines.push(format!(
            "Last failure: \"{}\", {which}: {reason}",
            failed.name
        ));
    }
    lines.join("\n")
}

fn why(problem: NetworkProblem) -> String {
    let text = match problem {
        NetworkProblem::NotFound => "the network was not found (only 2.4 GHz is possible)",
        NetworkProblem::Password => "the password is probably wrong",
        NetworkProblem::NoAddress => "the network assigned no address",
        NetworkProblem::NotSaved => "the device could not save it",
        NetworkProblem::Silent => "the network did not answer in time",
        NetworkProblem::Reason(number) => {
            return format!("the connection failed with reason {number} of the Wi-Fi standard");
        }
        NetworkProblem::Other => "the connection failed",
    };
    text.into()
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
        Refusal::Bus => "This is a bus. The command parts shows what is connected to it.".into(),
        Refusal::NoBus => "The description of this device has no bus.".into(),
        Refusal::NoScreen => "The device has no screen, or it shows nothing yet.".into(),
        Refusal::NotLeading { number } => {
            format!("Another manager leads this device, with the number {number}.")
        }
        Refusal::ManagerList => {
            "This list of managers is not newer, does not fit together, or may not be changed by this PC."
                .into()
        }
        Refusal::NotHere => "This output belongs to another device.".into(),
        Refusal::TooManyPermits => "The device has four permits already.".into(),
        Refusal::TooManyTargets => "The device uses three other devices already.".into(),
        Refusal::NoRule => "This output has no rule.".into(),
        Refusal::NotAnInput => "A rule can only wait for an input.".into(),
        Refusal::Time => crate::rules::times(),
        Refusal::SameValues => "The values for on and off have to differ.".into(),
        Refusal::TooManyRules => format!("The device has {MAX_RULES} rules already."),
        Refusal::NoSuchPart => "No part that works is at this address.".into(),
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
        Refusal::PinInUse => {
            "This pin is in use, or the chip needs it itself. Choose a free one.".into()
        }
        Refusal::CannotMeasure => {
            "This pin cannot measure a voltage. On an ESP32-C3, the pins 0, 1, 3 and 4 can.".into()
        }
        Refusal::Speed => crate::helper::speeds(),
        Refusal::NotConfirmed => {
            "The device is not in its first network. First confirm the one it uses, or wait until \
             it is back."
                .into()
        }
        Refusal::NotInUse => "The device is not in this network now.".into(),
        Refusal::OnlyNetwork => {
            "This is only possible over the network, with --device. The cable does not show that \
             the device can be reached there."
                .into()
        }
        Refusal::NotListening => "The device does not listen. It may have started again.".into(),
        Refusal::Description { index, problem } => {
            let function = sent.and_then(|sent| sent.get(usize::from(*index)));
            let (name, pin) = function.map_or(("?", "pin ?".into()), |function| {
                let pin = match function.kind {
                    Kind::Bus { clock } => format!("pin {} or {clock}", function.pin),
                    _ => format!("pin {}", function.pin),
                };
                (function.name.as_str(), pin)
            });
            let why = match problem {
                Problem::Name => {
                    "a name needs letters or digits, with spaces, - and _ between them".into()
                }
                Problem::NameTwice => "another function has the same name".into(),
                Problem::NoSuchPin => format!("this chip has no {pin}"),
                Problem::PinTwice => format!("something else uses {pin}"),
                Problem::PinNeeded(needed) => format!("{pin} is not free, {}", task(*needed)),
                Problem::SecondBus => "a device has only one bus".into(),
            };
            format!("\"{name}\" is not possible: {why}. Nothing was changed.")
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_part_says_what_it_measures_or_why_not() {
        let mut one = Part {
            address: 0x0E,
            name: "HTS221".try_into().unwrap(),
            certain: true,
            works: true,
        };
        let value = |what: &str, thousandths| Value {
            what: what.try_into().unwrap(),
            unit: "%".try_into().unwrap(),
            thousandths,
        };
        let values = [value("humidity", 48_249), value("change", -1_260)];
        assert_eq!(
            part(&one, &values),
            "HTS221 (address 0x0E): humidity 48.2 %, change -1.3 %"
        );
        assert_eq!(part(&one, &[]), "HTS221 (address 0x0E): works");
        one.certain = false;
        one.works = false;
        assert_eq!(
            part(&one, &[]),
            "HTS221 (address 0x0E, probably): no driver yet"
        );
    }
}
