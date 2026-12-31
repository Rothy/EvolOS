//! How a person makes another EvolOS the active manager, planned or because the
//! active one is gone. See docs/adr/0051-units.md

use alloc::{
    format,
    string::{String, ToString},
};
use core::mem::take;
use evolos_device::PublicKey;
use evolos_elements::{
    content::Tone,
    flow::{At, Flow},
    scene::{Button, Look, Scene as AnyScene},
};
use evolos_protocol::{ChangeProblem, Changing, Contact, DevicesRequest, ManagerInfo};

use crate::{Action, Devices, state::Question, unit::manager_name, words::since};

type Scene<'a> = AnyScene<'a, Action>;

const CABLE: &str = "A device that does not accept the new active manager needs the cable once. \
                     Connect it to that PC by USB and pair it again. It keeps its name and its tags.";

impl Devices {
    pub(crate) fn manager(&self, wanted: impl Fn(&ManagerInfo) -> bool) -> Option<&ManagerInfo> {
        let mut managers = self.unit.iter().flat_map(|unit| &unit.managers);
        managers.find(|one| wanted(one))
    }

    pub(crate) fn is_active_there(&self) -> bool {
        let active = self.manager(|one| one.is_active);
        active.is_some_and(|one| one.contact == Contact::Connected)
    }

    /// Opens the question whether this EvolOS becomes the active manager, or the
    /// unit if it is that already.
    pub fn ask_take_over(&mut self) {
        self.ask_unit();
        if self.is_passive() {
            self.ask(Question::TakeOver);
        }
    }

    /// The person wants the manager in the open dialog to be the active one.
    pub(crate) fn change_active(&mut self) {
        let request = match self.question {
            Some(Question::Manager(key)) if !self.is_passive() => DevicesRequest::ChangeActive(key),
            Some(Question::TakeOver) if !self.is_active_there() => DevicesRequest::TakeOver,
            Some(Question::TakeOver) => match self.manager(|one| one.is_me) {
                Some(me) => DevicesRequest::ChangeActive(me.key),
                None => return,
            },
            _ => return,
        };
        self.effects.push(request);
        self.close_dialog();
        self.changing = Changing::Waiting;
        self.ask(Question::Changing);
    }

    pub(crate) fn show_changing(&mut self, changing: Changing) {
        if self.question != Some(Question::Changing) {
            return;
        }
        self.changing = changing;
        if changing == Changing::Done {
            self.ask_unit();
        }
    }

    /// Another manager took over while this one was away.
    pub(crate) fn show_overruled(&mut self, lost: &[String], more: u16) {
        let mut text = String::from(
            "Another EvolOS has become the active manager in the meantime. This one is passive now.",
        );
        if !lost.is_empty() {
            let names = lost.join(", ");
            text += &format!(
                " These devices were only in the list here: {names}. Pair them on the active \
                 manager."
            );
        }
        if more > 0 {
            text += &format!(" Devices that were only here, too, but are not named: {more}.");
        }
        self.overruled = text;
        if matches!(self.question, None | Some(Question::Changing)) {
            self.ask_unit();
        }
    }

    fn accepting(&self, one: &ManagerInfo) -> String {
        match one.known {
            Some(known) => format!("{known} of {} devices", self.all.len()),
            None => "Not known yet".into(),
        }
    }

    fn draw_readiness(&self, scene: &mut Scene, flow: &mut Flow, one: &ManagerInfo) {
        if self.all.is_empty() {
            return;
        }
        let accepting = self.accepting(one);
        flow.add(|at| scene.facts(at, &[("Accepted by", &accepting)]));
        if one.known.map(usize::from) != Some(self.all.len()) {
            flow.add(|at| scene.alert(at, Tone::Info, "", CABLE));
        }
    }

