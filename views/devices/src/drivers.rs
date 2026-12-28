//! The drivers that a person keeps. The program around the view runs
//! them and says how they are.

use alloc::{format, string::String, vec::Vec};
use evolos_elements::{
    flow::{At, Flow},
    scene::{Button, Look, Scene as AnyScene},
};
use evolos_protocol::{ListedDriver, TriedDevice, UsbDevice};

use crate::{Action, Devices, plugged::draw_card, state::Question, words::plain};

type Scene<'a> = AnyScene<'a, Action>;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DriverState {
    Starting,
    Running,
    /// The workshop tries a new version with the device.
    OnTrial,
    Ended,
    Failed,
    /// There is no cell left for it.
    Waiting,
}

/// Where a driver from the signed list comes from.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Origin {
    pub publisher: String,
    pub version: u32,
}

impl Origin {
    pub fn is_older_than(&self, listed: &ListedDriver) -> bool {
        self.publisher == listed.publisher && self.version < listed.version
    }
}

/// A driver that a person built or loaded, and that EvolOS keeps.
pub struct KeptDriver {
    pub device: TriedDevice,
    /// `None` if the person built it.
    pub origin: Option<Origin>,
    /// How far it is on its way to everybody.
    pub note: Option<String>,
    /// The label of the button, if it can be shared now.
    pub share: Option<&'static str>,
}

impl KeptDriver {
    /// What a person can do with it besides building it again.
    pub(crate) fn share_and_remove<'a>(&self) -> impl Iterator<Item = Button<'a, Action>> {
        let (vendor, product) = (self.device.vendor, self.device.product);
        let share = Some(Action::ShareDriver(vendor, product));
        let share = self
            .share
            .map(|label| Button::new(share, label, Look::Quiet));
        let remove = Some(Action::RemoveDriver(vendor, product));
        let remove = Button::new(remove, "Remove", Look::Quiet);
        share.into_iter().chain([remove])
    }

    pub(crate) fn with_note(&self, text: String) -> String {
        let text = match &self.origin {
            Some(Origin { publisher, version }) => {
                format!("{text} It is version {version} from {}.", plain(publisher))
            }
            None => text,
        };
        match &self.note {
            Some(note) => format!("{text} {note}."),
            None => text,
        }
    }
}

impl DriverState {
    pub(crate) const fn text(self) -> &'static str {
        match self {
            DriverState::Starting => "Your driver starts.",
            DriverState::Running => "Your driver runs.",
            DriverState::OnTrial => "You are trying a new version of your driver.",
            DriverState::Ended => "Your driver has ended.",
            DriverState::Failed => "Your driver crashed.",
            DriverState::Waiting => "Your driver waits, because others use all the cells for it.",
        }
    }

    pub(crate) const fn can_start(self) -> bool {
        matches!(self, DriverState::Ended | DriverState::Failed)
    }
}

impl Devices {
    /// All drivers that the person keeps, and for each device of
    /// [`Devices::all_unused`] how its driver is.
    pub fn show_drivers(&mut self, kept: Vec<KeptDriver>, states: Vec<Option<DriverState>>) {
        self.kept = kept;
        self.states = states;
        if let Some(Question::RemoveDriver(vendor, product)) = self.question
            && self.kept_driver(vendor, product).is_none()
        {
            self.close_dialog();
        }
        self.check_load_question();
    }

    /// The driver that the person agreed to remove.
    pub fn take_removed(&mut self) -> Option<(u16, u16)> {
        self.removed.take()
    }

    /// The driver that the person wants to share. The program asks what is needed.
    pub fn take_shared(&mut self) -> Option<(u16, u16)> {
        self.shared.take()
    }

    pub(crate) fn kept_driver(&self, vendor: u16, product: u16) -> Option<&KeptDriver> {
        let mut kept = self.kept.iter();
        kept.find(|it| (it.device.vendor, it.device.product) == (vendor, product))
    }

    fn kept_alone(&self) -> impl Iterator<Item = &KeptDriver> {
        let is_there = |kept: &KeptDriver| {
            let ids = (kept.device.vendor, kept.device.product);
            let mut unused = self.unused.iter();
            unused.any(|it: &UsbDevice| (it.vendor, it.product) == ids)
        };
        self.kept.iter().filter(move |kept| !is_there(kept))
    }

    pub(crate) fn has_kept_alone(&self) -> bool {
        self.kept_alone().next().is_some()
    }

    /// The drivers whose device is not connected.
    pub(crate) fn draw_kept(&self, scene: &mut Scene, at: At) -> i32 {
        if !self.has_kept_alone() {
            return 0;
        }
        let mut flow = Flow::new(at);
        flow.add(|at| scene.heading(at, 3, "Your drivers"));
        for kept in self.kept_alone() {
            let device = &kept.device;
            let (title, ids) = title(&device.name, device.vendor, device.product);
            let text = format!("{ids}. It starts when you plug in the device.");
            let buttons: Vec<_> = kept.share_and_remove().collect();
            flow.near(|at| draw_card(scene, at, &title, &kept.with_note(text), &buttons));
        }
        flow.height()
    }

    pub(crate) fn remove_driver_text(&self, vendor: u16, product: u16) -> (String, String) {
        let kept = self.kept_driver(vendor, product);
        let name = kept.map(|it| it.device.name.as_str());
        let (name, _) = title(name.unwrap_or_default(), vendor, product);
        (
            format!("Remove the driver for {name}?"),
            match kept.is_some_and(|it| it.origin.is_some()) {
                true => {
                    "EvolOS ends it and deletes its program. You can load it again from the list."
                }
                false => {
                    "EvolOS ends it and deletes its program. You can build a new one at any time."
                }
            }
            .into(),
        )
    }
}

/// A device can come without a name. The numbers are always there.
pub(crate) fn title(name: &str, vendor: u16, product: u16) -> (String, String) {
    let ids = format!("{vendor:04x}:{product:04x}");
    let name = plain(name);
    let title = match name.trim() {
        "" => format!("USB device {ids}"),
        name => name.into(),
    };
    (title, ids)
}
