//! Which cards there are, and which program each of them needs.

const WITHOUT_LETTER: &str = "IWM7265.FW";
const WITH_LETTER: &str = "IWM7265D.FW";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Settings {
    file: &'static str,
    /// The clock has to run all the time, or the card wakes up too late.
    pub needs_clock: bool,
    /// The channels are in a section of their own.
    pub has_channel_section: bool,
}

pub fn settings(device: u16) -> Option<Settings> {
    let (file, needs_clock, has_channel_section) = match device {
        0x08b1 | 0x08b2 => ("IWM7260.FW", true, false),
        0x08b3 | 0x08b4 => ("IWM3160.FW", true, false),
        0x095a | 0x095b => (WITHOUT_LETTER, false, false),
        0x3165 | 0x3166 => (WITH_LETTER, false, false),
        0x24fb => ("IWM3168.FW", false, true),
        _ => return None,
    };
    Some(Settings {
        file,
        needs_clock,
        has_channel_section,
    })
}

impl Settings {
    /// The 7265 and the 7265D look the same from the outside.
    pub fn file(&self, revision: u32) -> &'static str {
        const REVISION_OF_7265D: u32 = 0x210;
        match self.file == WITHOUT_LETTER && revision & 0xfff0 == REVISION_OF_7265D {
            true => WITH_LETTER,
            false => self.file,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn each_card_has_its_program() {
        let file = |device, revision| settings(device).unwrap().file(revision);
        assert_eq!(file(0x3166, 0x210), "IWM7265D.FW");
        assert_eq!(file(0x095a, 0x200), "IWM7265.FW");
        assert_eq!(file(0x095a, 0x214), "IWM7265D.FW");
        assert_eq!(file(0x08b1, 0x140), "IWM7260.FW");
        assert_eq!(settings(0x2723), None);
    }

    #[test]
    fn the_description_of_the_driver_lists_the_same_cards() {
        let text = include_str!("../driver.toml");
        let listed = |device: &u16| text.contains(&format!("device = \"{device:04x}\""));
        let known: Vec<u16> = (0..=u16::MAX)
            .filter(|it| settings(*it).is_some())
            .collect();
        assert!(known.iter().all(listed));
        assert_eq!(text.matches("[[match]]").count(), known.len());
        for device in known {
            for revision in [0x200, 0x210] {
                assert!(text.contains(settings(device).unwrap().file(revision)));
            }
        }
    }
}
