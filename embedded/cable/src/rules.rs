//! Rules of a device, as people write and read them.

use evolos_device::{By, MAX_NAME, Name, Rule, Rules, Status, Stopped, TIMES, When};

/// Reads what comes after the name of the output. All times are in seconds.
pub fn rule(output: Name, words: &[&str]) -> Result<Rule, String> {
    let (words, longest) = match words {
        [words @ .., "longest", time] => (words, Some(milliseconds(time)?)),
        words => (words, None),
    };
    let when = match words {
        ["repeat", on, off] => When::Repeat {
            on: milliseconds(on)?,
            off: milliseconds(off)?,
        },
        ["pressed", input, time] => When::Pressed {
            input: (*input)
                .try_into()
                .map_err(|_| format!("A name has at most {MAX_NAME} bytes."))?,
            time: milliseconds(time)?,
        },
        ["measured", part, what, on, off] => When::Measured {
            address: address(part)?,
            what: (*what)
                .try_into()
                .map_err(|_| "A value has a name of at most 16 bytes.")?,
            on: thousandths(on)?,
            off: thousandths(off)?,
        },
        _ => {
            return Err("After the output comes one of these:\n\
                 repeat ON OFF\npressed INPUT TIME\nmeasured ADDRESS VALUE ON OFF\n\
                 and then, if you want, longest TIME. All times are in seconds."
                .into());
        }
    };
    Ok(Rule {
        output,
        runs: true,
        when,
        longest,
    })
}

fn thousandths(text: &str) -> Result<i32, String> {
    let number = text.parse::<f64>().ok().map(|number| number * 1000.0);
    let number = number.filter(|number| number.abs() < f64::from(i32::MAX));
    // There is nothing after the point any more.
    number
        .map(|number| number.round() as i32)
        .ok_or_else(|| format!("\"{text}\" is not a number that a device can use."))
}

fn milliseconds(text: &str) -> Result<u32, String> {
    let time = thousandths(text)?;
    u32::try_from(time)
        .ok()
        .filter(|time| TIMES.contains(time))
        .ok_or_else(times)
}

pub fn times() -> String {
    format!(
        "A time has to be between {} seconds and {} hours.",
        f64::from(*TIMES.start()) / 1000.0,
        TIMES.end() / 3_600_000
    )
}

fn address(text: &str) -> Result<u8, String> {
    let number = match text.strip_prefix("0x") {
        Some(digits) => u8::from_str_radix(digits, 16),
        None => text.parse(),
    };
    number.map_err(|_| {
        format!("\"{text}\" is not an address. The command parts shows it, for example 0x5F.")
    })
}

/// One line for each rule.
pub fn rules(rules: &Rules) -> String {
    if rules.is_empty() {
        return "The device has no rules.".into();
    }
    let lines: Vec<_> = rules.iter().map(line).collect();
    lines.join("\n")
}

fn line(rule: &Rule) -> String {
    let when = match &rule.when {
        When::Repeat { on, off } => {
            format!(
                "again and again {} on and {} off",
                seconds(*on),
                seconds(*off)
            )
        }
        When::Pressed { input, time } => {
            format!("on for {} when \"{input}\" goes on", seconds(*time))
        }
        When::Measured {
            address,
            what,
            on,
            off,
        } => {
            let (first, second) = if on > off {
                ("or more", "or less")
            } else {
                ("or less", "or more")
            };
            format!(
                "on at {} {first}, off at {} {second}, {what} of 0x{address:02X}",
                number(*on),
                number(*off)
            )
        }
    };
    let longest = rule.longest.map_or(String::new(), |time| {
        format!(", never longer than {} at a time", seconds(time))
    });
    let waits = if rule.runs { "" } else { " (stopped)" };
    format!("{}: {when}{longest}{waits}", rule.output)
}

fn number(thousandths: i32) -> f64 {
    f64::from(thousandths) / 1000.0
}

fn seconds(milliseconds: u32) -> String {
    format!("{} s", f64::from(milliseconds) / 1000.0)
}

pub fn status(status: &Status) -> String {
    let state = |on| if on { "on" } else { "off" };
    let reported = format!("Reported: {}", state(status.reported));
    let Some(desired) = status.desired else {
        return reported;
    };
    let by = match desired.by {
        By::Start => "the safe state after the start",
        By::Request => "somebody switched it",
        By::Rule => "its rule",
        By::Neighbor => "another device wants it",
    };
    let why = match status.stopped {
        Some(Stopped::Longest) => {
            "\nStopped: it was on or off for its longest time. Switch it back to go on."
        }
        Some(Stopped::NoValue) => "\nStopped: the value for its rule is missing.",
        Some(Stopped::NoAnswer) => "\nThe other device does not answer. This is what it said last.",
        Some(Stopped::Refused) => "\nThe other device does not allow it.",
        None if desired.on != status.reported => {
            "\nThe pin does not follow yet. If it stays like this, something connected may hold it."
        }
        None => "",
    };
    format!("Desired: {} ({by})\n{reported}{why}", state(desired.on))
}

#[cfg(test)]
mod tests {
    use evolos_device::Desired;

    use super::*;

    #[test]
    fn a_rule_is_read_and_said_again() {
        for (words, said) in [
            (
                &["repeat", "1", "0.5"][..],
                "fan: again and again 1 s on and 0.5 s off",
            ),
            (
                &["pressed", "button", "30", "longest", "20"],
                "fan: on for 30 s when \"button\" goes on, never longer than 20 s at a time",
            ),
            (
                &["measured", "0x5F", "temperature", "26", "23.9"],
                "fan: on at 26 or more, off at 23.9 or less, temperature of 0x5F",
            ),
            (
                &["measured", "95", "humidity", "25", "40"],
                "fan: on at 25 or less, off at 40 or more, humidity of 0x5F",
            ),
        ] {
            let rule = rule("fan".try_into().unwrap(), words).unwrap();
            assert_eq!(rules(&[rule].into_iter().collect()), said);
        }
    }

    #[test]
    fn mistakes_in_a_rule_are_explained() {
        for (words, part) in [
            (&["blink"][..], "repeat ON OFF"),
            (&["repeat", "1", "fast"], "\"fast\" is not a number"),
            (&["repeat", "1", "0.01"], "between 0.1 seconds and 24 hours"),
            (&["repeat", "1", "-1"], "between"),
            (&["repeat", "1", "NaN"], "is not a number"),
            (&["measured", "sensor", "light", "1", "2"], "not an address"),
        ] {
            let error = rule("fan".try_into().unwrap(), words).unwrap_err();
            assert!(error.contains(part), "{error}");
        }
    }

    #[test]
    fn a_difference_is_explained() {
        let mut both = Status {
            desired: Some(Desired {
                on: true,
                by: By::Rule,
            }),
            reported: true,
            stopped: None,
        };
        assert_eq!(status(&both), "Desired: on (its rule)\nReported: on");
        both.reported = false;
        assert!(status(&both).ends_with("something connected may hold it."));
        both.stopped = Some(Stopped::NoValue);
        assert!(status(&both).ends_with("the value for its rule is missing."));
        both.desired = None;
        both.stopped = None;
        assert_eq!(status(&both), "Reported: off");
    }
}
