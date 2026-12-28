//! USB devices that EvolOS has no driver for, and the ways to one.

use alloc::{format, vec::Vec};
use core::mem;
use evolos_elements::{
    flow::At,
    scene::{Button, Look, Scene as AnyScene},
};
use evolos_protocol::UsbDevice;

use crate::{
    Action, Devices,
    drivers::{DriverState, title},
    listed::AtKept,
    plugged::draw_card,
};

type Scene<'a> = AnyScene<'a, Action>;

impl Devices {
    /// `None` comes before the first one, [`Devices::all_arrived`] after the last.
    pub fn unused(&mut self, device: Option<UsbDevice>) {
        match device {
            Some(device) => self.arriving.push(device),
            None => self.arriving.clear(),
        }
    }

    pub fn all_arrived(&mut self) {
        self.unused = mem::take(&mut self.arriving);
        self.states.clear();
    }

    pub fn all_unused(&self) -> &[UsbDevice] {
        &self.unused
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
        let (vendor, product) = (device.vendor, device.product);
        let (title, ids) = title(&device.name, vendor, product);
        let is_there = |it: &UsbDevice| is_same(it, device);
        let is_begun = self.in_workshop.as_ref().is_some_and(is_there);
        let state = self.states.get(index).copied().flatten();
        let kept = self.kept_driver(vendor, product);
        let kept = kept.filter(|_| state.is_some());
        let listed = self.listed.at_device(index, (vendor, product));
        let text = match state {
            Some(state) => state.text(),
            None if let Some(text) = listed.text => text,
            None if is_begun => "You began a driver for it.",
            None => "EvolOS has no driver for it yet.",
        };
        let label = match kept {
            _ if is_begun => "Go on",
            Some(kept) if kept.origin.is_none() => "Build again",
            _ => "Build a driver",
        };
        let newer = kept.zip(state);
        let newer = newer.and_then(|(kept, state)| self.listed.at_kept(index, kept, state));
        let mut buttons = Vec::new();
        buttons.extend(listed.button.filter(|_| state.is_none()));
        if state.is_some_and(DriverState::can_start) {
            let start = Some(Action::StartAgain(index));
            buttons.push(Button::new(start, "Start again", Look::Outlined));
        }
        buttons.push(Button::new(
            Some(Action::Build(index)),
            label,
            Look::Outlined,
        ));
        let mut text = format!("{ids}. {text}");
        if let Some(kept) = kept {
            buttons.extend(kept.share_and_remove());
            text = match newer {
                Some(AtKept::Instead(newer)) => format!("{ids}. {newer}"),
                Some(AtKept::Also(newer, button)) => {
                    buttons.splice(0..0, button);
                    format!("{} {newer}", kept.with_note(text))
                }
                None => kept.with_note(text),
            };
        }
        draw_card(scene, at, &title, &text, &buttons)
    }
}

fn is_same(one: &UsbDevice, other: &UsbDevice) -> bool {
    (one.vendor, one.product) == (other.vendor, other.product)
}
