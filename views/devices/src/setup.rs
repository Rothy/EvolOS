//! Changes how a device is set up: its name, its Wi-Fi and what is connected to
//! its pins. What a person writes stays until the device has taken it.

use alloc::{
    format,
    string::{String, ToString},
    vec::Vec,
};
use core::mem::take;
use evolos_device::{
    Access, Function, Kind, MAX_FUNCTIONS, MAX_NAME, Password, PublicKey, Pull, Right,
};
use evolos_elements::{
    content::Tone,
    editor::Editor,
    field::Field as TextField,
    flow::{At, Flow, Row},
    icon::Icon,
    scene::{Button, Look, Scene as AnyScene},
    select::Choice,
};
use evolos_protocol::{
    DeviceKind, DeviceProblem, DeviceSetup, DevicesRequest, FunctionInfo, Harm, MAX_SAID,
    MAX_UNIT_NAME, Said, can_change_wifi,
};
use evolos_setup::LONGEST_PASSPHRASE;

use crate::{
    Action, Devices, Field, explain,
    plugged::draw_pair,
    state::{Device, Question, is_output},
    together::Choice as Uses,
    words::wiring,
};

type Scene<'a> = AnyScene<'a, Action>;

const TOO_OLD: &str = "This device needs firmware 0.9.1 or newer first. With its present one, a \
                       wrong password could cut it off from every Wi-Fi.";

pub(crate) const NAME_RULE: &str = "Use up to 24 letters, digits, spaces, - and _.";

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Sort {
    #[default]
    Output,
    Input,
    Bus,
}

/// One choice about a function that is being written.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Choose {
    Sort(Sort),
    ActiveLow(bool),
    Safe(bool),
    Pull(Pull),
    Harm(Harm),
}

/// What a person writes in one of the dialogs.
pub(crate) struct Draft {
    pub name: Editor,
    pub about: Editor,
    pub network: Editor,
    pub password: Editor,
    pub pin: Editor,
    pub clock: Editor,
    pub unit: Editor,
    pub passphrase: Editor,
    /// The device could take another connection when the dialog opened. What a person wrote
    /// about it stays also if the device goes away.
    pub wires: bool,
    pub sort: Sort,
    active_low: bool,
    safe: bool,
    pull: Pull,
    harm: Harm,
    pub problem: String,
    /// The wish that the dialog waits for.
    pub saving: Option<u32>,
    /// How far pairing is.
    pub step: &'static str,
    pub uses: Uses,
}

impl Default for Draft {
    fn default() -> Self {
        Draft {
            name: Editor::line(MAX_NAME),
            about: Editor::line(MAX_SAID),
            network: Editor::line(32),
            password: Editor::secret(63),
            pin: Editor::line(3),
            clock: Editor::line(3),
            unit: Editor::line(MAX_UNIT_NAME),
            passphrase: Editor::secret(LONGEST_PASSPHRASE),
            wires: false,
            sort: Sort::Output,
            active_low: false,
            safe: false,
            pull: Pull::Up,
            harm: Harm::Unknown,
            problem: String::new(),
            saving: None,
            step: "",
            uses: Uses::default(),
        }
    }
}

impl Draft {
    /// The Wi-Fi that a person wrote.
    pub(crate) fn access(&self) -> Result<Access, String> {
        access(&self.network.text(), &self.password.text())
    }

    fn read(&mut self, function: &Function, said: &Said) {
        self.name.set(&function.name);
        self.about.set(&said.about);
        self.harm = said.harm;
        self.pin.set(&function.pin.to_string());
        match function.kind {
            Kind::Output { active_low, safe } => {
                self.sort = Sort::Output;
                (self.active_low, self.safe) = (active_low, safe);
            }
            Kind::Input { active_low, pull } => {
                self.sort = Sort::Input;
                (self.active_low, self.pull) = (active_low, pull);
            }
            Kind::Bus { clock } => {
                self.sort = Sort::Bus;
                self.clock.set(&clock.to_string());
            }
        }
    }

    pub fn choose(&mut self, choice: Choose) {
        match choice {
            Choose::Sort(sort) => self.sort = sort,
            Choose::ActiveLow(on) => self.active_low = on,
            Choose::Safe(on) => self.safe = on,
            Choose::Pull(pull) => self.pull = pull,
            Choose::Harm(harm) => self.harm = harm,
        }
    }

