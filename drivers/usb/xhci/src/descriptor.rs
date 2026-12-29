//! Reads what a USB device says about itself.

use alloc::{string::String, vec::Vec};
use evolos_protocol::{MAX_CLASSES, MAX_ENDPOINTS, UsbEndpoint, UsbKind};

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
    /// Bytes in both directions.
    Serial {
        output: Endpoint,
        /// The interface that takes the requests, if the device follows the
        /// standard for serial ports.
        control: Option<u8>,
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

/// Which device it is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Identity {
    pub vendor: u16,
    pub product: u16,
    /// Class, subclass and protocol. Zero if only its interfaces have them.
    pub class: u32,
    /// Where its name is, or zero.
    pub name: u8,
}

impl Identity {
    pub const LENGTH: u16 = 18;

    pub fn read(data: &[u8]) -> Option<Identity> {
        const DEVICE: u8 = 1;
        let data: &[u8; Self::LENGTH as usize] = data.try_into().ok()?;
        let word = |place| u16::from_le_bytes([data[place], data[place + 1]]);
        (data[1] == DEVICE).then(|| Identity {
            vendor: word(8),
            product: word(10),
            class: class_number(data[4], data[5], data[6]),
            name: data[15],
        })
    }
}

fn class_number(class: u8, subclass: u8, protocol: u8) -> u32 {
    u32::from_be_bytes([0, class, subclass, protocol])
}

/// Reads a string of a device.
pub fn text(data: &[u8]) -> Option<String> {
    const STRING: u8 = 3;
    let &[length, STRING, ..] = data else {
        return None;
    };
    let (letters, _) = data.get(2..length.into())?.as_chunks();
    let letters: Vec<u16> = letters.iter().copied().map(u16::from_le_bytes).collect();
    Some(String::from_utf16_lossy(&letters))
}

pub struct Configuration {
    pub value: u8,
    /// Of all interfaces, also of those this driver does not know. Each only
    /// once.
    pub classes: Vec<u32>,
    pub interfaces: Vec<Interface>,
    /// Of all interfaces, for a driver that is still to come.
    pub endpoints: Vec<Open>,
    /// Endpoints that can send without an end, in all settings.
    pub flows: Vec<Flow>,
    /// Interfaces that take a new firmware.
    pub firmware: Vec<u8>,
}

/// An endpoint for data, whatever it is for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Open {
    pub interface: u8,
    pub kind: UsbKind,
    pub to_the_pc: bool,
    pub endpoint: Endpoint,
}

impl Open {
    fn read(interface: u8, address: u8, attributes: u8, endpoint: Endpoint) -> Option<Open> {
        let kind = match attributes & 3 {
            2 => UsbKind::Bulk,
            3 => UsbKind::Interrupt,
            _ => return None,
        };
        Some(Open {
            interface,
            kind,
            to_the_pc: address & 0x80 != 0,
            endpoint,
        })
    }

    pub fn about(&self) -> UsbEndpoint {
        UsbEndpoint {
            address: self.endpoint.number | if self.to_the_pc { 0x80 } else { 0 },
            kind: self.kind,
            size: self.endpoint.max_packet,
            interface: self.interface,
        }
    }
}

/// An endpoint that can send without an end, in one setting of its interface.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Flow {
    pub interface: u8,
    pub setting: u8,
    pub address: u8,
    /// Then the bus keeps time free for it, and what is late gets lost.
    pub is_isochronous: bool,
    pub endpoint: Endpoint,
    /// Bursts in one interval, without the first one.
    pub mult: u8,
    /// Most bytes in one interval.
    pub bytes: u32,
}

impl Flow {
    fn read((interface, setting): (u8, u8), descriptor: &[u8]) -> Option<Flow> {
        let &[_, _, address, attributes, low, high, interval, ..] = descriptor else {
            return None;
        };
        let size = u16::from_le_bytes([low, high]);
        let endpoint = Endpoint {
            number: address & 15,
            max_packet: size & 0x7FF,
            // At high speed, more packets in one interval.
            burst: (size >> 11 & 3).min(2) as u8,
            interval,
        };
        let is_isochronous = match attributes & 3 {
            1 => true,
            2 if setting == 0 => false,
            _ => return None,
        };
        let is_useful = address & 0x80 != 0 && endpoint.number != 0 && endpoint.max_packet != 0;
        is_useful.then(|| Flow {
            interface,
            setting,
            address,
            is_isochronous,
            endpoint,
            mult: 0,
            bytes: u32::from(endpoint.max_packet) * (u32::from(endpoint.burst) + 1),
        })
    }

