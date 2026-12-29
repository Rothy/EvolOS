//! Which cards there are, and the program each of them needs.

/// What the number of a card on the bus says about it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Settings {
    /// AX210 and later. They start in another way, and some parts moved.
    pub is_new: bool,
    /// The larger part of the card is inside the chipset of the PC.
    pub is_inside: bool,
    /// How long the card waits before it lets the PC sleep, in its own code.
    pub delay: u32,
    /// Microseconds until the clock of the chipset is stable.
    pub clock: u32,
    pub is_clock_slow: bool,
    /// The program keeps a part of itself in the memory of the PC.
    pub swaps: bool,
}

const CARD: Settings = Settings {
    is_new: false,
    is_inside: false,
    delay: 0,
    clock: 0,
    is_clock_slow: false,
    swaps: false,
};

const NEW: Settings = Settings {
    is_new: true,
    ..CARD
};

const fn inside(delay: u32, clock: u32) -> Settings {
    Settings {
        is_inside: true,
        delay,
        clock,
        is_clock_slow: clock == 12000,
        ..CARD
    }
}

pub fn settings(device: u16) -> Option<Settings> {
    Some(match device {
        0x2723 => CARD,
        0x02F0 | 0x06F0 | 0xA0F0 => inside(1, 500),
        0x34F0 | 0x3DF0 | 0x4DF0 => inside(3, 1820),
        0x43F0 => inside(2, 12000),
        0x2725 | 0x2726 | 0x51F0 | 0x54F0 | 0x7AF0 | 0x7F70 => NEW,
        0x51F1 | 0x7A70 => Settings {
            is_new: true,
            swaps: true,
            ..inside(2, 12000)
        },
        _ => return None,
    })
}

/// Files for the card, as they are called on the stick.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Program {
    pub file: &'static str,
    /// Settings of the radio that belong to the program.
    pub extra: Option<&'static str>,
    /// The card has one path to the radio and two antennas for it.
    pub picks_antenna: bool,
}

/// What the card says about itself.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Chip {
    pub kind: u16,
    pub radio: u16,
    step: u8,
    has_two_radios: bool,
}

const QU: u16 = 0x33;
const QUZ: u16 = 0x35;
const SO: u16 = 0x37;
const SOF: u16 = 0x43;
const RADIO_ONE_PATH: u16 = 0x10c;
const RADIO_WIFI_6: u16 = 0x10a;
const RADIO_WIFI_6E: u16 = 0x10d;

impl Chip {
    pub fn new(revision: u32, radio: u32) -> Chip {
        Chip {
            kind: (revision >> 4 & 0xfff) as u16,
            radio: (radio >> 12 & 0xffff) as u16,
            step: (revision & 3) as u8,
            has_two_radios: radio >> 28 & 1 == 1,
        }
    }

