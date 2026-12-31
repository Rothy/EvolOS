//! What the view says if a person let Automation run on another EvolOS than the
//! one that manages the devices, see
//! docs/adr/0056-automation-beside-devices.md

use alloc::string::String;
use evolos_elements::{
    content::Tone,
    flow::{At, Flow},
    scene::{Button, Look},
};
use evolos_protocol::{Contact, DevicesState};

use crate::{
    state::{Action, Automation},
    view::Scene,
};

/// Where Automation runs, as device management says. The names are for people.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub enum Runs {
    /// Together with the devices, so nobody has to know that it is a part of its own.
    #[default]
    Here,
    /// On this EvolOS, with the devices of another one.
    With { manager: String, contact: Contact },
    /// On another EvolOS than the one with the devices.
    Elsewhere { on: String, back: Return },
}

/// Whether a person can run Automation on this EvolOS again.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Return {
    Now,
    /// The devices change hands just now, or the stick here would forget it with a
    /// restart.
    NotYet,
    /// Only the computer that keeps the list of devices can change it. `can_change`: the
    /// pages of the devices work here, because it answers.
    OnActive {
        can_change: bool,
    },
}

const ELSEWHERE: &str = "Automation runs on another EvolOS";
/// For a wish that came in the moment in which Automation moved.
pub(crate) const MOVED: &str =
    "Automation runs on another EvolOS now, so nothing happened. Switch this there.";

const NOT_REACHED: &str = "Your devices are not reached, so nothing can be switched here now. Is \
                           the EvolOS that manages them switched on, in the same network, and as \
                           new as this one?";
const NOT_SERVED: &str = "The EvolOS that manages your devices is connected. If your things do not \
                          appear here in a moment, it is older than this one, or it cannot save on \
                          its stick who runs Automation. Until then, switch your things there.";
const NOT_KNOWN: &str = "The EvolOS that manages your devices does not know this one any more, so \
                         nothing can be switched here. Open the unit of your devices, leave it, \
                         and join again.";
const PAIR_THERE: &str = "Pair devices and accept their functions, here or on another computer of \
                          the unit. Their outputs and contacts then appear here.";

/// Why the things of the EvolOS with the devices are missing.
const fn why_missing(contact: Contact) -> &'static str {
    match contact {
        Contact::None | Contact::Lost(_) => NOT_REACHED,
        // They are on their way, or it runs Automation itself.
        Contact::Connected => NOT_SERVED,
        // A person removed this EvolOS from the unit there.
        Contact::Refused => NOT_KNOWN,
    }
}

impl Return {
    const fn text(self) -> &'static str {
        match self {
            Return::Now => {
                "See and switch your things there. If it is broken or switched off, run Automation \
                 here again."
            }
            Return::NotYet => {
                "See and switch your things there. Automation cannot run here again right now. If \
                 this stays for more than a minute, this EvolOS cannot save it on its stick."
            }
            Return::OnActive { can_change: true } => {
                "See and switch your things there, or open the page of a device here. To change \
                 where it runs, open the unit on the computer that keeps your list."
            }
            Return::OnActive { can_change: false } => {
                "See and switch your things there. To change where it runs, open the unit on the \
                 computer that keeps your list."
            }
        }
    }
}

impl Automation {
    /// Whether the separation explains why nothing can be switched here.
    pub(crate) fn is_apart(&self) -> bool {
        match self.runs {
            Runs::Here => false,
            Runs::With { .. } => {
                let has_nothing = self.devices == DevicesState::Active && self.things.is_empty();
                self.devices == DevicesState::Missing || has_nothing
            }
            Runs::Elsewhere { .. } => self.devices == DevicesState::Passive,
        }
    }

    /// In place of the list.
    pub(crate) fn draw_nothing_apart(&self, scene: &mut Scene, at: At) -> i32 {
        let (title, text) = match self.runs {
            Runs::Here => return 0,
            Runs::With { .. } if self.devices == DevicesState::Active => {
                ("Nothing to show yet", PAIR_THERE)
            }
            Runs::With { contact, .. } => ("Waiting for your devices", why_missing(contact)),
            Runs::Elsewhere { back, .. } => (ELSEWHERE, back.text()),
        };
        let mut flow = Flow::new(at);
        flow.add(|at| scene.empty(at, title, text, &[]));
        flow.add(|at| self.draw_other(scene, at));
        flow.height()
    }

    /// Above the list.
    pub(crate) fn draw_apart(&self, scene: &mut Scene, at: At) -> i32 {
        let (tone, title, text) = match self.runs {
            Runs::Here => return 0,
            Runs::With { contact, .. } => (Tone::Warning, "", why_missing(contact)),
            Runs::Elsewhere { back, .. } => (Tone::Info, ELSEWHERE, back.text()),
        };
        let mut flow = Flow::new(at);
        flow.add(|at| scene.alert(at, tone, title, text));
        flow.add(|at| self.draw_other(scene, at));
        flow.height()
    }

    /// The name of the other EvolOS, and the way out.
    fn draw_other(&self, scene: &mut Scene, at: At) -> i32 {
        let (fact, way) = match &self.runs {
            Runs::Here => return 0,
            Runs::With { manager, contact } => {
                let is_missing = self.devices == DevicesState::Missing;
                let is_refused = is_missing && *contact == Contact::Refused;
                // Then nothing is shown because nobody has paired or accepted anything.
                let has_devices = self.devices == DevicesState::Active;
                let shows = is_refused || has_devices;
                let way = shows.then_some((Action::ShowDevices, "Show devices"));
                (("Managed by", manager.as_str()), way)
            }
            Runs::Elsewhere { on, back } => {
                let way = match back {
                    Return::Now => Some((Action::RunHere, "Run it here")),
                    Return::NotYet => None,
                    Return::OnActive { .. } => Some((Action::ShowDevices, "Show devices")),
                };
                (("Runs on", on.as_str()), way)
            }
        };
        let button = way.map(|(action, label)| Button::new(Some(action), label, Look::Outlined));
        let mut flow = Flow::new(at);
        flow.add(|at| scene.facts(at, &[fact]));
        flow.add(|at| scene.buttons(at, button.as_slice()));
        flow.height()
    }
}