    fn function(&self) -> Result<Function, &'static str> {
        const PIN: &str = "Write the number of the pin, as it is printed on the board.";
        let pin = |editor: &Editor| editor.text().trim().parse().map_err(|_| PIN);
        let active_low = self.active_low;
        Ok(Function {
            name: self.name.text().trim().try_into().map_err(|_| NAME_RULE)?,
            pin: pin(&self.pin)?,
            kind: match self.sort {
                Sort::Output => Kind::Output {
                    active_low,
                    safe: self.safe,
                },
                Sort::Input => Kind::Input {
                    active_low,
                    pull: self.pull,
                },
                Sort::Bus => Kind::Bus {
                    clock: pin(&self.clock)?,
                },
            },
        })
    }

    fn said(&self) -> Said {
        Said {
            about: self.about.text().trim().into(),
            harm: match self.sort {
                Sort::Output => self.harm,
                Sort::Input | Sort::Bus => Harm::Unknown,
            },
        }
    }
}

pub(crate) fn is_name(name: &str) -> bool {
    let is_fine = |letter: char| letter.is_alphanumeric() || matches!(letter, ' ' | '-' | '_');
    !name.is_empty() && name.len() <= MAX_NAME && name.chars().all(is_fine)
}

/// The Wi-Fi that a person wrote. The errors never contain it.
pub fn access(name: &str, password: &str) -> Result<Access, String> {
    if name.is_empty() {
        return Err("Write the name of the Wi-Fi.".into());
    }
    if !matches!(password.len(), 0 | 8..=63) {
        return Err("A Wi-Fi password has 8 to 63 characters.".into());
    }
    let long = |_| String::from("This name is too long for a Wi-Fi.");
    Ok(Access {
        name: name.try_into().map_err(long)?,
        password: Password(password.try_into().map_err(long)?),
    })
}

impl Device {
    /// Whether EvolOS can change something on the device itself now.
    pub fn may_setup(&self) -> bool {
        let info = &self.info;
        let is_there = info.is_connected && self.changed.is_none();
        is_there && info.kind == DeviceKind::Embedded && info.rights.has(Right::Develop)
    }

    fn can_change_wifi(&self) -> bool {
        can_change_wifi(&self.info.firmware)
    }
}

/// What a person does.
impl Devices {
    pub(crate) fn ask_name(&mut self) {
        if let Some(name) = self.current().map(|device| device.info.name.clone()) {
            self.draft = Draft::default();
            self.draft.name.set(&name);
            self.ask(Question::Name);
            self.focus = Some(Action::Write(Field::Name));
        }
    }

    pub(crate) fn ask_network(&mut self) {
        if self.current().is_some_and(Device::may_setup) {
            self.draft = Draft::default();
            self.ask(Question::Network);
            let can_change = self.current().is_some_and(Device::can_change_wifi);
            self.focus = can_change.then_some(Action::Write(Field::Network));
        }
    }

    /// With no place, for a new one.
    pub(crate) fn ask_function(&mut self, place: Option<usize>) {
        let Some(device) = self.current() else {
            return;
        };
        let mut draft = Draft {
            wires: device.may_setup(),
            ..Draft::default()
        };
        let field = match place {
            Some(place) => {
                let Some(one) = device.functions.get(place) else {
                    return;
                };
                draft.read(&one.function, &one.said);
                Field::About
            }
            None if device.may_setup() => Field::Name,
            None => return,
        };
        let key = device.info.key;
        self.draft = draft;
        self.ask(Question::Function(place));
        if let Some(place) = place {
            self.note_asked(key, place);
        }
        self.focus = Some(Action::Write(field));
    }

    /// Keeps what the open dialog says.
    pub(crate) fn save(&mut self) {
        if self.draft.saving.is_some() {
            return;
        }
        let result = match self.question {
            Some(Question::Name) => self.save_name(),
            Some(Question::Network) => self.save_network(),
            Some(Question::Unit) => self.save_unit(),
            Some(Question::Allow) => self.allow_joining(),
            Some(Question::Access) => return self.save_access(),
            Some(Question::Wifi(step)) => return self.save_wifi(step),
            Some(Question::Function(place)) => self.save_function(place),
            Some(Question::Pair(port)) => self.save_pair(port),
            _ => return,
        };
        self.draft.problem = result.err().unwrap_or_default();
    }

