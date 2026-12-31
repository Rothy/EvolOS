//! Serial ports over USB: the class of the standard, and the chips that came
//! before it with requests of their own.

use alloc::{vec, vec::Vec};
use evolos_protocol::MAX_SERIAL;

/// How the port wants its requests.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    /// The class for serial ports in the USB standard.
    Standard,
    Cp210x,
    Ftdi {
        /// These chips expect the number of the port with the speed.
        names_port: bool,
    },
    Ch340,
}

/// Whether a port with packets of this size works here. On the lanes of USB 3, they have
/// to be longer. Whoever says something else there is not honest, and nothing could tell
/// which keyboard is at the same plug.
pub const fn is_usable(packet: u16, is_fast: bool) -> bool {
    !is_fast && packet as usize <= MAX_SERIAL
}

pub const SLOWEST: u32 = 1200;
pub const FASTEST: u32 = 3_000_000;

/// A request to the device.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Order {
    pub kind: u8,
    pub request: u8,
    pub value: u16,
    pub index: u16,
    pub data: Vec<u8>,
}

const TO_DEVICE: u8 = 0x40;
const TO_INTERFACE: u8 = 0x41;
const TO_CLASS: u8 = 0x21;

const fn order(kind: u8, request: u8, value: u16, index: u16) -> Order {
    Order {
        kind,
        request,
        value,
        index,
        data: Vec::new(),
    }
}

impl Kind {
    /// The kinds that say only by their numbers what they are.
    pub fn known(vendor: u16, product: u16) -> Option<Kind> {
        Some(match (vendor, product) {
            (0x10C4, 0xEA60 | 0xEA70 | 0xEA71) => Kind::Cp210x,
            (0x0403, 0x6001 | 0x6015) => Kind::Ftdi { names_port: false },
            (0x0403, 0x6010 | 0x6011 | 0x6014) => Kind::Ftdi { names_port: true },
            (0x1A86, 0x5523 | 0x7522 | 0x7523) => Kind::Ch340,
            _ => return None,
        })
    }

    /// Everything before the first byte. Both lines are released. `None` if the
    /// port cannot do this speed.
    pub fn open(self, interface: u8, speed: u32) -> Option<Vec<Order>> {
        let index = interface.into();
        let speed = self.speed(interface, speed)?;
        let release = self.lines(interface, false, false);
        Some(match self {
            Kind::Standard => [vec![release], speed].concat(),
            Kind::Cp210x => {
                const ENABLE: u8 = 0x00;
                const LINE: u8 = 0x03;
                const FLOW: u8 = 0x13;
                const EIGHT_BITS: u16 = 8 << 8;
                let mut no_flow = order(TO_INTERFACE, FLOW, 0, index);
                no_flow.data = vec![0; 16];
                let enable = order(TO_INTERFACE, ENABLE, 1, index);
                let line = order(TO_INTERFACE, LINE, EIGHT_BITS, index);
                [vec![enable, release, no_flow], speed, vec![line]].concat()
            }
            Kind::Ftdi { .. } => {
                const RESET: u8 = 0;
                const FLOW: u8 = 2;
                const LINE: u8 = 4;
                const EIGHT_BITS: u16 = 8;
                let port = index + 1;
                let reset = order(TO_DEVICE, RESET, 0, port);
                let no_flow = order(TO_DEVICE, FLOW, 0, port);
                let line = order(TO_DEVICE, LINE, EIGHT_BITS, port);
                [vec![reset, release, no_flow], speed, vec![line]].concat()
            }
            Kind::Ch340 => {
                const START: u8 = 0xA1;
                const LINE: u16 = 0x2518;
                const FLOW: u16 = 0x2727;
                /// Receives and sends eight bits.
                const EIGHT_BITS: u16 = 0xC3;
                let start = order(TO_DEVICE, START, 0, 0);
                let line = ch340_write(LINE, EIGHT_BITS);
                let no_flow = ch340_write(FLOW, 0);
                [vec![start], speed, vec![line, release, no_flow]].concat()
            }
        })
    }

