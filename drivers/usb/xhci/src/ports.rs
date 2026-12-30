//! The serial ports that the cell for devices knows, and which of them have a keyboard
//! or a mouse at the same port of the PC.

use alloc::{
    collections::{BTreeMap, BTreeSet},
    string::String,
    vec::Vec,
};
use evolos_protocol::{SerialEvent, UsbDevice};

/// Where a device is, as in [`UsbDevice::place`]: the controller, its port, and the port
/// of each hub on the way.
type Place = Vec<u8>;

struct Port {
    /// Vendor, product and name.
    device: (u16, u16, String),
    place: Place,
    /// It stays true without the keyboard. Otherwise a device could show its keyboard
    /// only for the moment in which it presses something.
    is_beside_input: bool,
}

/// Says what the cell for devices has to hear, in this order.
#[derive(Default)]
pub struct SerialPorts {
    ports: BTreeMap<u32, Port>,
    /// Counts all ports since the start.
    last: u32,
    /// The places of all keyboards and mice.
    inputs: BTreeSet<Place>,
    /// Those of them that work as a device of USB 3.
    fast_inputs: BTreeSet<Place>,
}

impl SerialPorts {
    /// A new port with its number.
    pub fn add(&mut self, device: &UsbDevice) -> (u32, Vec<SerialEvent>) {
        self.last += 1;
        let port = Port {
            device: (device.vendor, device.product, device.name.clone()),
            is_beside_input: self.has_input_at(&device.place),
            place: device.place.clone(),
        };
        let events = port.events(self.last);
        self.ports.insert(self.last, port);
        (self.last, events)
    }

    pub fn remove(&mut self, port: u32) -> SerialEvent {
        self.ports.remove(&port);
        SerialEvent::Gone { port }
    }

    /// All ports, for somebody who knows none.
    pub fn all(&self) -> Vec<SerialEvent> {
        let ports = self.ports.iter();
        ports
            .flat_map(|(&number, port)| port.events(number))
            .collect()
    }

    /// A keyboard or a mouse is here now. Call this before it can report anything.
    pub fn add_input(&mut self, place: &[u8], is_fast: bool) -> Vec<SerialEvent> {
        self.inputs.insert(place.into());
        if is_fast {
            self.fast_inputs.insert(place.into());
        }
        let is_new =
            |port: &Port| !port.is_beside_input && (is_fast || root(&port.place) == root(place));
        let new = self.ports.iter_mut().filter(|(_, port)| is_new(port));
        new.map(|(&number, port)| {
            port.is_beside_input = true;
            SerialEvent::BesideInput { port: number }
        })
        .collect()
    }

    /// The device here is gone, whether it was a keyboard or not.
    pub fn remove_input(&mut self, place: &[u8]) {
        self.inputs.remove(place);
        self.fast_inputs.remove(place);
    }

    /// One plug for USB 3 is two ports of the controller, and nothing says which two
    /// belong together. So a fast input counts for every serial port. Real keyboards and
    /// mice are never that fast, but a device that pretends to be one could be. The other
    /// way round needs no rule, because no serial port is that fast, see
    /// [`crate::serial::is_usable`].
    fn has_input_at(&self, place: &[u8]) -> bool {
        !self.fast_inputs.is_empty() || self.inputs.iter().any(|it| root(it) == root(place))
    }
}

impl Port {
    fn events(&self, port: u32) -> Vec<SerialEvent> {
        let (vendor, product, ref name) = self.device;
        let found = SerialEvent::Found {
            port,
            vendor,
            product,
            name: name.clone(),
        };
        let beside = SerialEvent::BesideInput { port };
        let beside = self.is_beside_input.then_some(beside);
        [found].into_iter().chain(beside).collect()
    }
}

/// The port of the PC where the way begins.
fn root(place: &[u8]) -> &[u8] {
    &place[..place.len().min(2)]
}

#[cfg(test)]
mod tests {
    use super::*;

