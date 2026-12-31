//! The unit: a name for the EvolOS that manage the same devices, see
//! docs/adr/0051-units.md

use alloc::{
    format,
    string::{String, ToString},
    vec::Vec,
};
use core::mem::take;
use evolos_device::PublicKey;
use evolos_elements::{
    content::Tone,
    flow::{At, Flow},
    icon::Icon,
    list::Entry,
    scene::{Button, Look, Scene as AnyScene},
};
use evolos_protocol::{
    Contact, DeskState, DevicesRequest, MAX_MANAGERS, ManagerInfo, Standing, UnitInfo, unit_name,
};

use crate::{
    Action, Devices, Field, WifiAct,
    setup::field,
    state::{Device, Question},
    words::since,
};

type Scene<'a> = AnyScene<'a, Action>;

pub(crate) const NAME_RULE: &str = "Write a name with up to 40 letters.";
/// The other computers of a unit can change the devices as well, but only this one talks to
/// them.
const KEEPS: &str = "Keeps the list now";

impl Devices {
    /// Opens the dialog that starts a unit, or shows the one that exists.
    pub fn ask_unit(&mut self) {
        self.close_dialog();
        let name = self.unit.as_ref().map(|unit| unit.name.clone());
        self.draft.unit.set(&name.unwrap_or_default());
        self.ask(Question::Unit);
        if self.unit.is_none() {
            self.focus = Some(Action::Write(Field::Unit));
        }
    }

    /// Whether this computer only keeps a copy of the list.
    pub(crate) fn is_passive(&self) -> bool {
        self.unit.as_ref().is_some_and(UnitInfo::is_passive)
    }

    /// Whether this computer keeps the list. Only for handing over, taking over, ending and
    /// leaving.
    pub fn keeps_list(&self) -> bool {
        !self.is_passive()
    }

    pub(crate) fn save_unit(&mut self) -> Result<(), String> {
        let name = unit_name(&self.draft.unit.text()).ok_or(NAME_RULE)?;
        if self.unit.as_ref().is_some_and(|unit| unit.name == name) {
            // Nothing changes, so another computer would send no unit that ends the waiting.
            self.close_dialog();
            return Ok(());
        }
        self.effects.push(match self.unit {
            Some(_) => DevicesRequest::RenameUnit(name),
            None => DevicesRequest::StartUnit(name),
        });
        self.draft.saving = Some(self.next_number());
        Ok(())
    }

    pub(crate) fn end_unit(&mut self) {
        if self.question == Some(Question::Unit) && self.unit.is_some() && !self.is_passive() {
            self.effects.push(DevicesRequest::EndUnit);
            self.close_dialog();
        }
    }

    pub(crate) fn leave_unit(&mut self) {
        if self.question == Some(Question::Unit) && self.is_passive() {
            self.effects.push(DevicesRequest::LeaveUnit);
            self.close_dialog();
        }
    }

    /// The service says what became of the wish.
    pub(crate) fn show_unit(&mut self, unit: Option<UnitInfo>) {
        let (kept_list, had_unit) = (self.keeps_list(), self.unit.is_some());
        self.unit = unit;
        self.forget_computers();
        if self.keeps_list() != kept_list {
            self.list_moved();
        }
        if self.unit.is_none() {
            self.forget_access();
            self.forget_visits();
        }
        if self.question == Some(Question::Unit) && self.draft.saving.is_some() {
            self.check_saved_unit(had_unit);
        }
        if self.is_about_old_manager() {
            self.close_dialog();
            if self.unit.is_some() {
                self.ask_unit();
            }
        }
        self.check_desk();
        self.ask_waiting();
    }

    /// The unit also comes for other reasons, for example when a computer is away. It is
    /// saved only once it has the name that the person wrote.
    fn check_saved_unit(&mut self, had_unit: bool) {
        match &self.unit {
            Some(unit) => {
                if unit_name(&self.draft.unit.text()).as_ref() == Some(&unit.name) {
                    self.close_dialog();
                }
            }
            None if had_unit => self.close_dialog(),
            None => {
                self.draft.saving = None;
                self.draft.problem =
                    "This PC offers no secure random numbers, so it cannot start a unit.".into();
            }
        }
    }

    /// Whether the open dialog is about another computer that is not in the unit any more,
    /// or for which it cannot be done any more.
    fn is_about_old_manager(&self) -> bool {
        match self.question {
            Some(Question::Manager(key)) => self.manager(|one| one.key == key).is_none(),
            Some(Question::RemoveManager(key)) => !self.can_remove(key),
            Some(Question::RunThere(key)) => {
                let one = self.manager(|one| one.key == key && !one.is_active);
                !self.keeps_list() || one.is_none()
            }
            _ => false,
        }
    }