    pub fn program(self, device: u16) -> Result<Program, &'static str> {
        let is_known = match device {
            0x2723 | 0x2725 => true,
            0x02F0 | 0x06F0 => self.kind == QUZ,
            0x2726 | 0x51F0 | 0x51F1 | 0x54F0 | 0x7AF0 | 0x7A70 | 0x7F70 => {
                matches!(self.kind, SO | SOF)
            }
            _ => matches!(self.kind, QU | QUZ),
        };
        let has_one_path = self.radio == RADIO_ONE_PATH;
        let is_wifi_6 = has_one_path || self.radio == RADIO_WIFI_6;
        let (file, extra) = match (device, self.kind) {
            _ if !is_known || self.has_two_radios => {
                return Err("is of a kind that EvolOS does not know yet");
            }
            (0x2723, _) => ("IWXCC.FW", None),
            (0x2725, _) => ("IWXTY.FW", Some("IWXTYP.FW")),
            (_, SO | SOF) if self.radio == RADIO_WIFI_6E => ("IWXSO.FW", Some("IWXSOP.FW")),
            _ if !is_wifi_6 => return Err("has a radio that EvolOS does not know yet"),
            (_, SO | SOF) => ("IWXSOHR.FW", None),
            (_, QUZ) => ("IWXQUZ.FW", None),
            (_, _) if self.step == 2 => ("IWXQUC.FW", None),
            (_, _) => ("IWXQUB.FW", None),
        };
        Ok(Program {
            file,
            extra,
            picks_antenna: has_one_path && self.kind == QU,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn file(device: u16, revision: u32, radio: u32) -> Result<&'static str, &'static str> {
        Chip::new(revision, radio)
            .program(device)
            .map(|program| program.file)
    }

    #[test]
    fn every_number_in_the_manifest_has_settings() {
        let ids: Vec<u16> = include_str!("../driver.toml")
            .lines()
            .filter_map(|line| line.strip_prefix("device = \"")?.strip_suffix('"'))
            .map(|id| u16::from_str_radix(id, 16).unwrap())
            .collect();
        assert!(ids.iter().all(|id| settings(*id).is_some()));
        let known = (0..=u16::MAX).filter(|id| settings(*id).is_some());
        assert_eq!(known.count(), ids.len());
    }

    #[test]
    fn each_card_gets_its_program() {
        assert_eq!(file(0x2723, 0x340, 0x0010_a100), Ok("IWXCC.FW"));
        assert_eq!(file(0x2725, 0x420, 0x0010_d000), Ok("IWXTY.FW"));
        assert_eq!(file(0x51F0, 0x370, 0x0010_d000), Ok("IWXSO.FW"));
        assert_eq!(file(0x7AF0, 0x430, 0x0010_a000), Ok("IWXSOHR.FW"));
        assert_eq!(file(0x06F0, 0x351, 0x0010_a100), Ok("IWXQUZ.FW"));
        assert_eq!(file(0xA0F0, 0x332, 0x0010_a100), Ok("IWXQUC.FW"));
        assert_eq!(file(0x34F0, 0x331, 0x0010_a100), Ok("IWXQUB.FW"));
    }

    #[test]
    fn unknown_kinds_are_refused() {
        // The radio of Wi-Fi 5, two radios, and a chip of a later series.
        assert!(file(0xA0F0, 0x332, 0x0010_5110).is_err());
        assert!(file(0x51F0, 0x370, 0x1010_d000).is_err());
        assert!(file(0x51F0, 0x440, 0x0010_d000).is_err());
        assert!(file(0x06F0, 0x331, 0x0010_a100).is_err());
    }

    #[test]
    fn one_path_with_two_antennas_is_told_apart() {
        let picks = |device, revision, radio| {
            let program = Chip::new(revision, radio).program(device).unwrap();
            program.picks_antenna
        };
        assert!(picks(0xA0F0, 0x332, 0x0010_c000));
        assert!(!picks(0xA0F0, 0x332, 0x0010_a000));
        assert!(!picks(0x06F0, 0x351, 0x0010_c000));
    }

    #[test]
    fn every_file_is_asked_for_in_the_manifest() {
        let manifest = include_str!("../driver.toml");
        let programs = [
            (0x2723, 0x340, 0x10_a000),
            (0x2725, 0x420, 0x10_d000),
            (0x51F0, 0x370, 0x10_d000),
            (0x51F0, 0x370, 0x10_a000),
            (0x06F0, 0x351, 0x10_a000),
            (0xA0F0, 0x332, 0x10_a000),
            (0xA0F0, 0x331, 0x10_a000),
        ];
        let mut files = Vec::new();
        for (device, revision, radio) in programs {
            let program = Chip::new(revision, radio).program(device).unwrap();
            files.push(program.file);
            files.extend(program.extra);
        }
        assert_eq!(files.len(), manifest.matches(".FW\"").count());
        assert!(files.iter().all(|file| manifest.contains(file)));
    }
}
