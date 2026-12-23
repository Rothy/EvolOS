//! Translates the bytes of PS/2 keyboards and mice.
#![cfg_attr(not(test), no_std)]

extern crate alloc;

use alloc::vec::Vec;
use evolos_protocol::InputEvent;

/// USB key numbers for the codes 0x00 to 0x58. 0 stands for no key.
const KEYS: [u8; 0x59] = [
    0x00, 0x29, 0x1E, 0x1F, 0x20, 0x21, 0x22, 0x23, 0x24, 0x25, 0x26, 0x27, 0x2D, 0x2E, 0x2A, 0x2B,
    0x14, 0x1A, 0x08, 0x15, 0x17, 0x1C, 0x18, 0x0C, 0x12, 0x13, 0x2F, 0x30, 0x28, 0xE0, 0x04, 0x16,
    0x07, 0x09, 0x0A, 0x0B, 0x0D, 0x0E, 0x0F, 0x33, 0x34, 0x35, 0xE1, 0x31, 0x1D, 0x1B, 0x06, 0x19,
    0x05, 0x11, 0x10, 0x36, 0x37, 0x38, 0xE5, 0x55, 0xE2, 0x2C, 0x39, 0x3A, 0x3B, 0x3C, 0x3D, 0x3E,
    0x3F, 0x40, 0x41, 0x42, 0x43, 0x53, 0x47, 0x5F, 0x60, 0x61, 0x56, 0x5C, 0x5D, 0x5E, 0x57, 0x59,
    0x5A, 0x5B, 0x62, 0x63, 0x00, 0x00, 0x64, 0x44, 0x45,
];

/// The same for codes after the byte 0xE0.
const EXTENDED: [(u8, u8); 17] = [
    (0x1C, 0x58),
    (0x1D, 0xE4),
    (0x35, 0x54),
    (0x38, 0xE6),
    (0x47, 0x4A),
    (0x48, 0x52),
    (0x49, 0x4B),
    (0x4B, 0x50),
    (0x4D, 0x4F),
    (0x4F, 0x4D),
    (0x50, 0x51),
    (0x51, 0x4E),
    (0x52, 0x49),
    (0x53, 0x4C),
    (0x5B, 0xE3),
    (0x5C, 0xE7),
    (0x5D, 0x65),
];

#[derive(Default)]
pub struct Keyboard {
    extended: bool,
    /// Rest of the pause key, which has a sequence of its own.
    skip: u8,
}

impl Keyboard {
    pub fn byte(&mut self, byte: u8) -> Option<InputEvent> {
        if self.skip > 0 {
            self.skip -= 1;
            return None;
        }
        match byte {
            0xE0 => {
                self.extended = true;
                return None;
            }
            0xE1 => {
                self.skip = 2;
                return None;
            }
            _ => {}
        }
        let code = byte & 0x7F;
        let usage = if core::mem::take(&mut self.extended) {
            EXTENDED.iter().find(|(extended, _)| *extended == code)?.1
        } else {
            *KEYS.get(usize::from(code)).filter(|&&usage| usage != 0)?
        };
        Some(InputEvent::Key {
            usage,
            pressed: byte < 0x80,
        })
    }
}

pub struct Mouse {
    packet: Vec<u8>,
    length: usize,
    buttons: u8,
}

impl Mouse {
    pub fn new(wheel: bool) -> Self {
        Mouse {
            packet: Vec::new(),
            length: if wheel { 4 } else { 3 },
            buttons: 0,
        }
    }

    pub fn byte(&mut self, byte: u8) -> Vec<InputEvent> {
        const ALWAYS_SET: u8 = 1 << 3;
        const OVERFLOW: u8 = 0xC0;
        // Finds the start of a packet again after a lost byte.
        if self.packet.is_empty() && byte & ALWAYS_SET == 0 {
            return Vec::new();
        }
        self.packet.push(byte);
        if self.packet.len() < self.length {
            return Vec::new();
        }
        let packet = core::mem::take(&mut self.packet);
        let flags = packet[0];
        let mut events = Vec::new();
        let signed = |value: u8, negative: u8| {
            i16::from(value) - if flags & negative != 0 { 256 } else { 0 }
        };
        let (x, y) = (signed(packet[1], 1 << 4), signed(packet[2], 1 << 5));
        if flags & OVERFLOW == 0 && (x, y) != (0, 0) {
            events.push(InputEvent::Move { x, y: -y });
        }
        for button in 0..3 {
            if (flags ^ self.buttons) >> button & 1 != 0 {
                let pressed = flags >> button & 1 != 0;
                events.push(InputEvent::Button { button, pressed });
            }
        }
        self.buttons = flags & 7;
        if let Some(&wheel) = packet.get(3).filter(|&&wheel| wheel != 0) {
            events.push(InputEvent::Wheel((wheel as i8).saturating_neg()));
        }
        events
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn keys(bytes: &[u8]) -> Vec<(u8, bool)> {
        let mut keyboard = Keyboard::default();
        bytes
            .iter()
            .filter_map(|&byte| keyboard.byte(byte))
            .map(|event| match event {
                InputEvent::Key { usage, pressed } => (usage, pressed),
                _ => unreachable!(),
            })
            .collect()
    }

    #[test]
    fn keys_go_down_and_up() {
        assert_eq!(keys(&[0x1E, 0x9E]), [(0x04, true), (0x04, false)]);
        assert_eq!(
            keys(&[0x2C, 0x15, 0x58]),
            [0x1D, 0x1C, 0x45].map(|key| (key, true))
        );
        assert_eq!(
            keys(&[0xE0, 0x48, 0xE0, 0xC8, 0x48]),
            [(0x52, true), (0x52, false), (0x60, true)]
        );
    }

    #[test]
    fn special_sequences_make_no_false_keys() {
        let print_screen_shift = [0xE0, 0x2A, 0xE0, 0xAA];
        let pause = [0xE1, 0x1D, 0x45, 0xE1, 0x9D, 0xC5];
        assert_eq!(keys(&print_screen_shift), []);
        assert_eq!(keys(&pause), []);
        assert_eq!(keys(&[0x00, 0x54, 0x7F, 0xFF]), []);
    }

    #[test]
    fn every_key_appears_once() {
        let mut all: Vec<u8> = KEYS
            .into_iter()
            .chain(EXTENDED.map(|(_, usage)| usage))
            .filter(|&usage| usage != 0)
            .collect();
        let count = all.len();
        all.sort_unstable();
        all.dedup();
        assert_eq!(all.len(), count);
    }

    #[test]
    fn mouse_packets_become_events() {
        let mut mouse = Mouse::new(true);
        let mut events = Vec::new();
        for byte in [0x00, 0x29, 5, 0xFE, 0xFF, 0x08, 0, 0, 0] {
            events.extend(mouse.byte(byte));
        }
        assert_eq!(
            events,
            [
                InputEvent::Move { x: 5, y: 2 },
                InputEvent::Button {
                    button: 0,
                    pressed: true
                },
                InputEvent::Wheel(1),
                InputEvent::Button {
                    button: 0,
                    pressed: false
                },
            ]
        );
    }
}
