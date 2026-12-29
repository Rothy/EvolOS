//! The camera of this computer. It is on only while a person sees its picture:
//! docs/adr/0063-cameras.md

use alloc::{
    string::{String, ToString},
    vec::Vec,
};
use evolos_actions::{about_camera, names_camera};
use evolos_elements::style::{AMBER, LIVING, MUTED};
use evolos_protocol::{Step, UsbDevice};
use evolos_setup::Section;

use crate::{
    app::{App, View},
    hosted::Hosted,
    made::{Open, Origin},
};

const NONE: &str = "EvolOS finds no USB camera. Plug one in, then write this again.";
const OFF: &str = "The camera is off.";

const IS_ON: View = View::Made(Origin::Camera);

impl App {
    /// The person wrote nothing but an order for the camera.
    pub(crate) fn order_camera(&mut self, is_on: bool) {
        if is_on && !self.has_camera() {
            self.hint = Some((NONE.into(), true));
            return;
        }
        self.editor.clear();
        if is_on {
            self.show_camera();
        } else {
            if self.view == IS_ON {
                self.leave_view();
            }
            self.hint = Some((OFF.into(), false));
        }
    }

    pub(crate) fn has_camera(&self) -> bool {
        let mut all = self.setup.all_unused().iter();
        all.any(UsbDevice::is_camera) || self.setup.cameras().next().is_some()
    }

    /// With several cameras, or with a driver of their own, the person chooses.
    pub(crate) fn show_camera(&mut self) {
        let cameras: Vec<&UsbDevice> = self.setup.cameras().collect();
        match cameras[..] {
            [] if !self.has_camera() => self.hint = Some((NONE.into(), true)),
            [camera] => self.open_camera(camera.clone()),
            _ => self.open(Section::Hardware),
        }
    }

    pub(crate) fn open_camera(&mut self, camera: UsbDevice) {
        let works = |open: &Open| open.origin == Origin::Camera && open.notice().is_none();
        let is_shown = self.view == IS_ON && self.camera.as_ref() == Some(&camera);
        if is_shown && self.open.last().is_some_and(works) {
            return;
        }
        self.camera = Some(camera);
        self.start_camera();
    }

    /// In new cells, whatever became of the last ones.
    pub(crate) fn start_camera(&mut self) {
        self.close_camera();
        self.open_from(Origin::Camera);
    }

    /// Whether the person looks at what the driver on trial shows.
    pub(crate) fn is_trying_camera(&self) -> bool {
        let tried = self.workshop.device().ids();
        let is_tried = self.camera.as_ref().is_some_and(|it| it.ids() == tried);
        self.view == IS_ON && self.workshop.step() == Step::Runs && is_tried
    }

    /// Then its cells end, and nobody has the picture any more.
    pub(crate) fn close_camera(&mut self) {
        self.open.retain(|open| open.origin != Origin::Camera);
    }

    pub(crate) fn camera_view(&self) -> Option<Hosted> {
        let name = self.camera.as_ref()?.name.trim();
        let name = if name.is_empty() { "Camera" } else { name };
        Some(Hosted::camera(name))
    }

    /// Where the camera is now, because it can come back at another place.
    pub(crate) fn place_of_camera(&self) -> Vec<u8> {
        let place = |camera| self.setup.place_of(camera).unwrap_or(&camera.place);
        self.camera.as_ref().map(place).unwrap_or_default().to_vec()
    }

    /// What the header says about it.
    pub(crate) fn state_of_camera(&self) -> (String, u32) {
        let view = self.open.last().map(|open| &open.content);
        let (text, color) = match view {
            Some(view) if view.is_over() || !view.problem.is_empty() => (OFF, AMBER),
            Some(view) if view.has_picture() => {
                ("The camera is on. Nothing is stored or sent.", LIVING)
            }
            _ => ("The camera starts.", MUTED),
        };
        (text.to_string(), color)
    }

    /// What a model should know about it before this question. A small one hears
    /// of it only when the question is about it.
    pub(crate) fn camera_facts(&self, question: &str) -> Option<String> {
        let is_wanted = self.setup.models.writer.is_some() || names_camera(question);
        (is_wanted && self.has_camera()).then(about_camera)
    }
}

#[cfg(test)]
mod tests;
