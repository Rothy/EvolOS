//! What is connected to this PC, and how a device at USB becomes a paired one.

use alloc::{
    format,
    string::{String, ToString},
};
use core::mem::take;
use evolos_device::{MAX_NAME, PublicKey};
use evolos_elements::{
    editor::Editor,
    field::Field as TextField,
    flow::{At, Flow},
    icon::Icon,
    scene::{Button, Look, Scene as AnyScene},
    style::RAISED,
};
use evolos_protocol::{
    DevicesEvent, DevicesRequest, PairWifi, PairingProblem, PairingStep, Plugged, PluggedState,
};

use crate::{
    Action, Devices, Field,
    setup::{Draft, is_name},
    state::{Device, Question},
    words::{explain, network, plain},
};

type Scene<'a> = AnyScene<'a, Action>;

const NAMELESS: &str = "New device";

/// For [`PairingProblem::Away`] after a [`DevicesEvent::Pairing`] with the same number.
pub const READY_WITHOUT_LIST: &str = "The device is ready, but the computer that keeps your list \
                                      does not answer. Plug it in again later. It keeps its Wi-Fi.";

/// What a person does and what the service says about it.
impl Devices {
    pub(crate) fn plug(&mut self, plugged: Plugged) {
        let mut all = self.plugged.iter_mut();
        match all.find(|one| one.port == plugged.port) {
            Some(old) => *old = plugged,
            None => self.plugged.push(plugged),
        }
    }

    pub(crate) fn unplug(&mut self, port: u32) {
        self.plugged.retain(|one| one.port != port);
        self.paired.retain(|&(one, _)| one != port);
        // While it is being paired, the service tells how that ended.
        if self.question == Some(Question::Pair(port)) && self.draft.saving.is_none() {
            self.close_dialog();
        }
    }

    pub(crate) fn ask_pair(&mut self, port: u32) {
        let mut all = self.plugged.iter();
        let Some(one) = all.find(|one| one.port == port) else {
            return;
        };
        let PluggedState::Embedded { .. } = &one.state else {
            return;
        };
        let name = String::from(own_name(&one.state));
        self.draft = Draft::default();
        self.draft.name.set(&name);
        self.ask(Question::Pair(port));
        self.focus = Some(Action::Write(Field::Name));
    }

    pub(crate) fn save_pair(&mut self, port: u32) -> Result<(), String> {
        let name = String::from(self.draft.name.text().trim());
        if !is_name(&name) {
            return Err(format!(
                "Give it a name with up to {MAX_NAME} letters, digits, spaces, - and _."
            ));
        }
        let is_without = self.draft.network.text().is_empty() && self.draft.password.is_blank();
        let wifi = if is_without {
            PairWifi::Keep
        } else {
            PairWifi::Typed(self.draft.access()?)
        };
        let id = self.next_number();
        self.draft.saving = Some(id);
        self.effects.push(DevicesRequest::Pair {
            id,
            port,
            name: Some(name),
            wifi,
            // A person looks at the functions on its page.
            met: None,
        });
        Ok(())
    }

    /// Returns whether the event was about the pairing that the dialog shows.
    pub(crate) fn pairing(&mut self, event: DevicesEvent) -> bool {
        let (DevicesEvent::Pairing { id, .. }
        | DevicesEvent::Paired { id, .. }
        | DevicesEvent::NotPaired { id, .. }) = event
        else {
            return false;
        };
        if self.draft.saving != Some(id) {
            return false;
        }
        match event {
            DevicesEvent::Pairing { step, .. } => self.draft.step = step_text(step),
            DevicesEvent::Paired { device, .. } => {
                self.draft.saving = None;
                if let Some(Question::Pair(port)) = self.question {
                    self.note_paired(port, device);
                }
                self.close_dialog();
                // Now a person decides what EvolOS may do there.
                self.act(Action::Open(device));
            }
            DevicesEvent::NotPaired { problem, .. } => {
                self.draft.saving = None;
                let had_step = !take(&mut self.draft.step).is_empty();
                self.draft.problem = match problem {
                    PairingProblem::Away if had_step => READY_WITHOUT_LIST.into(),
                    PairingProblem::Away if let Some(reason) = self.lasting_reason() => {
                        reason.into()
                    }
                    problem => not_paired(&problem),
                };
            }
            _ => {}
        }
        true
    }

    /// The port of the dialog that waits for the pairing with this number.
    pub fn port_of_pairing(&self, id: u32) -> Option<u32> {
        match self.question {
            Some(Question::Pair(port)) if self.draft.saving == Some(id) => Some(port),
            _ => None,
        }
    }

    /// Closes the dialog for this port if nobody has written anything in it yet.
    pub fn leave_empty_pairing(&mut self, port: u32) {
        let mut all = self.plugged.iter();
        let one = all.find(|one| one.port == port);
        let own = one.map(|one| own_name(&one.state)).unwrap_or_default();
        let draft = &self.draft;
        let is_empty = draft.network.is_blank() && draft.password.is_blank();
        let is_empty = is_empty && draft.saving.is_none() && draft.name.text() == own;
        if is_empty && self.question == Some(Question::Pair(port)) {
            self.close_dialog();
        }
    }

