//! The chips of Espressif, and where each keeps what we want to know.

/// The part of a chip that talks to its memory.
#[derive(Debug, PartialEq, Eq)]
pub(crate) struct Spi {
    pub base: u32,
    /// Distance of the register for own commands. Four others follow it.
    pub user: u32,
    /// Distance of the first register with data.
    pub data: u32,
}

#[derive(Debug, PartialEq, Eq)]
pub struct Chip {
    pub name: &'static str,
    /// Whether EvolOS Embedded runs on it.
    pub is_supported: bool,
    /// What the chip and each firmware for it call it.
    pub(crate) number: u32,
    /// What older chips have at [`MAGIC`] instead of telling their number.
    pub(crate) magic: Option<u32>,
    /// Where its address in the network is.
    pub(crate) address: Option<u32>,
    pub(crate) spi: Option<Spi>,
}

pub(crate) const MAGIC: u32 = 0x4000_1000;

const fn spi(base: u32) -> Option<Spi> {
    Some(Spi {
        base,
        user: 0x18,
        data: 0x58,
    })
}

const fn new(name: &'static str, number: u32, address: Option<u32>, spi: Option<Spi>) -> Chip {
    Chip {
        name,
        is_supported: false,
        number,
        magic: None,
        address,
        spi,
    }
}

pub(crate) const ESP32: Chip = Chip {
    is_supported: true,
    magic: Some(0x00F0_1D83),
    ..new(
        "ESP32",
        0,
        Some(0x3FF5_A004),
        Some(Spi {
            base: 0x3FF4_2000,
            user: 0x1C,
            data: 0x80,
        }),
    )
};

pub(crate) static CHIPS: [Chip; 11] = [
    ESP32,
    Chip {
        magic: Some(0x0000_07C6),
        ..new("ESP32-S2", 2, Some(0x3F41_A044), spi(0x3F40_2000))
    },
    Chip {
        is_supported: true,
        ..new("ESP32-C3", 5, Some(0x6000_8844), spi(0x6000_2000))
    },
    new("ESP32-S3", 9, Some(0x6000_7044), spi(0x6000_2000)),
    new("ESP32-C2", 12, Some(0x6000_8840), spi(0x6000_2000)),
    new("ESP32-C6", 13, Some(0x600B_0844), spi(0x6000_3000)),
    new("ESP32-H2", 16, Some(0x600B_0844), spi(0x6000_3000)),
    new("ESP32-P4", 18, Some(0x5012_D044), spi(0x5008_D000)),
    new("ESP32-C61", 20, Some(0x600B_4844), spi(0x6000_3000)),
    new("ESP32-C5", 23, Some(0x600B_4844), spi(0x6000_3000)),
    // It has no number, and another way to its memory.
    Chip {
        magic: Some(0xFFF0_C101),
        ..new("ESP8266", u32::MAX, None, None)
    },
];
