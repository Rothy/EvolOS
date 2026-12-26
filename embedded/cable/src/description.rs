//! A description as a file that people write.

use evolos_device::{Function, Functions, Kind, MAX_FUNCTIONS, MAX_NAME, Pull};
use serde::Deserialize;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct File {
    #[serde(default)]
    output: Vec<Output>,
    #[serde(default)]
    input: Vec<Input>,
    #[serde(default)]
    bus: Vec<Bus>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Output {
    name: String,
    pin: u8,
    #[serde(default)]
    active_low: bool,
    /// Has to be written down, because only a person knows what is safe.
    safe: State,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Input {
    name: String,
    pin: u8,
    #[serde(default)]
    active_low: bool,
    #[serde(default)]
    pull: Resistor,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Bus {
    name: String,
    data: u8,
    clock: u8,
}

#[derive(Deserialize, PartialEq)]
#[serde(rename_all = "lowercase")]
enum State {
    On,
    Off,
}

#[derive(Default, Deserialize)]
#[serde(rename_all = "lowercase")]
enum Resistor {
    #[default]
    None,
    Up,
    Down,
}

pub fn description(text: &str) -> Result<Functions, String> {
    let file: File = toml::from_str(text).map_err(|error| error.to_string())?;
    let outputs = file.output.into_iter().map(|output| {
        let safe = output.safe == State::On;
        (
            output.name,
            output.pin,
            Kind::Output {
                active_low: output.active_low,
                safe,
            },
        )
    });
    let inputs = file.input.into_iter().map(|input| {
        let pull = match input.pull {
            Resistor::None => Pull::None,
            Resistor::Up => Pull::Up,
            Resistor::Down => Pull::Down,
        };
        (
            input.name,
            input.pin,
            Kind::Input {
                active_low: input.active_low,
                pull,
            },
        )
    });
    let buses = file.bus.into_iter().map(|bus| {
        let clock = bus.clock;
        (bus.name, bus.data, Kind::Bus { clock })
    });
    let mut functions = Functions::new();
    for (name, pin, kind) in outputs.chain(inputs).chain(buses) {
        let short = name
            .as_str()
            .try_into()
            .map_err(|_| format!("The name \"{name}\" is longer than {MAX_NAME} bytes."))?;
        functions
            .push(Function {
                name: short,
                pin,
                kind,
            })
            .map_err(|_| format!("A device has at most {MAX_FUNCTIONS} functions."))?;
    }
    Ok(functions)
}

/// One line for each function.
pub fn listed(functions: &Functions) -> String {
    if functions.is_empty() {
        return "Nothing is described yet.".into();
    }
    let lines: Vec<_> = functions
        .iter()
        .map(|function| {
            let (what, active_low) = match function.kind {
                Kind::Output {
                    active_low,
                    safe: true,
                } => ("output, on after a start", active_low),
                Kind::Output { active_low, .. } => ("output, off after a start", active_low),
                Kind::Input {
                    active_low,
                    pull: Pull::None,
                } => ("input", active_low),
                Kind::Input {
                    active_low,
                    pull: Pull::Up,
                } => ("input, pulled up", active_low),
                Kind::Input { active_low, .. } => ("input, pulled down", active_low),
                Kind::Bus { clock } => {
                    let (name, data) = (&function.name, function.pin);
                    return format!("{name}: bus with data on pin {data} and clock on pin {clock}");
                }
            };
            let active = if active_low { ", on when low" } else { "" };
            format!("{}: pin {}, {what}{active}", function.name, function.pin)
        })
        .collect();
    lines.join("\n")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn examples_can_be_used() {
        for text in [
            include_str!("../boards/super-mini.toml"),
            include_str!("../boards/super-mini-other.toml"),
            include_str!("../boards/esp32-azure-iot-kit.toml"),
        ] {
            assert!(!description(text).unwrap().is_empty());
        }
    }

    #[test]
    fn a_file_becomes_functions() {
        let functions = description(
            "[[output]]\nname = \"light\"\npin = 8\nactive_low = true\nsafe = \"off\"\n\
             [[input]]\nname = \"button\"\npin = 9\npull = \"up\"\n\
             [[bus]]\nname = \"parts\"\ndata = 5\nclock = 6",
        )
        .unwrap();
        assert_eq!(
            functions[0].kind,
            Kind::Output {
                active_low: true,
                safe: false
            }
        );
        assert_eq!(
            functions[1].kind,
            Kind::Input {
                active_low: false,
                pull: Pull::Up
            }
        );
        assert_eq!(
            listed(&functions),
            "light: pin 8, output, off after a start, on when low\nbutton: pin 9, input, pulled up\n\
             parts: bus with data on pin 5 and clock on pin 6"
        );
    }

    #[test]
    fn mistakes_are_explained() {
        for (text, part) in [
            ("[[output]]\nname = \"light\"\npin = 8", "safe"),
            (
                "[[output]]\nname = \"light\"\npin = 8\nsafe = \"off\"\ncolor = 1",
                "color",
            ),
            (
                "[[input]]\nname = \"a name that is much too long\"\npin = 8",
                "longer than 24",
            ),
        ] {
            let error = description(text).unwrap_err();
            assert!(error.contains(part), "{error}");
        }
        let many: String = (0..17)
            .map(|pin| format!("[[input]]\nname = \"n{pin}\"\npin = {pin}\n"))
            .collect();
        assert!(description(&many).unwrap_err().contains("at most 16"));
    }
}
