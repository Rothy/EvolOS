//! What the helper measures and hears, in words for people.

use evolos_device::{MEASURING_PIN, SPEEDS, Voltage};

/// Less than this is the ground or noise, in millivolts.
const NOTHING: u32 = 100;

/// The voltage at the contact, not at the pin.
pub fn voltage(measured: Voltage) -> String {
    let there = measured.at_contact();
    let volts = |millivolts: u32| format!("{:.1} V", f64::from(millivolts) / 1000.0);
    if there.is_more {
        return format!("{} or more. Take the wire off.", volts(there.high));
    }
    if there.high < NOTHING {
        return "0.0 V. This is the ground, or a contact without a voltage.".into();
    }
    // A tenth is within what the resistors and the chip are off.
    if there.high - there.low > NOTHING.max(there.high / 10) {
        return format!(
            "Between {} and {}, on average {}. It changes, so somebody may be talking there.",
            volts(there.low),
            volts(there.high),
            volts(there.mean)
        );
    }
    volts(there.mean)
}

/// The pin from the command line, or the usual one.
pub fn measuring_pin(words: &[&str]) -> Result<u8, String> {
    match words {
        [] => Ok(MEASURING_PIN),
        [pin] => pin
            .parse()
            .map_err(|_| "A pin is a whole number.".to_string()),
        _ => Err("Only one pin can measure at a time.".into()),
    }
}

/// `None` lets the device find it out.
pub fn speed(words: &[&str]) -> Result<Option<u32>, String> {
    match words {
        [] => Ok(None),
        [text] => match text.parse() {
            Ok(speed) if SPEEDS.contains(&speed) => Ok(Some(speed)),
            _ => Err(speeds()),
        },
        _ => Err("A serial port has only one speed.".into()),
    }
}

pub fn speeds() -> String {
    let all = SPEEDS.map(|speed| speed.to_string()).join(", ");
    format!("The speed has to be one of these: {all}.")
}

/// Text from an unknown device. It must not control the terminal, so only
/// letters, tabs and new lines are left.
pub fn heard(text: &[u8]) -> String {
    let shown = text.iter().filter_map(|&byte| match byte {
        b'\n' | b'\t' | b' '..=b'~' => Some(char::from(byte)),
        b'\r' => None,
        _ => Some('·'),
    });
    shown.collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn said(low: u16, mean: u16, high: u16) -> String {
        voltage(Voltage { low, mean, high })
    }

    #[test]
    fn a_voltage_is_the_one_at_the_contact() {
        assert_eq!(said(590, 595, 600), "3.3 V");
        assert!(said(0, 3, 9).starts_with("0.0 V. This is the ground"));
        assert!(said(20, 400, 600).starts_with("Between 0.1 V and 3.3 V, on average 2.2 V."));
        assert_eq!(said(2500, 2500, 2500), "13.9 V or more. Take the wire off.");
    }

    #[test]
    fn the_words_choose_pin_and_speed() {
        assert_eq!(measuring_pin(&[]), Ok(MEASURING_PIN));
        assert_eq!(measuring_pin(&["1"]), Ok(1));
        assert!(measuring_pin(&["one"]).is_err() && measuring_pin(&["1", "2"]).is_err());
        assert_eq!(speed(&[]), Ok(None));
        assert_eq!(speed(&["115200"]), Ok(Some(115_200)));
        assert_eq!(speed(&["115201"]), Err(speeds()));
    }

    #[test]
    fn a_device_cannot_control_the_terminal() {
        assert_eq!(heard(b"U-Boot\r\n\tok\x1b[2J\xff"), "U-Boot\n\tok·[2J·");
    }
}
