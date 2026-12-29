//! Devices that EvolOS has no driver for, and the ways to one.

use alloc::{format, vec::Vec};
use core::mem;
use evolos_elements::{
    flow::{At, Flow},
    scene::{Button, Look},
    style::RAISED_MORE,
};
use evolos_protocol::UsbDevice;

use super::{DriverState, Scene, listed::AtKept, title};
use crate::{Action, Setup, hardware};

const CAMERA: &str = "This camera is off until you open it.";

impl Setup {
    /// `None` comes before the first one, [`Setup::all_arrived`] after the last.
    pub fn unused(&mut self, device: Option<UsbDevice>) {
        match device {
            Some(device) => self.drivers.arriving.push(device),
            None => self.drivers.arriving.clear(),
        }
    }

    pub fn all_arrived(&mut self) {
        let arrived = mem::take(&mut self.drivers.arriving);
        if self.drivers.unused != arrived {
            self.drivers.unused = arrived;
            self.forget_numbers();
        }
        self.drivers.states.clear();
    }

    pub fn all_unused(&self) -> &[UsbDevice] {
        &self.drivers.unused
    }

    /// The device that [`Action::Build`] means.
    pub fn without_driver(&self, index: usize) -> Option<&UsbDevice> {
        self.drivers.unused.get(index)
    }

    /// The cameras that EvolOS can open, by itself or with a driver of the person.
    pub fn cameras(&self) -> impl Iterator<Item = &UsbDevice> {
        let all = self.drivers.unused.iter().enumerate();
        let mine = all.filter(|(index, _)| self.can_open(*index));
        mine.map(|(_, device)| device)
    }

    fn can_open(&self, index: usize) -> bool {
        let device = &self.drivers.unused[index];
        match self.drivers.states.get(index).copied().flatten() {
            None => device.is_camera(),
            Some(DriverState::Running) => {
                let kept = self.kept_driver(device.ids());
                kept.is_some_and(|kept| kept.is_camera)
            }
            Some(_) => false,
        }
    }

    /// Where this device is now, because it can come back at another place.
    pub fn place_of(&self, wanted: &UsbDevice) -> Option<&[u8]> {
        let mut same = self
            .drivers
            .unused
            .iter()
            .filter(|it| it.ids() == wanted.ids());
        let first = same.clone().next();
        let same = same.find(|it| it.place == wanted.place).or(first)?;
        Some(&same.place)
    }

    /// The device that the workshop has.
    pub fn in_workshop(&mut self, device: Option<UsbDevice>) {
        self.drivers.in_workshop = device;
    }

    /// Whether the driver of the person runs at this place of the report. `None`
    /// if there is no such device.
    pub(crate) fn runs_at(&self, detail: &str) -> Option<bool> {
        let port = detail.rsplit(", ").next()?;
        let mut all = self.drivers.unused.iter();
        let index = all.position(|device| device.port() == port)?;
        let state = self.drivers.states.get(index).copied().flatten();
        Some(state == Some(DriverState::Running))
    }

    /// All devices without a driver of EvolOS. One that was just plugged in
    /// is among the first.
    pub(crate) fn draw_all_unused(&self, scene: &mut Scene, flow: &mut Flow) {
        let all = self.drivers.unused.iter().enumerate();
        let (built_in, at_usb): (Vec<_>, Vec<_>) =
            all.partition(|(_, device)| device.pci.is_some());
        for (heading, devices) in [("Connected by USB", at_usb), (hardware::BUILT_IN, built_in)] {
            if !devices.is_empty() {
                flow.apart(|at| scene.heading(at, 3, heading));
            }
            if heading == hardware::BUILT_IN && !devices.is_empty() && !self.limits_devices() {
                let text = concat!(
                    "Turn on Intel VT-d in the firmware of this PC, if it has it. ",
                    "A driver then reaches only its own device."
                );
                flow.near(|at| scene.note(at, text));
            }
            for (index, _) in devices {
                flow.near(|at| self.draw_unused(scene, at, index));
            }
        }
    }

    fn draw_unused(&self, scene: &mut Scene, at: At, index: usize) -> i32 {
        let device = &self.drivers.unused[index];
        let numbers = device.ids();
        let (title, ids) = title(&device.name, numbers);
        let is_there = |it: &UsbDevice| it.ids() == numbers;
        let is_begun = self.drivers.in_workshop.as_ref().is_some_and(is_there);
        let state = self.drivers.states.get(index).copied().flatten();
        let kept = self.kept_driver(numbers);
        let kept = kept.filter(|_| state.is_some());
        let listed = self.drivers.listed.at_device(index, numbers);
        let text = match state {
            Some(state) => state.text(),
            None if let Some(text) = listed.text => text,
            None if is_begun => "You began a driver for it.",
            None if self.can_open(index) => CAMERA,
            None => "EvolOS has no driver for it yet.",
        };
        let label = match kept {
            _ if is_begun => "Go on",
            Some(kept) if kept.origin.is_none() => "Build again",
            _ => "Build a driver",
        };
        let newer = kept.zip(state);
        let newer = newer.and_then(|(kept, state)| self.drivers.listed.at_kept(index, kept, state));
        let mut buttons = Vec::new();
        if self.can_open(index) {
            let open = Some(Action::OpenCamera(index));
            buttons.push(Button::new(open, "Open camera", Look::Strong));
        }
        buttons.extend(listed.button.filter(|_| state.is_none()));
        if state.is_some_and(DriverState::can_start) {
            let start = Some(Action::StartAgain(index));
            buttons.push(Button::new(start, "Start again", Look::Outlined));
        }
        if is_begun || state.is_some() || !self.can_open(index) {
            let build = Some(Action::Build(index));
            buttons.push(Button::new(build, label, Look::Outlined));
        }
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
        scene.tile(at, RAISED_MORE, &title, &text, &buttons)
    }
}