    /// Reads what follows the endpoint in a USB 3 device.
    fn add(&mut self, companion: &[u8]) {
        let &[_, _, burst, attributes, low, high, ..] = companion else {
            return;
        };
        self.endpoint.burst = burst.min(15);
        if self.is_isochronous {
            self.mult = (attributes & 3).min(2);
        }
        let packets = (u32::from(self.endpoint.burst) + 1) * (u32::from(self.mult) + 1);
        let most = u32::from(self.endpoint.max_packet) * packets;
        self.bytes = match u32::from(u16::from_le_bytes([low, high])) {
            0 => most,
            bytes => bytes.min(most),
        };
    }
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
            Class::Serial { control, .. } => Class::Serial {
                output: self.output?,
                control,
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
        let is_bulk = matches!(self.class, Class::Storage { .. } | Class::Serial { .. });
        let place = match (is_input, is_bulk, kind) {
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
        // Class and subclass of an interface
        const COMMUNICATION: u8 = 2;
        const SERIAL: u8 = 2;
        const FIRMWARE: [u8; 2] = [0xFE, 1];
        const HID: u8 = 0x21;
        /// Follows each endpoint of a USB 3 device.
        const COMPANION: u8 = 0x30;
        const MAX_FLOWS: usize = 64;

        let mut value = None;
        let mut classes = Vec::new();
        let mut interfaces: Vec<Interface> = Vec::new();
        let mut endpoints: Vec<Open> = Vec::new();
        let mut flows: Vec<Flow> = Vec::new();
        let mut firmware = Vec::new();
        // The interface and its setting.
        let mut at = None;
        // Whether the last descriptor is that of the last flow.
        let mut is_flow = false;
        // The interface at work, only in its first setting.
        let mut open = None;
        // Whether the last endpoint is the last one in the list.
        let mut is_listed = false;
        let mut current: Option<Draft> = None;
        // The interface before the one with the data.
        let mut control = None;
        while let [length, kind, ..] = *data {
            let Some((descriptor, rest)) = data
                .split_at_checked(length.into())
                .filter(|(descriptor, _)| descriptor.len() >= 2)
            else {
                break;
            };
            data = rest;
            if let (INTERFACE, &[_, _, _, _, _, class, subclass, protocol, ..]) = (kind, descriptor)
            {
                let class = class_number(class, subclass, protocol);
                if classes.len() < MAX_CLASSES && !classes.contains(&class) {
                    classes.push(class);
                }
            }
            if let (INTERFACE, &[_, _, number, setting, _, class, subclass, ..]) =
                (kind, descriptor)
            {
                open = (setting == 0).then_some(number);
                at = Some((number, setting));
                if [class, subclass] == FIRMWARE && !firmware.contains(&number) {
                    firmware.push(number);
                }
            }
            if let Some(flow) = flows.last_mut().filter(|_| is_flow && kind == COMPANION) {
                flow.add(descriptor);
            }
            is_flow = false;
            if let Some(flow) = at
                .filter(|_| kind == ENDPOINT && flows.len() < MAX_FLOWS)
                .and_then(|at| Flow::read(at, descriptor))
            {
                flows.push(flow);
                is_flow = true;
            }
            is_listed &= kind == COMPANION;
            match (kind, descriptor) {
                (CONFIGURATION, [_, _, _, _, _, number, ..]) => value = Some(*number),
                (INTERFACE, [_, _, number, 0, _, class @ .., _]) => {
                    interfaces.extend(current.take().and_then(Draft::finish));
                    if let [COMMUNICATION, SERIAL, _] = class {
                        control = Some(*number);
                    }
                    current = known_class(class, control).map(|class| Draft {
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
                    if endpoint.number == 0 || endpoint.max_packet == 0 {
                        continue;
                    }
                    if let Some(draft) = &mut current {
                        draft.add(address & 0x80 != 0, attributes & 3, endpoint);
                    }
                    let found = open.and_then(|it| Open::read(it, *address, *attributes, endpoint));
                    let is_new = |new: &Open| {
                        let address = new.about().address;
                        endpoints.len() < MAX_ENDPOINTS
                            && endpoints.iter().all(|it| it.about().address != address)
                    };
                    if let Some(new) = found.filter(is_new) {
                        endpoints.push(new);
                        is_listed = true;
                    }
                }
                (COMPANION, [_, _, burst, ..]) => {
                    if let Some(draft) = &mut current {
                        draft.set_burst(*burst);
                    }
                    if let Some(open) = endpoints.last_mut().filter(|_| is_listed) {
                        open.endpoint.burst = (*burst).min(15);
                    }
                }
                _ => {}
            }
        }
        interfaces.extend(current.and_then(Draft::finish));
        Some(Configuration {
            value: value?,
            classes,
            interfaces,
            endpoints,
            flows,
            firmware,
        })
    }
}

/// Reads the class, the subclass and the protocol of an interface.
fn known_class(class: &[u8], control: Option<u8>) -> Option<Class> {
    const HID: u8 = 3;
    const HUB: u8 = 9;
    const STORAGE: u8 = 8;
    const SCSI: u8 = 6;
    const BULK_ONLY: u8 = 0x50;
    const DATA: u8 = 0x0A;
    const OWN: u8 = 0xFF;
    match *class {
        [HID, ..] => Some(Class::Hid { description: 0 }),
        [HUB, ..] => Some(Class::Hub),
        [STORAGE, SCSI, BULK_ONLY, ..] => Some(Class::Storage {
            output: Endpoint::default(),
        }),
        [DATA, ..] if control.is_some() => Some(Class::Serial {
            output: Endpoint::default(),
            control,
        }),
        // Whether it is a serial port, only the numbers of the device say.
        [OWN, ..] => Some(Class::Serial {
            output: Endpoint::default(),
            control: None,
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
        assert_eq!(configuration.classes, [0x03_0101, 0x03_0102, 0xFF_0000]);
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
    fn flows_are_found_in_all_settings() {
        type Line = (u8, u8, u8, bool, u16, u8, u8, u32);
        let list = |data: &[u8]| -> Vec<Line> {
            let all = Configuration::read(data).unwrap().flows;
            let line = |it: &Flow| {
                let Endpoint {
                    max_packet, burst, ..
                } = it.endpoint;
                let place = (it.interface, it.setting, it.address);
                let (interface, setting, address) = place;
                let is_isochronous = it.is_isochronous;
                (
                    interface,
                    setting,
                    address,
                    is_isochronous,
                    max_packet,
                    burst,
                    it.mult,
                    it.bytes,
                )
            };
            all.iter().map(line).collect()
        };
        let camera = [
            9, 2, 0, 0, 2, 1, 0, 0x80, 0, // configuration
            9, 4, 0, 0, 1, 14, 1, 0, 0, //
            7, 5, 0x83, 3, 16, 0, 8, // a button
            9, 4, 1, 0, 0, 14, 2, 0, 0, // no picture
            9, 4, 1, 1, 1, 14, 2, 0, 0, //
            7, 5, 0x81, 5, 128, 0, 1, //
            9, 4, 1, 2, 1, 14, 2, 0, 0, //
            7, 5, 0x81, 5, 0x20, 0x13, 1, // three times 800 bytes
            9, 4, 1, 3, 2, 14, 2, 0, 0, //
            7, 5, 0x81, 5, 0, 0, 1, // nothing
            7, 5, 0x01, 5, 0, 4, 1, // the other direction
        ];
        let expected = [
            (1, 1, 0x81, true, 128, 0, 0, 128),
            (1, 2, 0x81, true, 800, 2, 0, 2400),
        ];
        assert_eq!(list(&camera), expected);

        let fast = [
            9, 2, 0, 0, 2, 1, 0, 0x80, 0, //
            9, 4, 1, 0, 1, 14, 2, 0, 0, //
            7, 5, 0x82, 2, 0, 4, 0, 6, 0x30, 7, 0, 0, 0, //
            9, 4, 1, 1, 1, 14, 2, 0, 0, //
            7, 5, 0x81, 5, 0, 4, 1, 6, 0x30, 15, 2, 0x00, 0x90, //
            6, 0x30, 1, 0, 1, 0, // belongs to nothing
            9, 4, 1, 2, 2, 14, 2, 0, 0, //
            7, 5, 0x81, 5, 0, 4, 1, 6, 0x30, 1, 0, 0, 0, //
            7, 5, 0x83, 2, 0, 4, 1, // bulk only in the first setting
        ];
        let expected = [
            (1, 0, 0x82, false, 1024, 7, 0, 8192),
            (1, 1, 0x81, true, 1024, 15, 2, 36864),
            (1, 2, 0x81, true, 1024, 1, 0, 2048),
        ];
        assert_eq!(list(&fast), expected);

        let mut many = vec![9, 2, 0, 0, 1, 1, 0, 0x80, 0];
        for setting in 0..=255 {
            many.extend([9, 4, 1, setting, 1, 14, 2, 0, 0]);
            many.extend([7, 5, 0x81, 5, 128, 0, 1]);
        }
        assert_eq!(list(&many).len(), 64);
        for cut in 0..camera.len() {
            let _ = Configuration::read(&camera[..cut]);
        }
    }

    #[test]
    fn all_endpoints_are_listed() {
        use UsbKind::{Bulk, Interrupt};
        let list = |data: &[u8]| -> Vec<(u8, UsbKind, u16, u8, u8)> {
            let all = Configuration::read(data).unwrap().endpoints;
            let line = |it: &Open| {
                let about = it.about();
                let burst = it.endpoint.burst;
                (
                    about.address,
                    about.kind,
                    about.size,
                    about.interface,
                    burst,
                )
            };
            all.iter().map(line).collect()
        };
        let receiver = [
            (0x81, Interrupt, 8, 0, 0),
            (0x02, Interrupt, 32, 1, 0),
            (0x82, Interrupt, 20, 1, 0),
            (0x83, Interrupt, 32, 2, 0),
        ];
        assert_eq!(list(RECEIVER), receiver);
        // Not those of its other setting.
        let stick = [(0x81, Bulk, 1024, 0, 15), (0x02, Bulk, 1024, 0, 3)];
        assert_eq!(list(STICK), stick);

        let mut many = vec![9, 2, 0, 0, 1, 1, 0, 0x80, 0];
        many.extend([9, 4, 0, 0, 20, 0xFF, 0, 0, 0]);
        many.extend([7, 5, 0x81, 1, 64, 0, 1, 7, 5, 0x81, 0, 64, 0, 1]);
        assert!(list(&many).is_empty(), "sound and control");
        for number in 1..=15 {
            many.extend([7, 5, number, 2, 64, 0, 0]);
            many.extend([7, 5, number, 2, 64, 0, 0]);
            many.extend([6, 0x30, number, 0, 0, 0]);
        }
        let expected: Vec<_> = (1..=MAX_ENDPOINTS as u8)
            .map(|number| (number, Bulk, 64, 0, 0))
            .collect();
        assert_eq!(list(&many), expected);
    }

    #[test]
    fn interfaces_for_firmware_are_found() {
        assert!(Configuration::read(STICK).unwrap().firmware.is_empty());
        let device = [
            9, 2, 45, 0, 2, 1, 0, 0x80, 0, //
            9, 4, 0, 0, 0, 0xFF, 0, 0, 0, //
            9, 4, 3, 0, 0, 0xFE, 1, 1, 0, //
            9, 4, 3, 1, 0, 0xFE, 1, 2, 0, //
            9, 4, 4, 0, 0, 0xFE, 2, 0, 0,
        ];
        assert_eq!(Configuration::read(&device).unwrap().firmware, [3]);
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

    /// The USB connection inside an ESP32-C3, read from a board.
    const INSIDE: &[u8] = &[
        9, 2, 98, 0, 3, 1, 0, 0xC0, 250, //
        8, 11, 0, 2, 2, 2, 0, 0, // two interfaces belong together
        9, 4, 0, 0, 1, 2, 2, 0, 0, //
        5, 0x24, 0, 0x10, 1, //
        4, 0x24, 2, 2, //
        5, 0x24, 6, 0, 1, //
        5, 0x24, 1, 3, 1, //
        7, 5, 0x82, 3, 64, 0, 1, //
        9, 4, 1, 0, 2, 10, 2, 0, 0, //
        7, 5, 0x01, 2, 64, 0, 1, //
        7, 5, 0x81, 2, 64, 0, 1, //
        9, 4, 2, 0, 2, 0xFF, 0xFF, 1, 0, //
        7, 5, 0x02, 2, 64, 0, 1, //
        7, 5, 0x83, 2, 64, 0, 1,
    ];

    /// A CP210x, read from a board with an ESP32.
    const BRIDGE: &[u8] = &[
        9, 2, 32, 0, 1, 1, 0, 0x80, 50, //
        9, 4, 0, 0, 2, 0xFF, 0, 0, 2, //
        7, 5, 0x81, 2, 64, 0, 0, //
        7, 5, 0x02, 2, 64, 0, 0,
    ];

    #[test]
    fn a_bridge_on_a_board_is_found() {
        let configuration = Configuration::read(BRIDGE).unwrap();
        let [bridge] = configuration.interfaces[..] else {
            panic!("{:?}", configuration.interfaces);
        };
        let Class::Serial { output, control } = bridge.class else {
            panic!("{bridge:?}");
        };
        assert_eq!((configuration.value, bridge.number, control), (1, 0, None));
        assert_eq!((bridge.input.number, output.number), (1, 2));
        assert_eq!((bridge.input.max_packet, output.max_packet), (64, 64));
    }

    #[test]
    fn serial_ports_are_found() {
        let endpoint = |number, interval| Endpoint {
            number,
            max_packet: 64,
            burst: 0,
            interval,
        };
        let serial = |number, control, input, output| Interface {
            number,
            class: Class::Serial {
                output: endpoint(output, 1),
                control,
            },
            input: endpoint(input, 1),
        };
        assert_eq!(
            Configuration::read(INSIDE).unwrap().interfaces,
            [serial(1, Some(0), 1, 1), serial(2, None, 3, 2)]
        );
        // Without the interface for the requests, nobody can use the data.
        let mut half = INSIDE.to_vec();
        half[17 + 5] = 3;
        let interfaces = Configuration::read(&half).unwrap().interfaces;
        let is_standard = |class| {
            matches!(
                class,
                Class::Serial {
                    control: Some(_),
                    ..
                }
            )
        };
        assert!(!interfaces.iter().any(|it| is_standard(it.class)));
    }

    #[test]
    fn half_a_stick_is_none() {
        let without_output = &STICK[..31];
        let interfaces = Configuration::read(without_output).unwrap().interfaces;
        assert!(interfaces.is_empty());
    }

    #[test]
    fn a_device_says_who_it_is() {
        let webcam = [
            18, 1, 0, 2, 0xEF, 2, 1, 64, 0x6D, 0x04, 0x2D, 0x08, 0x11, 0, 1, 2, 3, 1,
        ];
        let expected = Identity {
            vendor: 0x046D,
            product: 0x082D,
            class: 0xEF_0201,
            name: 2,
        };
        assert_eq!(Identity::read(&webcam), Some(expected));
        assert_eq!(Identity::read(&webcam[..17]), None);
        assert_eq!(Identity::read(&[0; 18]), None);
    }

    #[test]
    fn names_are_read() {
        let name = [8, 3, b'C', 0, 0xE4, 0, b'm', 0, b'?', 0];
        assert_eq!(text(&name).unwrap(), "C\u{e4}m");
        assert_eq!(text(&[4, 3, 0, 0xD8]).unwrap(), "\u{fffd}", "half a letter");
        assert_eq!(text(&[2, 3]).unwrap(), "");
        for broken in [&[][..], &[0, 3], &[1, 3, 0], &[9, 3, 0], &[4, 2, b'C', 0]] {
            assert_eq!(text(broken), None);
        }
    }

    #[test]
    fn broken_descriptors_never_panic() {
        assert!(Configuration::read(&[]).is_none());
        assert!(Configuration::read(&[0; 64]).is_none());
        for whole in [RECEIVER, STICK, INSIDE] {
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
