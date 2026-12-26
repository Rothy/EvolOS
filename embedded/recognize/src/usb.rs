//! What the USB numbers alone say. For that, nobody has to open the port.

/// Who gives the port its numbers.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Adapter {
    /// The USB connection inside a chip of Espressif.
    Espressif,
    /// A chip that makes a serial port out of USB. Anything can be behind it.
    Bridge(&'static str),
    /// Something that EvolOS Embedded does not run on.
    Other(&'static str),
}

/// `None` if it is not known. The name is what the device calls itself over
/// USB, or empty. Some boards say only there what is behind their USB chip.
pub fn adapter(vendor: u16, product: u16, name: &str) -> Option<Adapter> {
    use Adapter::{Bridge, Espressif, Other};
    if name.contains("MT3620") {
        return Some(Other("Azure Sphere, which takes only signed software"));
    }
    Some(match (vendor, product) {
        (0x303A, 0x1001) => Espressif,
        (0x10C4, 0xEA60 | 0xEA70 | 0xEA71) => Bridge("CP210x"),
        (0x0403, 0x6001 | 0x6010 | 0x6011 | 0x6014 | 0x6015) => Bridge("FTDI"),
        (0x1A86, 0x5523 | 0x7522 | 0x7523) => Bridge("CH340"),
        (0x067B, 0x2303 | 0x23A3) => Bridge("PL2303"),
        (0x2341, 0x0010 | 0x0042) => Other("Arduino Mega"),
        (0x2341, 0x0043) => Other("Arduino Uno"),
        (0x2341, 0x8036) => Other("Arduino Leonardo"),
        (0x16C0, 0x0478 | 0x0483) => Other("Teensy"),
        (0x0483, 0x374B) => Other("ST-LINK"),
        (0x0483, 0x5740 | 0xDF11) => Other("STM32"),
        _ => return None,
    })
}