    /// The page of another EvolOS. Every manager sees how it is, and the active one can
    /// do more with it.
    pub(crate) fn draw_manager(&mut self, scene: &mut Scene, key: PublicKey) {
        let mut scroll = take(&mut self.dialog);
        if let Some(one) = self.manager(|one| one.key == key) {
            let is_ready = one.contact == Contact::Connected
                && one.has_all
                && !one.cannot_save
                && one.key == key;
            scene.dialog(&manager_name(one), &mut scroll, |scene, at| {
                let mut flow = Flow::new(at);
                flow.add(|at| self.draw_computer(scene, at, one));
                let back = Button::new(Some(Action::AskUnit), "Back", Look::Outlined);
                if self.is_passive() {
                    flow.add(|at| scene.buttons(at, &[back]));
                    return flow.height();
                }
                flow.add(|at| scene.heading(at, 3, "Your devices"));
                let state = self.manager_state(one, false);
                flow.near(|at| scene.body(at, &state));
                let text = "Only the active manager uses and changes the devices. If you make this \
                            one active, the EvolOS here becomes passive and keeps a copy.";
                flow.add(|at| scene.body(at, text));
                flow.add(|at| self.draw_part(scene, at, one));
                self.draw_readiness(scene, &mut flow, one);
                if !is_ready {
                    let text = "It can become active as soon as it is connected and has the whole \
                                list on its stick.";
                    flow.add(|at| scene.note(at, text));
                }
                flow.add(|at| {
                    let remove = Some(Action::AskRemoveManager(key));
                    let change = is_ready.then_some(Action::ChangeActive);
                    let buttons = [
                        back,
                        Button::new(remove, "Remove", Look::Danger),
                        Button::new(change, "Make it active", Look::Strong),
                        self.part_button(one),
                    ];
                    scene.buttons(at, &buttons)
                });
                flow.height()
            });
        }
        self.dialog = scroll;
    }

    /// The question on a passive manager.
    pub(crate) fn draw_take_over(&mut self, scene: &mut Scene) {
        let mut scroll = take(&mut self.dialog);
        let title = "Make this EvolOS the active manager?";
        scene.dialog(title, &mut scroll, |scene, at| {
            let mut flow = Flow::new(at);
            if self.is_active_there() {
                let text = "The active manager finishes what it is doing and sends its last \
                            changes. Then it becomes passive, and this EvolOS uses the devices.";
                flow.add(|at| scene.body(at, text));
            } else {
                let active = self.manager(|one| one.is_active);
                let contact = active.map_or(Contact::None, |one| one.contact);
                let text = match contact {
                    Contact::Lost(time) => {
                        let ago = since(Some(time), self.now).to_lowercase();
                        format!(
                            "The active manager is not connected. Last contact: {ago}. This EvolOS \
                             does not know what was changed there since then."
                        )
                    }
                    _ => "The active manager was not reached since this EvolOS started. This \
                          EvolOS does not know what was changed there since then."
                        .to_string(),
                };
                flow.add(|at| scene.body(at, &text));
                let text = "Take over only if the active manager is broken or switched off. If only \
                            the network between both is broken, two EvolOS use the same devices.";
                flow.add(|at| scene.alert(at, Tone::Warning, "", text));
            }
            if let Some(me) = self.manager(|one| one.is_me) {
                self.draw_readiness(scene, &mut flow, me);
            }
            flow.add(|at| self.draw_take_over_buttons(scene, at));
            flow.height()
        });
        self.dialog = scroll;
    }

    fn draw_take_over_buttons(&self, scene: &mut Scene, at: At) -> i32 {
        let look = if self.is_active_there() {
            Look::Strong
        } else {
            Look::Danger
        };
        let buttons = [
            Button::new(Some(Action::Cancel), "Cancel", Look::Outlined),
            Button::new(Some(Action::ChangeActive), "Take over", look),
        ];
        scene.buttons(at, &buttons)
    }

    pub(crate) fn draw_changing(&mut self, scene: &mut Scene) {
        let mut scroll = take(&mut self.dialog);
        let problem = match self.changing {
            Changing::Failed(problem) => Some(explain(problem)),
            Changing::Waiting | Changing::Done => None,
        };
        let title = match problem {
            Some(_) => "The active manager stays the same",
            None => "Changing the active manager",
        };
        scene.dialog(title, &mut scroll, |scene, at| {
            let mut flow = Flow::new(at);
            match problem {
                Some(text) => flow.add(|at| scene.alert(at, Tone::Warning, "", text)),
                None => flow.add(|at| {
                    scene.body(
                        at,
                        "Both EvolOS agree on who is active. This takes a few seconds.",
                    )
                }),
            }
            let close = Button::new(Some(Action::AskUnit), "Close", Look::Outlined);
            flow.add(|at| scene.buttons(at, &[close]));
            flow.height()
        });
        self.dialog = scroll;
    }
}

const fn explain(problem: ChangeProblem) -> &'static str {
    match problem {
        ChangeProblem::NotConnected => {
            "The two EvolOS are not connected. Is the other one switched on, and in the same \
             network?"
        }
        ChangeProblem::NotReady => {
            "The passive manager does not have the whole list yet, or the active one is still \
             busy. Try again in a moment."
        }
        ChangeProblem::CannotSave => {
            "The stick of the passive manager does not take the list, so it would lose everything \
             with a restart."
        }
        ChangeProblem::NoAnswer => "The other EvolOS did not answer in time. Try again.",
        ChangeProblem::StillThere => {
            "The active manager is connected again. Try again, and it hands over by itself."
        }
    }
}