    /// The device at this port was paired outside of this view.
    pub fn note_paired(&mut self, port: u32, device: PublicKey) {
        self.paired.retain(|&(one, _)| one != port);
        self.paired.push((port, device));
    }

    /// Whether there is anything to see: a paired device, or something at USB.
    pub fn has_any(&self) -> bool {
        self.unit.is_some() || !self.is_empty() || !self.plugged.is_empty()
    }
}

/// What the device calls itself, if the list could take that.
fn own_name(state: &PluggedState) -> &str {
    match state {
        PluggedState::Embedded { name, .. } if is_name(name) => name,
        _ => "",
    }
}

const fn step_text(step: PairingStep) -> &'static str {
    match step {
        PairingStep::Asking => "Asking the device",
        PairingStep::Joining => "The device joins the Wi-Fi",
        PairingStep::Exchanging => "Exchanging the keys",
    }
}

/// Why a device at the cable did not get into the list or into its Wi-Fi. See also
/// [`READY_WITHOUT_LIST`].
pub fn not_paired(problem: &PairingProblem) -> String {
    match problem {
        PairingProblem::Unplugged => "The device is not connected any more.".into(),
        PairingProblem::Silent => {
            "The device does not answer. Unplug it and plug it in again.".into()
        }
        PairingProblem::OtherVersion => {
            "The firmware of the device does not fit this version of EvolOS.".into()
        }
        PairingProblem::NoNetwork => {
            "The device is not in a Wi-Fi. Write the name and the password of yours.".into()
        }
        PairingProblem::Network(problem) => {
            format!("The Wi-Fi did not work, {}.", network(*problem))
        }
        PairingProblem::Refused(refusal) => {
            explain(&evolos_protocol::DeviceProblem::Refused(refusal.clone()))
        }
        PairingProblem::Nonsense => "The device answered something that makes no sense.".into(),
        PairingProblem::NoKey => {
            "This EvolOS has no key. The PC offers no secure random numbers, or the saved \
             list of devices cannot be read."
                .into()
        }
        PairingProblem::Busy => "The device is in use. Try again in a moment.".into(),
        PairingProblem::Name => "Another device has this name.".into(),
        PairingProblem::Full => "There is no room for another device.".into(),
        PairingProblem::Passive => {
            "Another computer looks after your devices. Pair the device there.".into()
        }
        PairingProblem::NoPassword => {
            "EvolOS does not know the password of this Wi-Fi. Open your keys, or type it.".into()
        }
        PairingProblem::BesideInput => {
            "Plug the device into a port of its own. Then EvolOS can give it your Wi-Fi.".into()
        }
        PairingProblem::Changed => {
            "Something about the device is different now. Look at it again.".into()
        }
        PairingProblem::OldFirmware => {
            "The device is in another Wi-Fi. It needs newer firmware before it can change that."
                .into()
        }
        PairingProblem::Away => {
            "The computer that keeps the list of your devices does not answer. Switch it on, or \
             plug the device in there."
                .into()
        }
    }
}

/// How it looks.
impl Devices {
    /// Everything at this PC, above the list.
    pub(crate) fn draw_plugged(&self, scene: &mut Scene, at: At) -> i32 {
        let mut flow = Flow::new(at);
        if !self.plugged.is_empty() {
            flow.add(|at| scene.heading(at, 3, "Connected by USB"));
        }
        for one in &self.plugged {
            let device = self.paired_at(one.port);
            flow.near(|at| draw_one(scene, at, one, device));
        }
        flow.height()
    }

    /// The only port with this button, or why there is none.
    pub(crate) fn only_port(&self, pairs: bool) -> Result<u32, String> {
        let has_button = |one: &&Plugged| match plug_button(one, self.paired_at(one.port)) {
            Some((Action::AskPair(_), ..)) => pairs,
            Some((Action::Look(_), ..)) => !pairs,
            _ => false,
        };
        let mut all = self.plugged.iter().filter(has_button);
        let Some(one) = all.next() else {
            return Err(match pairs {
                true => "No device with EvolOS Embedded waits at USB.".into(),
                false => "No device that EvolOS could look at waits at USB.".into(),
            });
        };
        match all.next() {
            Some(_) => Err("There are several at USB. Choose one in the list of devices.".into()),
            None => Ok(one.port),
        }
    }

    /// The device at this port, unless a person removed it from the list.
    fn paired_at(&self, port: u32) -> Option<&Device> {
        let (_, key) = self.paired.iter().find(|&&(one, _)| one == port)?;
        self.all.iter().find(|device| device.info.key == *key)
    }
}

