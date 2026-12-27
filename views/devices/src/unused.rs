//! USB devices that EvolOS has no driver for, and the way to the workshop.

use alloc::format;
use evolos_elements::{
    flow::At,
    scene::{Button, Look, Scene as AnyScene},
};
use evolos_protocol::UsbDevice;

use crate::{Action, Devices, plugged::draw_card, words::plain};

type Scene<'a> = AnyScene<'a, Action>;

impl Devices {
    /// `None` comes before the first one and means that the old ones no longer
    /// count.
    pub fn unused(&mut self, device: Option<UsbDevice>) {
        match device {
            Some(device) => self.unused.push(device),
            None => self.unused.clear(),
        }
    }

    /// The device that [`Action::Build`] means.
    pub fn without_driver(&self, index: usize) -> Option<&UsbDevice> {
        self.unused.get(index)
    }

    /// Where this device is now, because it can come back at another place.
    pub fn place_of(&self, wanted: &UsbDevice) -> Option<&[u8]> {
        let mut same = self.unused.iter().filter(|it| is_same(it, wanted));
        let first = same.clone().next();
        let same = same.find(|it| it.place == wanted.place).or(first)?;
        Some(&same.place)
    }

    /// The device that the workshop has.
    pub fn in_workshop(&mut self, device: Option<UsbDevice>) {
        self.in_workshop = device;
    }

    pub(crate) fn draw_unused(&self, scene: &mut Scene, at: At, index: usize) -> i32 {
        let device = &self.unused[index];
        let ids = format!("{:04x}:{:04x}", device.vendor, device.product);
        let name = plain(&device.name);
        let title = match name.trim() {
            "" => format!("USB device {ids}"),
            name => name.into(),
        };
        let is_there = |it: &UsbDevice| is_same(it, device);
        let (text, label) = match self.in_workshop.as_ref().is_some_and(is_there) {
            true => ("You began a driver for it.", "Go on"),
            false => ("EvolOS has no driver for it yet.", "Build a driver"),
        };
        let button = Button::new(Some(Action::Build(index)), label, Look::Outlined);
        draw_card(scene, at, &title, &format!("{ids}. {text}"), Some(button))
    }
}

fn is_same(one: &UsbDevice, other: &UsbDevice) -> bool {
    (one.vendor, one.product) == (other.vendor, other.product)
}
