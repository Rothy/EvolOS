//! Whether a device gets new firmware, and how far that is.

use alloc::{format, string::String};
use evolos_elements::{
    content::Tone,
    flow::{At, Flow},
    scene::{Button, Look, Scene as AnyScene},
    select::Choice,
    style::{AMBER, LIVING},
};
use evolos_protocol::{DevicesRequest, Update, UpdateWait, Updates};

use crate::{Action, Devices, explain, state::Device};

const CHOICES: [(Updates, &str); 3] = [
    (Updates::Never, "Never"),
    (Updates::Manual, "When I say so"),
    (Updates::Automatic, "By itself"),
];

pub(crate) fn name(updates: Updates) -> &'static str {
    let choice = CHOICES.iter().find(|(one, _)| *one == updates);
    choice.map_or("", |(_, name)| name)
}

const fn about(updates: Updates) -> &'static str {
    match updates {
        Updates::Never => "EvolOS sends no new firmware to this device.",
        Updates::Manual => "EvolOS shows you when there is new firmware, and you start it.",
        Updates::Automatic => {
            "EvolOS installs new firmware while everything on the device is off. One device tries \
             it for an hour before others get it."
        }
    }
}

/// What the list says in place of the usual state.
pub(crate) const fn state(update: &Update) -> Option<(&'static str, u32)> {
    match update {
        Update::Nothing | Update::Ready { .. } => None,
        Update::Queued { .. } => Some(("Gets new firmware soon", LIVING)),
        Update::Sending { .. } => Some(("Gets new firmware", LIVING)),
        Update::Starting { .. } => Some(("Starts with new firmware", LIVING)),
        Update::Away { .. } => Some(("Not back since the update", AMBER)),
        Update::WentBack { .. } => Some(("The update did not work", AMBER)),
        Update::Failed { .. } => Some(("The update is not installed", AMBER)),
    }
}

/// Whether a person has to look at it.
pub(crate) const fn needs_you(update: &Update) -> bool {
    matches!(
        update,
        Update::Away { .. } | Update::WentBack { .. } | Update::Failed { .. }
    )
}

/// Where the newest firmware comes from.
pub(crate) enum Stick {
    Here,
    /// The one of the computer with this name, which keeps the list.
    Of(Option<String>),
}

impl Stick {
    fn has_nothing(&self) -> String {
        match self {
            Stick::Here => "There is no newer firmware on the stick.".into(),
            Stick::Of(Some(name)) => {
                format!("There is no newer firmware on the stick of {name}.")
            }
            Stick::Of(None) => {
                "There is no newer firmware on the stick of the computer that keeps your list."
                    .into()
            }
        }
    }
}

/// How far it is, in whole sentences.
fn text(update: &Update, stick: &Stick) -> (Tone, String) {
    match update {
        Update::Nothing => (Tone::Info, stick.has_nothing()),
        Update::Ready { version, waits } => {
            let text = match waits {
                None => format!("Firmware {version} is ready."),
                Some(UpdateWait::Allowed) => format!(
                    "Firmware {version} is ready. Turn on \"Change the setup\" for this device, so that \
                     EvolOS can install it."
                ),
                Some(UpdateWait::Reached) => {
                    format!("Firmware {version} is ready and waits until the device is connected.")
                }
                Some(UpdateWait::SwitchedOff) => format!(
                    "Firmware {version} is ready and waits until everything on the device is off."
                ),
                Some(UpdateWait::Unseen) => format!(
                    "Firmware {version} is ready, but EvolOS cannot see whether something is \
                     switched on there. Accept the functions of the device and turn on \
                     \"Observe\"."
                ),
                Some(UpdateWait::Proven) => {
                    format!("Firmware {version} is ready. Another device tries it first.")
                }
                Some(UpdateWait::Person) => format!(
                    "Firmware {version} did not work on another device, so EvolOS does not \
                     install it here by itself."
                ),
            };
            (Tone::Info, text)
        }
        Update::Queued { version } => (
            Tone::Info,
            format!("Firmware {version} follows as soon as another device is done."),
        ),
        Update::Sending { version, percent } => (
            Tone::Info,
            format!("Firmware {version} is on its way: {percent} percent."),
        ),
        Update::Starting { version } => (
            Tone::Info,
            format!(
                "The device starts with firmware {version}. If that does not work, it goes back \
                 to the old one by itself, after five minutes at most."
            ),
        ),
        Update::Away { version } => (
            Tone::Warning,
            format!(
                "The device has not come back since it got firmware {version}. Is it switched on?"
            ),
        ),
        Update::WentBack { version } => (
            Tone::Warning,
            format!(
                "Firmware {version} did not work here, so the device went back to its old one. \
                 EvolOS does not try this version again by itself."
            ),
        ),
        Update::Failed { version, problem } => {
            let why = explain(problem);
            (
                Tone::Warning,
                format!("Firmware {version} was not installed. {why}"),
            )
        }
    }
}

/// The version that a person can install now, and what the button says.
pub(crate) fn offer(device: &Device) -> Option<String> {
    let info = &device.info;
    if !info.is_connected || !info.rights.develop {
        return None;
    }
    match &info.update {
        Update::Ready { version, .. } => Some(format!("Install {version}")),
        Update::WentBack { version } | Update::Failed { version, .. } => {
            Some(format!("Try {version} again"))
        }
        _ => None,
    }
}

pub(crate) fn draw(
    scene: &mut AnyScene<'_, Action>,
    at: At,
    device: &Device,
    stick: &Stick,
) -> i32 {
    let info = &device.info;
    let mut flow = Flow::new(at);
    flow.add(|at| scene.heading(at, 3, "New firmware"));
    let choices = CHOICES.map(|(one, name)| Choice::new(name, Some(Action::Updates(one))));
    let chosen = CHOICES.iter().position(|(one, _)| *one == info.updates);
    flow.add(|at| scene.segments(at, "", &choices, chosen));
    flow.near(|at| scene.note(at, about(info.updates)));
    if info.updates != Updates::Never || info.update != Update::Nothing {
        match text(&info.update, stick) {
            (Tone::Warning, text) => flow.add(|at| scene.alert(at, Tone::Warning, "", &text)),
            (_, text) => flow.add(|at| scene.body(at, &text)),
        }
    }
    let waits_for_nobody = matches!(
        info.update,
        Update::Ready {
            waits: None | Some(UpdateWait::Person),
            ..
        }
    );
    if waits_for_nobody && !info.rights.develop {
        let text = "Turn on \"Change the setup\" for this device to install it.";
        flow.near(|at| scene.note(at, text));
    } else if waits_for_nobody && !info.is_connected {
        let text = "You can install it while the device is connected.";
        flow.near(|at| scene.note(at, text));
    }
    if let Some(label) = offer(device) {
        flow.add(|at| {
            let button = Button::new(Some(Action::Install), &label, Look::Strong);
            scene.buttons(at, &[button])
        });
    }
    flow.height()
}

impl Devices {
    pub(crate) fn choose_updates(&mut self, updates: Updates) {
        if let Some(device) = self.current().map(|device| device.info.key) {
            self.effects
                .push(DevicesRequest::Updates { device, updates });
        }
    }

    pub(crate) fn install(&mut self) {
        let device = self.current().filter(|device| offer(device).is_some());
        if let Some(device) = device.map(|device| device.info.key) {
            let id = self.wait_for(device);
            self.effects.push(DevicesRequest::Update { id, device });
        }
    }
}
