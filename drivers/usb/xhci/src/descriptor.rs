//! Reads what a USB device says about itself.

use alloc::vec::Vec;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Endpoint {
    pub number: u8,
    pub max_packet: u16,
    /// Packets it takes in a row, without the first one. Only since USB 3.
    pub burst: u8,
    pub interval: u8,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Class {
    /// Keyboards, mice and much else, with the length of the description.
    Hid {
        description: u16,
    },
    Hub,
    /// Sticks and disks that take SCSI commands one after the other.
    Storage {
        output: Endpoint,
    },
}

/// An interface this driver may know.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Interface {
    pub number: u8,
    pub class: Class,
    /// Where the PC receives reports or data.
    pub input: Endpoint,
}

pub struct Configuration {
    pub value: u8,
    pub interfaces: Vec<Interface>,
}

/// An interface whose endpoints are still to come.
struct Draft {
    number: u8,
    class: Class,
    input: Option<Endpoint>,
    output: Option<Endpoint>,
    /// Whether the last endpoint was the input, the output or none of them.
    last: Option<bool>,
}

impl Draft {
    fn finish(self) -> Option<Interface> {
        let class = match self.class {
            Class::Storage { .. } => Class::Storage {
                output: self.output?,
            },
            class => class,
        };
        Some(Interface {
            number: self.number,
            class,
            input: self.input?,
        })
    }

    fn add(&mut self, is_input: bool, kind: u8, endpoint: Endpoint) {
        const BULK: u8 = 2;
        const INTERRUPT: u8 = 3;
        let is_storage = matches!(self.class, Class::Storage { .. });
        let place = match (is_input, is_storage, kind) {
            (true, false, INTERRUPT) | (true, true, BULK) => &mut self.input,
            (false, true, BULK) => &mut self.output,
            _ => {
                self.last = None;
                return;
            }
        };
        self.last = place.is_none().then_some(is_input);
        place.get_or_insert(endpoint);
    }

    fn set_burst(&mut self, burst: u8) {
        let endpoint = match self.last {
            Some(true) => &mut self.input,
            Some(false) => &mut self.output,
            None => return,
        };
        if let Some(endpoint) = endpoint {
            endpoint.burst = burst.min(15);
        }
    }
}

impl Configuration {
    pub fn read(mut data: &[u8]) -> Option<Configuration> {
        const CONFIGURATION: u8 = 2;
        const INTERFACE: u8 = 4;
        const ENDPOINT: u8 = 5;
        const HID: u8 = 0x21;
        /// Follows each endpoint of a USB 3 device.
        const COMPANION: u8 = 0x30;

        let mut value = None;
        let mut interfaces: Vec<Interface> = Vec::new();
        let mut current: Option<Draft> = None;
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
                (INTERFACE, [_, _, number, 0, _, class @ .., _]) => {
                    interfaces.extend(current.take().and_then(Draft::finish));
                    current = known_class(class).map(|class| Draft {
                        number: *number,
                        class,
                        input: None,
                        output: None,
                        last: None,
                    });
                }
                (INTERFACE, _) => interfaces.extend(current.take().and_then(Draft::finish)),
                (HID, [_, _, _, _, _, _, _, low, high, ..]) => {
                    if let Some(Draft {
                        class: Class::Hid { description },
                        ..
                    }) = &mut current
                    {
                        *description = u16::from_le_bytes([*low, *high]);
                    }
                }
                (ENDPOINT, [_, _, address, attributes, low, high, interval, ..]) => {
                    let endpoint = Endpoint {
                        number: address & 15,
                        max_packet: u16::from_le_bytes([*low, *high]) & 0x7FF,
                        burst: 0,
                        interval: *interval,
                    };
                    if let Some(draft) = &mut current
                        && endpoint.number != 0
                        && endpoint.max_packet != 0
                    {
                        draft.add(address & 0x80 != 0, attributes & 3, endpoint);
                    }
                }
                (COMPANION, [_, _, burst, ..]) => {
                    if let Some(draft) = &mut current {
                        draft.set_burst(*burst);
                    }
                }
                _ => {}
            }
        }
        interfaces.extend(current.and_then(Draft::finish));
        Some(Configuration {
            value: value?,
            interfaces,
        })
    }
}

/// Reads the class, the subclass and the protocol of an interface.
fn known_class(class: &[u8]) -> Option<Class> {
    const HID: u8 = 3;
    const HUB: u8 = 9;
    const STORAGE: u8 = 8;
    const SCSI: u8 = 6;
    const BULK_ONLY: u8 = 0x50;
    match *class {
        [HID, ..] => Some(Class::Hid { description: 0 }),
        [HUB, ..] => Some(Class::Hub),
        [STORAGE, SCSI, BULK_ONLY, ..] => Some(Class::Storage {
            output: Endpoint::default(),
        }),
        _ => None,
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
                    input: Endpoint {
                        number: 1,
                        max_packet: 8,
                        burst: 0,
                        interval: 8,
                    },
                },
                Interface {
                    number: 1,
                    class: Class::Hid { description: 404 },
                    input: Endpoint {
                        number: 2,
                        max_packet: 20,
                        burst: 0,
                        interval: 2,
                    },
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

    /// A USB 3 stick that also knows a newer protocol.
    const STICK: &[u8] = &[
        9, 2, 85, 0, 1, 1, 0, 0x80, 112, //
        9, 4, 0, 0, 2, 8, 6, 0x50, 0, //
        7, 5, 0x81, 2, 0, 4, 0, //
        6, 0x30, 15, 0, 0, 0, //
        7, 5, 0x02, 2, 0, 4, 0, //
        6, 0x30, 3, 0, 0, 0, //
        9, 4, 0, 1, 4, 8, 6, 0x62, 0, //
        7, 5, 0x83, 2, 0, 4, 0, //
        6, 0x30, 9, 0, 0, 0,
    ];

    #[test]
    fn a_stick_has_two_endpoints() {
        let endpoint = |number, burst| Endpoint {
            number,
            max_packet: 1024,
            burst,
            interval: 0,
        };
        assert_eq!(
            Configuration::read(STICK).unwrap().interfaces,
            [Interface {
                number: 0,
                class: Class::Storage {
                    output: endpoint(2, 3)
                },
                input: endpoint(1, 15),
            }]
        );
    }

    #[test]
    fn half_a_stick_is_none() {
        let without_output = &STICK[..31];
        let interfaces = Configuration::read(without_output).unwrap().interfaces;
        assert!(interfaces.is_empty());
    }

    #[test]
    fn broken_descriptors_never_panic() {
        assert!(Configuration::read(&[]).is_none());
        assert!(Configuration::read(&[0; 64]).is_none());
        for whole in [RECEIVER, STICK] {
            for length in 0..whole.len() {
                Configuration::read(&whole[..length]);
            }
            for place in 0..whole.len() {
                for value in [0, 1, 2, 3, 9, 0x7F, 0xFF] {
                    let mut broken = whole.to_vec();
                    broken[place] = value;
                    Configuration::read(&broken);
                }
            }
        }
    }
}