    fn device(place: &[u8]) -> UsbDevice {
        UsbDevice {
            place: place.into(),
            vendor: 0x303A,
            product: 0x1001,
            name: "Board".into(),
            ..UsbDevice::default()
        }
    }

    fn found(port: u32) -> SerialEvent {
        SerialEvent::Found {
            port,
            vendor: 0x303A,
            product: 0x1001,
            name: "Board".into(),
        }
    }

    fn beside(port: u32) -> SerialEvent {
        SerialEvent::BesideInput { port }
    }

    /// A keyboard and a serial port at these places, in both orders. Returns whether the
    /// port is beside the keyboard.
    fn is_beside(input: &[u8], port: &[u8], is_fast: bool) -> bool {
        let mut first = SerialPorts::default();
        assert_eq!(first.add_input(input, is_fast), []);
        let (number, events) = first.add(&device(port));
        assert_eq!(number, 1);
        assert_eq!(events[0], found(1));

        let mut second = SerialPorts::default();
        assert_eq!(second.add(&device(port)).1, [found(1)]);
        let late = second.add_input(input, is_fast);
        assert_eq!(events[1..], late, "the order does not matter");
        assert_eq!(first.all(), events);
        assert_eq!(second.all(), events, "a new channel hears the same");
        match &late[..] {
            [] => false,
            [event] => *event == beside(1),
            _ => panic!("only once"),
        }
    }

    #[test]
    fn a_keyboard_at_the_same_port_of_the_pc_is_told() {
        for (input, port, expected) in [
            // One device with both.
            (&[1, 3][..], &[1, 3][..], true),
            // Two behind one hub, and behind a hub in a hub.
            (&[1, 3, 1], &[1, 3, 2], true),
            (&[1, 3, 1, 4], &[1, 3, 2], true),
            (&[1, 3, 1], &[1, 3, 2, 1, 1], true),
            // Another port of the PC, and another controller.
            (&[1, 4], &[1, 3], false),
            (&[1, 4, 3], &[1, 3, 3], false),
            (&[2, 3], &[1, 3], false),
        ] {
            assert_eq!(
                is_beside(input, port, false),
                expected,
                "{input:?} {port:?}"
            );
        }
    }

    #[test]
    fn a_fast_keyboard_counts_for_every_port() {
        assert!(is_beside(&[2, 9], &[1, 3], true));
        let mut ports = SerialPorts::default();
        ports.add_input(&[2, 9], true);
        ports.remove_input(&[2, 9]);
        assert_eq!(ports.add(&device(&[1, 3])).1, [found(1)]);
    }

    #[test]
    fn it_stays_true_until_the_port_is_gone() {
        let mut ports = SerialPorts::default();
        ports.add(&device(&[1, 3, 1]));
        ports.add(&device(&[1, 4]));
        assert_eq!(ports.add_input(&[1, 3, 2], false), [beside(1)]);
        assert_eq!(
            ports.add_input(&[1, 3, 2], false),
            [],
            "it has two keyboards"
        );
        ports.remove_input(&[1, 3, 2]);
        assert_eq!(ports.all(), [found(1), beside(1), found(2)]);

        assert_eq!(ports.remove(1), SerialEvent::Gone { port: 1 });
        assert_eq!(ports.all(), [found(2)]);
        let (number, events) = ports.add(&device(&[1, 3, 1]));
        assert_eq!((number, events), (3, Vec::from([found(3)])));
        assert_eq!(ports.add_input(&[1, 3, 2], false), [beside(3)]);
    }

    #[test]
    fn only_the_last_keyboard_ends_it_for_new_ports() {
        let mut ports = SerialPorts::default();
        ports.add_input(&[1, 3, 1], false);
        ports.add_input(&[1, 3, 2], false);
        ports.remove_input(&[1, 3, 1]);
        ports.remove_input(&[1, 3, 4]);
        let (_, events) = ports.add(&device(&[1, 3, 3]));
        assert_eq!(events, [found(1), beside(1)]);
        ports.remove_input(&[1, 3, 2]);
        assert_eq!(ports.add(&device(&[1, 3, 4])).1, [found(2)]);
    }
}