    /// Nothing that was written stays, above all no password.
    pub(crate) fn close_dialog(&mut self) {
        if matches!(self.question, Some(Question::Pair(_))) && self.draft.saving.is_some() {
            self.effects.push(DevicesRequest::StopPairing);
        }
        if self.question == Some(Question::Meeting) && self.is_joining() {
            self.effects.push(DevicesRequest::StopJoining);
        }
        if self.question == Some(Question::Unit) {
            self.overruled.clear();
            self.wifi.still_known.clear();
        }
        self.joining = None;
        self.asked = None;
        self.leave_wifi_dialog();
        self.draft = Draft::default();
        let is_open = self.question.take().is_some();
        // Whoever clicks needs no place for the keyboard.
        let uses_keyboard = self.focus.take().is_some();
        self.focus = self.opener.filter(|_| is_open && uses_keyboard);
    }

    /// A sentence or the AI opened the dialog, and nobody was on a button. After it, the Tab
    /// key begins anew.
    pub fn opened_by_words(&mut self) {
        self.opener = None;
    }

    fn save_name(&mut self) -> Result<(), String> {
        let name = String::from(self.draft.name.text().trim());
        let Some(device) = self.current() else {
            return Ok(());
        };
        let (key, may_setup) = (device.info.key, device.may_setup());
        if !is_name(&name) {
            return Err(NAME_RULE.into());
        }
        let mut others = self.all.iter().filter(|device| device.info.key != key);
        if others.any(|other| other.info.name.eq_ignore_ascii_case(&name)) {
            return Err("Another device has this name.".into());
        }
        self.effects.push(DevicesRequest::Rename {
            device: key,
            name: name.clone(),
        });
        if may_setup {
            self.set_up(key, DeviceSetup::Rename(name));
        } else {
            self.close_dialog();
        }
        Ok(())
    }

    fn save_network(&mut self) -> Result<(), String> {
        let access = self.draft.access()?;
        let device = self.current().filter(|device| device.can_change_wifi());
        if let Some(key) = device.map(|device| device.info.key) {
            self.set_up(key, DeviceSetup::Join(access));
        }
        Ok(())
    }

    fn set_up(&mut self, device: PublicKey, setup: DeviceSetup) {
        let id = self.wait_for(device);
        self.draft.saving = Some(id);
        self.effects
            .push(DevicesRequest::Setup { id, device, setup });
    }

    fn save_function(&mut self, place: Option<usize>) -> Result<(), String> {
        let Some(device) = self.current() else {
            return Ok(());
        };
        let key = device.info.key;
        let old = place.and_then(|place| device.functions.get(place));
        let said = self.draft.said();
        if !device.may_setup() {
            let is_same = |old: &FunctionInfo| {
                let typed = self.draft.function();
                typed.is_ok_and(|typed| typed == old.function)
            };
            if self.draft.wires && !old.is_some_and(is_same) {
                return Err(explain(&DeviceProblem::Unreachable));
            }
            // Only what a person said, which the device does not know.
            if let Some(old) = old {
                let function = old.function.name.as_str().into();
                self.effects.push(DevicesRequest::Say {
                    device: key,
                    function,
                    said,
                });
            }
            self.close_dialog();
            return Ok(());
        }
        let function = self.draft.function()?;
        if !is_name(&function.name) {
            return Err(NAME_RULE.into());
        }
        let mut functions = device.plain_functions();
        let mut others = functions.iter().enumerate();
        if others.any(|(index, other)| {
            Some(index) != place && other.name.eq_ignore_ascii_case(&function.name)
        }) {
            return Err("Something else here has this name.".into());
        }
        let name = String::from(function.name.as_str());
        let say = DevicesRequest::Say {
            device: key,
            function: name,
            said,
        };
        if old.is_some_and(|old| old.function == function) {
            self.effects.push(say);
            self.close_dialog();
            return Ok(());
        }
        match place {
            Some(place) if place < functions.len() => functions[place] = function,
            None if functions.len() < MAX_FUNCTIONS => functions.push(function),
            Some(_) => return Err("The device does not have this any more.".into()),
            None => return Err(format!("A device can have {MAX_FUNCTIONS} connections.")),
        }
        let id = self.describe(key, functions);
        // The service knows the function only once the device has taken it.
        self.say_after = Some((id, say));
        Ok(())
    }

    pub(crate) fn remove_function(&mut self) {
        let (Some(Question::Function(Some(place))), None) = (self.question, self.draft.saving)
        else {
            return;
        };
        let Some(device) = self.current().filter(|device| device.may_setup()) else {
            return;
        };
        let key = device.info.key;
        let mut functions = device.plain_functions();
        if place < functions.len() {
            functions.remove(place);
            self.describe(key, functions);
        }
    }

