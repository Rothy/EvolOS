//! What is connected to this PC, and how a device at USB becomes a paired one.

use alloc::{
    format,
    string::{String, ToString},
    vec::Vec,
};
use evolos_device::MAX_NAME;
use evolos_elements::{
    editor::Editor,
    field::Field as TextField,
    flow::{At, Flow},
    font::Face,
    icon::Icon,
    paint::Rect,
    scene::{Button, Look, Scene as AnyScene},
    style::{BESIDE, BODY, BUTTON, CARD_RADIUS, INSET, NEAR, RAISED, TEXT},
};
use evolos_protocol::{
    DevicesEvent, DevicesRequest, PairingProblem, PairingStep, Plugged, PluggedState,
};

use crate::{
    Action, Devices, Field,
    setup::{Draft, access, is_name},
    state::{Device, Question},
    words::{explain, network, plain},
};

type Scene<'a> = AnyScene<'a, Action>;

const NAMELESS: &str = "New device";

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
        let PluggedState::Embedded { name, .. } = &one.state else {
            return;
        };
        let name = String::from(if is_name(name) { name } else { "" });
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
        let access = if is_without {
            None
        } else {
            Some(access(&self.draft)?)
        };
        let id = self.next_number();
        self.draft.saving = Some(id);
        self.effects.push(DevicesRequest::Pair {
            id,
            port,
            name,
            access,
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
                    self.paired.retain(|&(one, _)| one != port);
                    self.paired.push((port, device));
                }
                self.close_dialog();
                // Now a person decides what EvolOS may do there.
                self.act(Action::Open(device));
            }
            DevicesEvent::NotPaired { problem, .. } => {
                self.draft.saving = None;
                self.draft.step = "";
                self.draft.problem = not_paired(&problem);
            }
            _ => {}
        }
        true
    }

    /// Whether there is anything to see: a paired device, or something at USB.
    pub fn has_any(&self) -> bool {
        self.unit.is_some() || !self.is_empty() || self.has_any_here() || self.has_kept_alone()
    }

    pub(crate) fn has_any_here(&self) -> bool {
        !self.plugged.is_empty() || !self.unused.is_empty()
    }
}

const fn step_text(step: PairingStep) -> &'static str {
    match step {
        PairingStep::Asking => "Asking the device",
        PairingStep::Joining => "The device joins the Wi-Fi",
        PairingStep::Exchanging => "Exchanging the keys",
    }
}

fn not_paired(problem: &PairingProblem) -> String {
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
            "This EvolOS keeps a copy for its unit. Pair the device on the active manager.".into()
        }
    }
}

/// How it looks.
impl Devices {
    /// Everything at this PC, above the list.
    pub(crate) fn draw_plugged(&self, scene: &mut Scene, at: At) -> i32 {
        let mut flow = Flow::new(at);
        if !self.has_any_here() {
            return self.draw_kept(scene, at);
        }
        let unused = self.unused.iter().enumerate();
        let (built_in, at_usb): (Vec<_>, Vec<_>) =
            unused.partition(|(_, device)| device.pci.is_some());
        if !self.plugged.is_empty() || !at_usb.is_empty() {
            flow.add(|at| scene.heading(at, 3, "Connected by USB"));
        }
        for one in &self.plugged {
            let device = self.paired_at(one.port);
            flow.near(|at| draw_one(scene, at, one, device));
        }
        for (index, _) in at_usb {
            flow.near(|at| self.draw_unused(scene, at, index));
        }
        if !built_in.is_empty() {
            flow.apart(|at| scene.heading(at, 3, "Built into this PC"));
        }
        for (index, _) in built_in {
            flow.near(|at| self.draw_unused(scene, at, index));
        }
        if self.has_kept_alone() {
            flow.apart(|at| self.draw_kept(scene, at));
        }
        flow.height()
    }

    /// The device at this port, unless a person removed it from the list.
    fn paired_at(&self, port: u32) -> Option<&Device> {
        let (_, key) = self.paired.iter().find(|&&(one, _)| one == port)?;
        self.all.iter().find(|device| device.info.key == *key)
    }
}

fn draw_one(scene: &mut Scene, at: At, one: &Plugged, device: Option<&Device>) -> i32 {
    let (title, text) = match device {
        Some(device) => (
            plain(&device.info.name),
            "Paired. You can unplug it and use it over your network.".into(),
        ),
        None => describe(one),
    };
    let look = |label| Button::new(Some(Action::Look(one.port)), label, Look::Outlined);
    let button = match &one.state {
        PluggedState::Waiting => Some(look("Find out")),
        PluggedState::Silent | PluggedState::Failed | PluggedState::Board(_) => {
            Some(look("Look again"))
        }
        PluggedState::Embedded { .. } if let Some(device) = device => {
            let open = Some(Action::Open(device.info.key));
            Some(Button::new(open, "Open", Look::Outlined))
        }
        PluggedState::Embedded { .. } => {
            let pair = Some(Action::AskPair(one.port));
            Some(Button::new(pair, "Pair", Look::Strong).icon(Icon::Plus))
        }
        PluggedState::Looking | PluggedState::Unsupported(_) | PluggedState::OtherVersion => None,
    };
    draw_card(scene, at, &title, &text, button.as_slice())
}

pub(crate) fn draw_card(
    scene: &mut Scene,
    at: At,
    title: &str,
    text: &str,
    buttons: &[Button<Action>],
) -> i32 {
    const PADDING: i32 = 12;
    let inner = At::new(at.x + INSET, at.y + PADDING, at.width - 2 * INSET);
    let widths = buttons.iter().map(|button| scene.width_of(button) + BESIDE);
    let width = widths.sum::<i32>() - BESIDE;
    // Many buttons would leave no room for the words.
    let are_below = buttons.len() > 1 && 2 * width > inner.width;
    let beside = if are_below { 0 } else { width + BESIDE };
    let words = At::new(inner.x, inner.y, inner.width - beside);
    // The height is known only after the text, and the card is below it.
    let draw = |scene: &mut Scene| {
        let title = scene.shortened(BODY, Face::Bold, title, words.width);
        scene.text((words.x, words.y), BODY, Face::Bold, TEXT, &title);
        let mut flow = Flow::new(At {
            y: words.y + BODY.1 + NEAR / 2,
            ..words
        });
        flow.add(|at| scene.note(at, text));
        if are_below {
            flow.near(|at| scene.buttons(at, buttons));
        }
        BODY.1 + NEAR / 2 + flow.height()
    };
    let height = scene.measure(draw).max(BUTTON) + 2 * PADDING;
    scene.fill(Rect::new(at.x, at.y, at.width, height), CARD_RADIUS, RAISED);
    draw(scene);
    if !are_below {
        let y = at.y + (height - BUTTON) / 2;
        scene.buttons(At::new(inner.x + inner.width - width, y, width), buttons);
    }
    height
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
pub(crate) fn draw_pair(scene: &mut Scene, at: At, draft: &mut Draft) -> i32 {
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
    let text = "The device then belongs to this EvolOS and takes new firmware from it. After that, \
                it needs the cable only for power.";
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
