//! Reads what a USB device says about itself.

use alloc::vec::Vec;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Class {
    /// Keyboards, mice and much else, with the length of the description.
    Hid {
        description: u16,
    },
    Hub,
}

/// An interface this driver may know, with the endpoint that reports changes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Interface {
    pub number: u8,
    pub class: Class,
    pub endpoint: u8,
    pub max_packet: u16,
    pub interval: u8,
}

pub struct Configuration {
    pub value: u8,
    pub interfaces: Vec<Interface>,
}

impl Configuration {
    pub fn read(mut data: &[u8]) -> Option<Configuration> {
        const CONFIGURATION: u8 = 2;
        const INTERFACE: u8 = 4;
        const ENDPOINT: u8 = 5;
        const HID: u8 = 0x21;
        const HID_CLASS: u8 = 3;
        const HUB_CLASS: u8 = 9;
        const INTERRUPT: u8 = 3;

        let mut value = None;
        let mut interfaces: Vec<Interface> = Vec::new();
        let mut current: Option<(u8, Class)> = None;
        while let [length, kind, ..] = *data {
            let Some((descriptor, rest)) = data
                .split_at_checked(length.into())
                .filter(|(descriptor, _)| descriptor.len() >= 2)
            else {
                break;
            };
            data = rest;
            match (kind, descriptor) {
                (CONFIGURATION, [_, _, _, _, _, number, ..]) => value = Some(*number),
                (INTERFACE, [_, _, number, alternative, _, class, ..]) => {
                    current = match (*alternative, *class) {
                        (0, HID_CLASS) => Some((*number, Class::Hid { description: 0 })),
                        (0, HUB_CLASS) => Some((*number, Class::Hub)),
                        _ => None,
                    };
                }
                (HID, [_, _, _, _, _, _, _, low, high, ..]) => {
                    if let Some((_, Class::Hid { description })) = &mut current {
                        *description = u16::from_le_bytes([*low, *high]);
                    }
                }
                (ENDPOINT, [_, _, address, attributes, low, high, interval, ..]) => {
                    let to_the_pc = address & 0x80 != 0;
                    if to_the_pc
                        && address & 15 != 0
                        && attributes & 3 == INTERRUPT
                        && let Some((number, class)) = current.take()
                    {
                        interfaces.push(Interface {
                            number,
                            class,
                            endpoint: address & 15,
                            max_packet: u16::from_le_bytes([*low, *high]) & 0x7FF,
                            interval: *interval,
                        });
                    }
                }
                _ => {}
            }
        }
        Some(Configuration {
            value: value?,
            interfaces,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A receiver with a keyboard and a mouse, and an interface nobody knows.
    const RECEIVER: &[u8] = &[
        9, 2, 75, 0, 3, 7, 0, 0xA0, 49, // configuration 7
        9, 4, 0, 0, 1, 3, 1, 1, 0, // keyboard
        9, 0x21, 0x11, 1, 0, 1, 0x22, 59, 0, //
        7, 5, 0x81, 3, 8, 0, 8, //
        9, 4, 1, 0, 2, 3, 1, 2, 0, // mouse, with an endpoint to the device first
        9, 0x21, 0x11, 1, 0, 1, 0x22, 148, 1, //
        7, 5, 0x02, 3, 32, 0, 2, //
        7, 5, 0x82, 3, 20, 0, 2, //
        9, 4, 2, 0, 1, 0xFF, 0, 0, 0, //
        7, 5, 0x83, 3, 32, 0, 2,
    ];

    #[test]
    fn interfaces_are_found() {
        let configuration = Configuration::read(RECEIVER).unwrap();
        assert_eq!(configuration.value, 7);
        assert_eq!(
            configuration.interfaces,
            [
                Interface {
                    number: 0,
                    class: Class::Hid { description: 59 },
                    endpoint: 1,
                    max_packet: 8,
                    interval: 8,
                },
                Interface {
                    number: 1,
                    class: Class::Hid { description: 404 },
                    endpoint: 2,
                    max_packet: 20,
                    interval: 2,
                },
            ]
        );
    }

    #[test]
    fn a_hub_is_found_once() {
        let hub = [
            9, 2, 41, 0, 1, 1, 0, 0xE0, 0, //
            9, 4, 0, 0, 1, 9, 0, 1, 0, //
            7, 5, 0x81, 3, 1, 0, 12, //
            9, 4, 0, 1, 1, 9, 0, 2, 0, // the same with more bandwidth
            7, 5, 0x81, 3, 1, 0, 12,
        ];
        let interfaces = Configuration::read(&hub).unwrap().interfaces;
        assert_eq!(interfaces.len(), 1);
        assert_eq!(interfaces[0].class, Class::Hub);
    }

    #[test]
    fn broken_descriptors_never_panic() {
        assert!(Configuration::read(&[]).is_none());
        assert!(Configuration::read(&[0; 64]).is_none());
        for length in 0..RECEIVER.len() {
            Configuration::read(&RECEIVER[..length]);
        }
        for place in 0..RECEIVER.len() {
            for value in [0, 1, 2, 3, 9, 0x7F, 0xFF] {
                let mut broken = RECEIVER.to_vec();
                broken[place] = value;
                Configuration::read(&broken);
            }
        }
    }
}
