//! The unit: a name for this EvolOS and the devices that it manages, see
//! docs/adr/0051-units.md

use alloc::{
    format,
    string::{String, ToString},
};
use core::mem::take;
use evolos_elements::{
    content::Tone,
    flow::{At, Flow},
    icon::Icon,
    scene::{Button, Look, Scene as AnyScene},
};
use evolos_protocol::{DevicesRequest, UnitInfo, unit_name};

use crate::{Action, Devices, Field, setup::field, state::Question};

type Scene<'a> = AnyScene<'a, Action>;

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

    pub(crate) fn save_unit(&mut self) -> Result<(), String> {
        let name = unit_name(&self.draft.unit.text());
        let name = name.ok_or("Write a name with up to 40 letters.")?;
        self.effects.push(match self.unit {
            Some(_) => DevicesRequest::RenameUnit(name),
            None => DevicesRequest::StartUnit(name),
        });
        self.draft.saving = Some(self.next_number());
        Ok(())
    }

    pub(crate) fn end_unit(&mut self) {
        if self.question == Some(Question::Unit) && self.unit.is_some() {
            self.effects.push(DevicesRequest::EndUnit);
            self.close_dialog();
        }
    }

    /// The service says what became of the wish.
    pub(crate) fn show_unit(&mut self, unit: Option<UnitInfo>) {
        self.unit = unit;
        if self.question == Some(Question::Unit) && self.draft.saving.take().is_some() {
            if self.unit.is_some() {
                self.close_dialog();
            } else {
                self.draft.problem =
                    "This PC offers no secure random numbers, so it cannot start a unit.".into();
            }
        }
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
        let devices = self.all.len().to_string();
        scene.dialog(&title, &mut scroll, |scene, at| {
            let mut flow = Flow::new(at);
            let text = "A unit is a name for this EvolOS together with its devices. You can use \
                        your devices without one, too.";
            flow.add(|at| scene.body(at, text));
            if !draft.problem.is_empty() {
                flow.add(|at| scene.alert(at, Tone::Warning, "", &draft.problem));
            }
            let label = ("Name of the unit", "Home");
            flow.add(|at| field(scene, at, label, &mut draft.unit, Field::Unit));
            let facts = [
                ("Active manager", "This EvolOS"),
                ("Passive managers", "None"),
                ("Devices", &devices),
            ];
            flow.add(|at| scene.facts(at, &facts));
            let text = "Another EvolOS cannot join yet. If this stick is lost, the devices have to \
                        be paired again.";
            flow.add(|at| scene.note(at, text));
            flow.add(|at| self.draw_unit_buttons(scene, at, draft.saving.is_some()));
            flow.height()
        });
        self.draft = draft;
        self.dialog = scroll;
    }

    fn draw_unit_buttons(&self, scene: &mut Scene, at: At, is_saving: bool) -> i32 {
        let cancel = Button::new(Some(Action::Cancel), "Cancel", Look::Outlined);
        let save = (!is_saving).then_some(Action::Save);
        if self.unit.is_none() {
            let start = Button::new(save, "Start the unit", Look::Strong);
            return scene.buttons(at, &[cancel, start]);
        }
        let save = Button::new(save, "Save", Look::Strong);
        let end = Button::new(Some(Action::EndUnit), "End the unit", Look::Danger);
        scene.buttons(at, &[cancel, save, end])
    }
}