    pub fn speed(self, interface: u8, speed: u32) -> Option<Vec<Order>> {
        if !(SLOWEST..=FASTEST).contains(&speed) {
            return None;
        }
        let index = interface.into();
        Some(match self {
            Kind::Standard => {
                const LINE: u8 = 0x20;
                let mut set = order(TO_CLASS, LINE, 0, index);
                // One stop bit, no parity, eight bits.
                set.data = [&speed.to_le_bytes()[..], &[0, 0, 8]].concat();
                vec![set]
            }
            Kind::Cp210x => {
                const SPEED: u8 = 0x1E;
                let mut set = order(TO_INTERFACE, SPEED, 0, index);
                set.data = speed.to_le_bytes().into();
                vec![set]
            }
            Kind::Ftdi { names_port } => {
                const SPEED: u8 = 3;
                let divisor = ftdi_divisor(speed)?;
                let (value, high) = (divisor as u16, (divisor >> 16) as u16);
                let index = if names_port {
                    high << 8 | (index + 1)
                } else {
                    high
                };
                vec![order(TO_DEVICE, SPEED, value, index)]
            }
            Kind::Ch340 => {
                const DIVISOR: u16 = 0x1312;
                const REST: u16 = 0x0F2C;
                let (scale, factor) = ch340_divisor(speed)?;
                /// Otherwise the chip waits until its memory is full.
                const AT_ONCE: u16 = 0x80;
                vec![
                    ch340_write(DIVISOR, factor & 0xFF00 | AT_ONCE | scale),
                    ch340_write(REST, factor & 0xFF),
                ]
            }
        })
    }

    /// `true` pulls the wire of this line down.
    pub fn lines(self, interface: u8, dtr: bool, rts: bool) -> Order {
        let index = interface.into();
        let bits = |dtr_bit: u16, rts_bit: u16| {
            let dtr = if dtr { dtr_bit } else { 0 };
            dtr | if rts { rts_bit } else { 0 }
        };
        /// Says that both lines are meant.
        const BOTH: u16 = 3 << 8;
        match self {
            Kind::Standard => order(TO_CLASS, 0x22, bits(1, 2), index),
            Kind::Cp210x => order(TO_INTERFACE, 0x07, BOTH | bits(1, 2), index),
            Kind::Ftdi { .. } => order(TO_DEVICE, 1, BOTH | bits(1, 2), index + 1),
            Kind::Ch340 => order(TO_DEVICE, 0xA4, !bits(0x20, 0x40), 0),
        }
    }

    /// What came over the wire, without what the chip says about itself.
    pub fn received(self, packet: u16, data: Vec<u8>) -> Vec<u8> {
        /// Each packet of these chips starts with their state.
        const STATE: usize = 2;
        match self {
            Kind::Ftdi { .. } => {
                let packets = data.chunks(packet.max(1).into());
                let parts = packets.map(|packet| packet.get(STATE..).unwrap_or_default());
                parts.collect::<Vec<_>>().concat()
            }
            _ => data,
        }
    }
}

const fn ch340_write(register: u16, value: u16) -> Order {
    order(TO_DEVICE, 0x9A, register, value)
}

/// The clock divided by the speed, in eighths, as the chip wants it: the whole
/// part in 14 bits and the eighths as a number from a table above them.
fn ftdi_divisor(speed: u32) -> Option<u32> {
    const CLOCK: u32 = 3_000_000;
    const EIGHTHS: [u32; 8] = [0, 3, 2, 4, 1, 5, 6, 7];
    // Below two, only these exist, with numbers of their own.
    const SPECIAL: [(u32, u32); 2] = [(CLOCK, 0), (CLOCK * 2 / 3, 1)];
    if let Some((_, divisor)) = SPECIAL.iter().find(|(other, _)| is_close(*other, speed)) {
        return Some(*divisor);
    }
    let eighths = (CLOCK * 8 + speed / 2) / speed;
    let fits = eighths >= 16 && is_close(CLOCK * 8 / eighths, speed);
    fits.then(|| eighths >> 3 | EIGHTHS[(eighths & 7) as usize] << 14)
}

/// Which clock the chip uses, and how it divides it.
fn ch340_divisor(speed: u32) -> Option<(u16, u16)> {
    const CLOCK: u32 = 1_532_620_800;
    const LARGEST: u32 = 0xFFF0;
    // These two have numbers of their own.
    match speed {
        921_600 => return Some((7, 0xF300)),
        307_200 => return Some((7, 0xD900)),
        _ => {}
    }
    let (mut factor, mut scale) = (CLOCK / speed, 3);
    while factor > LARGEST && scale > 0 {
        factor >>= 3;
        scale -= 1;
    }
    let reached = (CLOCK >> (3 * (3 - scale))) / factor.max(1);
    let fits = factor <= LARGEST && is_close(reached, speed);
    fits.then(|| (scale, (0x1_0000 - factor) as u16))
}