    /// Whoever keeps the list has to give it away first, and this one leaves by itself.
    pub(crate) fn can_remove(&self, key: PublicKey) -> bool {
        self.manager(|one| one.key == key && !one.is_active && !one.is_me)
            .is_some()
    }

    pub(crate) fn unit_button(&self) -> Button<'_, Action> {
        let label = self.unit.as_ref().map_or("Start a unit", |one| &one.name);
        Button::new(Some(Action::AskUnit), label, Look::Quiet).icon(Icon::Network)
    }

    pub(crate) fn draw_unit(&mut self, scene: &mut Scene) {
        let mut scroll = take(&mut self.dialog);
        let mut draft = take(&mut self.draft);
        let title = match &self.unit {
            Some(unit) => format!("The unit {}", unit.name),
            None => "Start a unit".into(),
        };
        let is_passive = self.is_passive();
        let managers = self.unit.iter().flat_map(|unit| &unit.managers);
        let has_others = managers.count() > 1;
        scene.dialog(&title, &mut scroll, |scene, at| {
            let mut flow = Flow::new(at);
            let text = if has_others {
                "You can use and change your devices on each of these computers."
            } else {
                "A unit is a name for your devices and for every EvolOS that knows them. You can \
                 use your devices without one, too."
            };
            if !self.overruled.is_empty() {
                flow.add(|at| scene.alert(at, Tone::Warning, "", &self.overruled));
            }
            if !self.wifi.still_known.is_empty() {
                flow.add(|at| scene.alert(at, Tone::Info, "", &self.wifi.still_known));
                flow.near(|at| {
                    let page = Some(Action::Wifi(WifiAct::Open));
                    let page = Button::new(page, "Wi-Fi of your devices", Look::Outlined);
                    scene.buttons(at, &[page.icon(Icon::Wifi)])
                });
            }
            if self.can_change() {
                flow.add(|at| scene.body(at, text));
            }
            flow.add(|at| self.draw_why_not(scene, at));
            flow.add(|at| self.draw_desk_in_unit(scene, at));
            if !draft.problem.is_empty() {
                flow.add(|at| scene.alert(at, Tone::Warning, "", &draft.problem));
            }
            if self.can_change() {
                let label = ("Name of the unit", "Home");
                flow.add(|at| field(scene, at, label, &mut draft.unit, Field::Unit));
            }
            if let Some(unit) = &self.unit {
                flow.add(|at| self.draw_managers(scene, at, unit));
            } else {
                let text = "All devices in your list belong to it. Other computers can join \
                            later, and you can change your devices there, too.";
                flow.add(|at| scene.note(at, text));
            }
            if self.unit.is_some() && self.is_operated() {
                let text = if is_passive {
                    "If you leave the unit, nobody can operate this computer from elsewhere until \
                     somebody here lets it join again."
                } else {
                    "If you end the unit, nobody can operate this computer from elsewhere until \
                     somebody here starts a unit again."
                };
                flow.add(|at| scene.alert(at, Tone::Warning, "", text));
            }
            flow.add(|at| self.draw_unit_buttons(scene, at, draft.saving.is_some()));
            flow.height()
        });
        self.draft = draft;
        self.dialog = scroll;
    }

    fn draw_managers(&self, scene: &mut Scene, at: At, unit: &UnitInfo) -> i32 {
        let rows: Vec<(String, String, Option<Action>)> = unit
            .managers
            .iter()
            .map(|one| {
                let action = (!one.is_me).then_some(Action::AskManager(one.key));
                (manager_name(one), self.manager_state(one), action)
            })
            .collect();
        let entries: Vec<Entry<Action>> = rows
            .iter()
            .map(|(title, detail, action)| Entry {
                title,
                detail,
                trailing: if action.is_some() { "Open" } else { "" },
                action: *action,
                ..Entry::default()
            })
            .collect();
        let count = self.all.len().to_string();
        let mut flow = Flow::new(at);
        flow.add(|at| scene.heading(at, 3, "Managers"));
        flow.near(|at| scene.list(at, &entries));
        if self.may(Action::AskAllow) && unit.managers.len() < MAX_MANAGERS {
            flow.add(|at| {
                let label = "Let another EvolOS join";
                let allow = Button::new(Some(Action::AskAllow), label, Look::Outlined);
                scene.buttons(at, &[allow.icon(Icon::Plus)])
            });
        }
        let is_fine = |device: &&Device| device.info.standing == Standing::Fine;
        let fine = self.all.iter().filter(is_fine).count();
        let ready = format!("{fine} of {count}");
        let mut facts = Vec::from([("Devices", count.as_str())]);
        if self.can_change() && !self.all.is_empty() {
            facts.push(("Know all managers", &ready));
        }
        let apart = self.runs_apart().map(manager_name);
        facts.extend(apart.as_deref().map(|name| ("Automation runs on", name)));
        flow.add(|at| scene.facts(at, &facts));
        flow.add(|at| self.draw_access(scene, at));
        flow.add(|at| self.draw_newest_visits(scene, at));
        flow.height()
    }

    /// Empty if there is nothing to say.
    pub(crate) fn manager_state(&self, one: &ManagerInfo) -> String {
        if one.is_me {
            let text = if one.is_active { KEEPS } else { "" };
            return text.into();
        }
        if one.is_active {
            return match one.contact {
                Contact::Connected => format!("{KEEPS}. Connected"),
                Contact::Lost(time) => {
                    let ago = since(Some(time), self.now).to_lowercase();
                    format!("{KEEPS}. Last contact: {ago}")
                }
                Contact::Refused => {
                    "It does not know this EvolOS any more. Leave the unit, and join again.".into()
                }
                Contact::None => format!("{KEEPS}. Not reached yet"),
            };
        }
        // Only the computer with the list has a line to each of the others.
        if !self.keeps_list() {
            return String::new();
        }
        match one.contact {
            _ if one.cannot_save => "Its stick does not take the list".into(),
            Contact::Connected if one.has_all => "Connected. Has the whole list".into(),
            Contact::Connected => "Connected. Gets the list now".into(),
            Contact::Lost(time) => {
                let ago = since(Some(time), self.now).to_lowercase();
                format!("Last contact: {ago}")
            }
            Contact::None | Contact::Refused => "Not reached yet".into(),
        }
    }

    /// What helps while the computer with the list is away.
    fn draw_desk_in_unit(&self, scene: &mut Scene, at: At) -> i32 {
        if self.desk() != DeskState::Away || self.is_removed() {
            return 0;
        }
        let text = match self.keeper() {
            Some(name) => format!("Switch {name} on. If it is broken, select \"Take over\"."),
            None => "Switch the computer that keeps your list on. If it is broken, select \"Take \
                     over\"."
                .into(),
        };
        scene.alert(at, Tone::Info, "", &text)
    }

    pub(crate) fn remove_manager_text(&self, key: PublicKey) -> (String, String) {
        let mut managers = self.unit.iter().flat_map(|unit| &unit.managers);
        let one = managers.find(|one| one.key == key);
        let name = one.map(manager_name).unwrap_or_default();
        let text = if one.is_some_and(|one| one.runs_automation) {
            "It gets no more changes, and Automation runs on the computer that keeps your list \
             again. The copy that it has stays there until somebody leaves the unit on it."
        } else {
            "It gets no more changes. The copy that it has stays there until somebody leaves the \
             unit on it."
        };
        (format!("Remove {name} from the unit?"), text.into())
    }

    /// Its own file of keys stays with it.
    pub(crate) fn wifi_of_manager(&self, key: PublicKey) -> String {
        let mut managers = self.unit.iter().flat_map(|unit| &unit.managers);
        match managers.find(|one| one.key == key) {
            Some(one) if !one.name.is_empty() => format!(
                "The computer {} still knows your Wi-Fi. Only a new password for the Wi-Fi shuts \
                 it out.",
                one.name
            ),
            _ => {
                "That computer still knows your Wi-Fi. Only a new password for the Wi-Fi shuts it \
                  out."
                    .into()
            }
        }
    }

    fn draw_unit_buttons(&self, scene: &mut Scene, at: At, is_saving: bool) -> i32 {
        let cancel = Button::new(Some(Action::Cancel), "Cancel", Look::Outlined);
        let save = self.if_may(Action::Save).filter(|_| !is_saving);
        if self.unit.is_none() {
            let join = Button::new(Some(Action::FindUnits), "Join a unit", Look::Outlined);
            let start = Button::new(save, "Start the unit", Look::Strong);
            return scene.buttons(at, &[cancel, join, start]);
        }
        if self.is_passive() {
            let lead = Button::new(Some(Action::AskTakeOver), "Take over", Look::Outlined);
            let leave = Button::new(Some(Action::LeaveUnit), "Leave the unit", Look::Danger);
            if !self.can_change() {
                let done = Button::new(Some(Action::Cancel), "Done", Look::Strong);
                return scene.buttons(at, &[done, lead, leave]);
            }
            let save = Button::new(save, "Save", Look::Strong);
            return scene.buttons(at, &[cancel, save, lead, leave]);
        }
        let save = Button::new(save, "Save", Look::Strong);
        let end = Button::new(Some(Action::EndUnit), "End the unit", Look::Danger);
        scene.buttons(at, &[cancel, save, end])
    }
}

/// How a person knows this EvolOS.
pub fn manager_name(one: &ManagerInfo) -> String {
    match (one.is_me, one.name.as_str()) {
        (true, "") => "This EvolOS".into(),
        (true, name) => format!("{name} (this EvolOS)"),
        (false, "") => "The EvolOS that started the unit".into(),
        (false, name) => name.into(),
    }
}