/// What a person can do with it, with the label and the look of the button.
fn plug_button(one: &Plugged, device: Option<&Device>) -> Option<(Action, &'static str, Look)> {
    let look = |label| Some((Action::Look(one.port), label, Look::Outlined));
    match &one.state {
        PluggedState::Waiting => look("Find out"),
        PluggedState::Silent | PluggedState::Failed | PluggedState::Board(_) => look("Look again"),
        PluggedState::Embedded { .. } => Some(match device {
            Some(device) if device.info.is_connected => {
                (Action::Open(device.info.key), "Open", Look::Outlined)
            }
            Some(_) => (Action::AskPair(one.port), "Another Wi-Fi", Look::Outlined),
            None => (Action::AskPair(one.port), "Pair", Look::Strong),
        }),
        PluggedState::Looking | PluggedState::Unsupported(_) | PluggedState::OtherVersion => None,
    }
}

fn draw_one(scene: &mut Scene, at: At, one: &Plugged, device: Option<&Device>) -> i32 {
    let (title, text) = match device {
        Some(device) if device.info.is_connected => (
            plain(&device.info.name),
            "Paired. You can unplug it and use it over your network.".into(),
        ),
        Some(device) => (
            plain(&device.info.name),
            "Paired. EvolOS does not reach it over your network.".into(),
        ),
        None => describe(one),
    };
    let button = plug_button(one, device).map(|(action, label, look)| {
        let button = Button::new(Some(action), label, look);
        match look {
            Look::Strong => button.icon(Icon::Plus),
            _ => button,
        }
    });
    scene.tile(at, RAISED, &title, &text, button.as_slice())
}

/// A title and what a person can do. The names are from the device.
fn describe(one: &Plugged) -> (String, String) {
    let usb = match plain(&one.name) {
        name if name.trim().is_empty() => "USB device".into(),
        name => name,
    };
    match &one.state {
        PluggedState::Waiting => (
            usb,
            "EvolOS does not know what it is. Finding out can restart it, so do this only if no \
             machine is working with it."
                .into(),
        ),
        PluggedState::Looking => (usb, "Finding out what it is.".into()),
        PluggedState::Unsupported(what) => (usb, plain(what)),
        PluggedState::Embedded {
            name,
            chip,
            firmware,
            ..
        } => {
            let name = plain(name);
            let title = if name.is_empty() {
                NAMELESS.into()
            } else {
                name
            };
            let (chip, firmware) = (plain(chip), plain(firmware));
            (title, format!("EvolOS Embedded {firmware} on {chip}"))
        }
        PluggedState::OtherVersion => (
            usb,
            "Its EvolOS Embedded does not fit this version of EvolOS. Install a newer one from \
             another PC."
                .into(),
        ),
        PluggedState::Board(board) => {
            let chip = plain(&board.chip);
            let title = if chip.is_empty() { usb } else { chip };
            let text = if board.is_supported {
                "It fits EvolOS Embedded, but has another firmware. Install EvolOS Embedded from \
                 another PC, then you can pair it here."
            } else {
                "EvolOS Embedded does not run on this chip."
            };
            (title, text.to_string())
        }
        PluggedState::Silent => (
            usb,
            "It does not answer. Some boards need a finger on the button BOOT while you plug them \
             in."
            .into(),
        ),
        PluggedState::Failed => (usb, "The connection does not work.".into()),
    }
}

/// What the dialog for pairing asks.
pub(crate) fn draw_pair(scene: &mut Scene, at: At, draft: &mut Draft, has_unit: bool) -> i32 {
    let mut flow = Flow::new(at);
    if draft.saving.is_some() {
        let step = if draft.step.is_empty() {
            step_text(PairingStep::Asking)
        } else {
            draft.step
        };
        flow.add(|at| scene.body(at, step));
        flow.near(|at| scene.note(at, "Leave the cable where it is. This can take a minute."));
        return flow.height();
    }
    let text = if has_unit {
        "The device then belongs to your unit and takes new firmware from it. After that, it needs \
         the cable only for power."
    } else {
        "The device then belongs to this EvolOS and takes new firmware from it. After that, it \
         needs the cable only for power."
    };
    flow.add(|at| scene.body(at, text));
    flow.add(|at| {
        field(
            scene,
            at,
            "Name",
            "For example: Balcony",
            &mut draft.name,
            Field::Name,
        )
    });
    let network = &mut draft.network;
    let hint = "Empty to keep the one it has";
    flow.add(|at| field(scene, at, "Your Wi-Fi", hint, network, Field::Network));
    let password = &mut draft.password;
    flow.add(|at| {
        field(
            scene,
            at,
            "Password of the Wi-Fi",
            "",
            password,
            Field::Password,
        )
    });
    let text = "The device keeps it, EvolOS does not. Both have to be in the same home network.";
    flow.near(|at| scene.note(at, text));
    flow.height()
}

fn field(
    scene: &mut Scene,
    at: At,
    label: &str,
    placeholder: &str,
    editor: &mut Editor,
    name: Field,
) -> i32 {
    let field = TextField {
        label,
        placeholder,
        error: "",
    };
    scene.field(at, &field, editor, Some(Action::Write(name)))
}