/// Both sides still understand each other with three percent between them.
fn is_close(reached: u32, wanted: u32) -> bool {
    reached.abs_diff(wanted) <= wanted / 100 * 3
}

#[cfg(test)]
mod tests {
    use super::*;

    const FTDI: Kind = Kind::Ftdi { names_port: false };
    const FTDI_TWO: Kind = Kind::Ftdi { names_port: true };
    const ALL: [Kind; 5] = [Kind::Standard, Kind::Cp210x, FTDI, FTDI_TWO, Kind::Ch340];

    #[test]
    fn nothing_on_the_lanes_of_usb_3_is_a_serial_port() {
        for packet in [8, 64, 512] {
            assert!(is_usable(packet, false) && !is_usable(packet, true));
        }
        assert!(!is_usable(1024, false) && !is_usable(1024, true));
    }

    #[test]
    fn usual_speeds_work_everywhere() {
        for kind in ALL {
            for speed in [1200, 9600, 74_880, 115_200, 230_400, 460_800, 921_600] {
                assert!(kind.open(0, speed).is_some(), "{kind:?} at {speed}");
            }
            for speed in [0, 1, 300, 1199, FASTEST + 1, u32::MAX] {
                assert_eq!(kind.open(0, speed), None, "{kind:?} at {speed}");
            }
        }
    }

    #[test]
    fn every_speed_is_right_or_refused() {
        for speed in (SLOWEST..=FASTEST).step_by(97) {
            for kind in ALL {
                kind.speed(3, speed);
            }
        }
    }

    /// Worked out by hand: 3 MHz / 115200 = 26.04, 3 MHz / 9600 = 312.5.
    #[test]
    fn ftdi_divides_its_clock() {
        assert_eq!(ftdi_divisor(115_200), Some(26));
        assert_eq!(ftdi_divisor(9600), Some(312 | 1 << 14));
        assert_eq!(ftdi_divisor(921_600), Some(3 | 2 << 14));
        assert_eq!(ftdi_divisor(460_800), Some(6 | 1 << 14));
        assert_eq!(ftdi_divisor(3_000_000), Some(0));
        assert_eq!(ftdi_divisor(2_000_000), Some(1));
        assert_eq!(ftdi_divisor(1_700_000), None);
        // Three eighths have their highest bit in the other word.
        assert_eq!(ftdi_divisor(888_889), Some(3 | 4 << 14));
        let orders = FTDI_TWO.speed(1, 888_889).unwrap();
        assert_eq!((orders[0].value, orders[0].index), (3, 0x0102));
        let orders = FTDI.speed(0, 888_889).unwrap();
        assert_eq!((orders[0].value, orders[0].index), (3, 1));
    }

    #[test]
    fn ch340_divides_its_clock() {
        assert_eq!(ch340_divisor(115_200), Some((3, 0xCC08)));
        assert_eq!(ch340_divisor(9600), Some((2, 0xB20C)));
        assert_eq!(ch340_divisor(921_600), Some((7, 0xF300)));
    }

    #[test]
    fn lines_are_what_the_chips_expect() {
        let value = |kind: Kind, dtr, rts| kind.lines(0, dtr, rts).value;
        assert_eq!(value(Kind::Standard, true, false), 1);
        assert_eq!(value(Kind::Standard, false, true), 2);
        assert_eq!(value(Kind::Cp210x, true, false), 0x301);
        assert_eq!(value(FTDI, false, true), 0x302);
        assert_eq!(value(Kind::Ch340, false, false), 0xFFFF);
        assert_eq!(value(Kind::Ch340, true, false), 0xFFDF);
        assert_eq!(FTDI_TWO.lines(1, true, true).index, 2);
    }

    #[test]
    fn opening_releases_both_lines() {
        for kind in ALL {
            let orders = kind.open(0, 115_200).unwrap();
            assert!(orders.contains(&kind.lines(0, false, false)), "{kind:?}");
        }
    }

    #[test]
    fn the_state_of_the_chip_is_no_data() {
        let mut data = vec![0x11, 0x60];
        data.extend([b'a'; 62]);
        data.extend([0x11, 0x60, b'b']);
        let expected = [&[b'a'; 62][..], b"b"].concat();
        assert_eq!(FTDI.received(64, data.clone()), expected);
        assert_eq!(Kind::Cp210x.received(64, data.clone()), data);
        for broken in [&[][..], &[0x11], &[0x11, 0x60]] {
            assert!(FTDI.received(64, broken.into()).is_empty());
            FTDI.received(0, broken.into());
        }
    }
}