    fn describe(&mut self, device: PublicKey, functions: Vec<Function>) -> u32 {
        let id = self.wait_for(device);
        self.draft.saving = Some(id);
        self.effects.push(DevicesRequest::Describe {
            id,
            device,
            functions,
        });
        id
    }
}

impl Device {
    fn plain_functions(&self) -> Vec<Function> {
        let functions = self.functions.iter();
        functions.map(|one| one.function.clone()).collect()
    }
}

/// How the dialogs look.
impl Devices {
    pub(crate) fn draw_setup(&mut self, scene: &mut Scene, question: Question) {
        let device = self.current();
        let may_setup = device.is_some_and(Device::may_setup);
        let is_too_old =
            question == Question::Network && !device.is_some_and(Device::can_change_wifi);
        let (title, chip) = match (question, device) {
            (Question::Pair(_), _) => ("Pair this device".into(), None),
            (Question::Name, _) => ("Change the name".into(), None),
            (Question::Network, Some(device)) => (format!("Wi-Fi of {}", device.info.name), None),
            (Question::Function(place), Some(device)) => {
                let old = place.and_then(|place| device.functions.get(place));
                let name = old.map(|one| String::from(one.function.name.as_str()));
                let title = name.unwrap_or_else(|| "Add a connection".into());
                (title, old.map(|one| one.function.clone()))
            }
            _ => return,
        };
        let mut scroll = take(&mut self.dialog);
        let mut draft = take(&mut self.draft);
        scene.dialog(&title, &mut scroll, |scene, at| {
            let mut flow = Flow::new(at);
            flow.add(|at| self.draw_why_not(scene, at));
            if !draft.problem.is_empty() {
                flow.add(|at| scene.alert(at, Tone::Warning, "", &draft.problem));
            }
            flow.add(|at| match question {
                Question::Name => draw_name(scene, at, &mut draft, may_setup),
                Question::Network if is_too_old => scene.body(at, TOO_OLD),
                Question::Network => draw_network(scene, at, &mut draft),
                Question::Pair(_) => draw_pair(scene, at, &mut draft, self.unit.is_some()),
                _ => draw_function(scene, at, &mut draft, chip.as_ref()),
            });
            flow.add(|at| {
                if is_too_old {
                    let close = Button::new(Some(Action::Cancel), "Close", Look::Outlined);
                    return scene.buttons(at, &[close]);
                }
                let is_saving = draft.saving.is_some();
                let save = self.if_may(Action::Save).filter(|_| !is_saving);
                let is_pair = matches!(question, Question::Pair(_));
                let label = match (is_pair, is_saving) {
                    (true, true) => "Pairing",
                    (true, false) => "Pair",
                    (false, true) => "Saving",
                    (false, false) => "Save",
                };
                let mut buttons = Vec::from([
                    Button::new(Some(Action::Cancel), "Cancel", Look::Outlined),
                    Button::new(save, label, Look::Strong),
                ]);
                if may_setup && !is_saving && matches!(question, Question::Function(Some(_))) {
                    let remove = self.if_may(Action::RemoveFunction);
                    let remove = Button::new(remove, "Remove", Look::Danger);
                    buttons.push(remove.icon(Icon::Trash));
                }
                scene.buttons(at, &buttons)
            });
            flow.height()
        });
        self.draft = draft;
        self.dialog = scroll;
    }
}

pub(crate) fn field(
    scene: &mut Scene,
    at: At,
    (label, placeholder): (&str, &str),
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

fn draw_name(scene: &mut Scene, at: At, draft: &mut Draft, may_setup: bool) -> i32 {
    let mut flow = Flow::new(at);
    flow.add(|at| field(scene, at, ("Name", ""), &mut draft.name, Field::Name));
    let text = if may_setup {
        "The device itself gets this name, too."
    } else {
        "Only EvolOS uses this name. To change it on the device itself, turn on \"Change the \
         setup\" while the device is connected."
    };
    flow.near(|at| scene.note(at, text));
    flow.height()
}

fn draw_network(scene: &mut Scene, at: At, draft: &mut Draft) -> i32 {
    let mut flow = Flow::new(at);
    let text = "The device tries this Wi-Fi and goes back to the old one if it does not work. This \
                EvolOS has to reach the new Wi-Fi, too, or it loses the device.";
    flow.add(|at| scene.body(at, text));
    let label = ("Name of the Wi-Fi", "");
    flow.add(|at| field(scene, at, label, &mut draft.network, Field::Network));
    let label = ("Password", "Empty for a Wi-Fi without one");
    flow.add(|at| field(scene, at, label, &mut draft.password, Field::Password));
    flow.near(|at| {
        scene.note(
            at,
            "It goes encrypted to the device. EvolOS does not keep it.",
        )
    });
    flow.height()
}

fn draw_function(scene: &mut Scene, at: At, draft: &mut Draft, old: Option<&Function>) -> i32 {
    let may_setup = draft.wires;
    let mut flow = Flow::new(at);
    if may_setup {
        let label = ("Name", "For example: garden light");
        flow.add(|at| field(scene, at, label, &mut draft.name, Field::Name));
        flow.add(|at| draw_wiring(scene, at, draft));
    } else if let Some(function) = old {
        flow.add(|at| scene.note(at, &wiring(function)));
    }
    let label = ("What is connected here?", "For example: lamp at the gate");
    flow.add(|at| field(scene, at, label, &mut draft.about, Field::About));
    let is_output = match old {
        Some(function) if !may_setup => is_output(function),
        _ => draft.sort == Sort::Output,
    };
    if is_output {
        let choice = |label, harm| Choice::new(label, Some(Action::Choose(Choose::Harm(harm))));
        let choices = [
            choice("Harmless", Harm::Harmless),
            choice("Can do harm", Harm::Possible),
        ];
        let selected = match draft.harm {
            Harm::Unknown => None,
            Harm::Harmless => Some(0),
            Harm::Possible => Some(1),
        };
        let label = "What if it is switched on by mistake?";
        flow.add(|at| scene.segments(at, label, &choices, selected));
        let text = "Motors, heaters and locks can do harm. EvolOS asks you each time before it \
                    switches them.";
        flow.near(|at| scene.note(at, text));
    }
    if may_setup {
        let text = "If you change the connection itself, all outputs of the device go to their \
                    state after a start.";
        flow.add(|at| scene.note(at, text));
    }
    flow.height()
}

fn draw_wiring(scene: &mut Scene, at: At, draft: &mut Draft) -> i32 {
    let mut flow = Flow::new(at);
    let sorts = [Sort::Output, Sort::Input, Sort::Bus];
    let choice = |label, sort| Choice::new(label, Some(Action::Choose(Choose::Sort(sort))));
    let choices = [
        choice("Switch", Sort::Output),
        choice("Contact", Sort::Input),
        choice("I2C bus", Sort::Bus),
    ];
    let selected = sorts.iter().position(|sort| *sort == draft.sort);
    flow.add(|at| scene.segments(at, "What is it?", &choices, selected));
    if draft.sort == Sort::Bus {
        let text = "Two wires for many parts, such as sensors and a screen.";
        flow.near(|at| scene.note(at, text));
        flow.add(|at| {
            let mut row = Row::new(at, &[1, 1]);
            let label = ("Data pin (SDA)", "");
            row.add(|at| field(scene, at, label, &mut draft.pin, Field::Pin));
            let label = ("Clock pin (SCL)", "");
            row.add(|at| field(scene, at, label, &mut draft.clock, Field::Clock));
            row.height()
        });
        return flow.height();
    }
    flow.add(|at| field(scene, at, ("Pin", ""), &mut draft.pin, Field::Pin));
    if draft.sort == Sort::Input {
        let pulls = [Pull::Up, Pull::Down, Pull::None];
        let choice = |label, pull| Choice::new(label, Some(Action::Choose(Choose::Pull(pull))));
        let choices = [
            choice("High", Pull::Up),
            choice("Low", Pull::Down),
            choice("Open", Pull::None),
        ];
        let selected = pulls.iter().position(|pull| *pull == draft.pull);
        let label = "Level of the pin while nothing is connected";
        flow.add(|at| scene.segments(at, label, &choices, selected));
    }
    let low = draft.active_low;
    let action = Some(Action::Choose(Choose::ActiveLow(!low)));
    flow.add(|at| scene.checkbox(at, "It is on while the pin is low", low, action));
    if draft.sort == Sort::Output {
        let safe = draft.safe;
        let action = Some(Action::Choose(Choose::Safe(!safe)));
        flow.near(|at| scene.checkbox(at, "On after every start of the device", safe, action));
    }
    flow.height()
}
