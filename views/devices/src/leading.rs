//! How a person lets another computer keep the list, planned or because the one that did
//! is gone. See docs/adr/0051-units.md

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
    scene::{Button, Look, Scene as AnyScene},
};
use evolos_protocol::{ChangeProblem, Changing, Contact, DevicesRequest, ManagerInfo};

use crate::{Action, Devices, state::Question, unit::manager_name, words::since};

type Scene<'a> = AnyScene<'a, Action>;

const CABLE: &str = "A device that does not accept the new computer needs the cable once. Connect \
                     it to that PC by USB and pair it again. It keeps its name and its tags.";

/// On the page of another computer, where the list is not there or is.
const LIST_HERE: &str = "This computer keeps the list of your devices and talks to them. The list \
                         can move to another computer.";
const LIST_THERE: &str = "It keeps the list of your devices and talks to them. The list can move \
                          to another computer.";

impl Devices {
    pub(crate) fn manager(&self, wanted: impl Fn(&ManagerInfo) -> bool) -> Option<&ManagerInfo> {
        let mut managers = self.unit.iter().flat_map(|unit| &unit.managers);
        managers.find(|one| wanted(one))
    }

    pub(crate) fn is_active_there(&self) -> bool {
        let active = self.manager(|one| one.is_active);
        active.is_some_and(|one| one.contact == Contact::Connected)
    }

    /// Opens the question whether this computer should keep the list, or the unit if it
    /// does that already.
    pub fn ask_take_over(&mut self) {
        self.ask_unit();
        if self.is_passive() {
            self.ask(Question::TakeOver);
        }
    }

    /// The person wants the computer in the open dialog to keep the list.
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
        let mut text = String::from("Another computer keeps the list now.");
        if !lost.is_empty() {
            let names = lost.join(", ");
            text += &format!(
                " These devices were only in the list here: {names}. Pair them again on any \
                 computer of the unit."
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

    /// The page of another EvolOS. Every manager sees how it is, and the one with the list
    /// can do more with it.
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
                let mut buttons =
                    Vec::from([Button::new(Some(Action::AskUnit), "Back", Look::Outlined)]);
                let remove = Action::AskRemoveManager(key);
                if self.can_remove(key) && self.may(remove) {
                    buttons.push(Button::new(Some(remove), "Remove", Look::Danger));
                }
                if !self.keeps_list() {
                    if one.is_active {
                        flow.add(|at| scene.heading(at, 3, "Your devices"));
                        let state = self.manager_state(one);
                        flow.near(|at| scene.body(at, &state));
                        flow.add(|at| scene.body(at, LIST_THERE));
                    }
                    flow.add(|at| scene.buttons(at, &buttons));
                    return flow.height();
                }
                flow.add(|at| scene.heading(at, 3, "Your devices"));
                let state = self.manager_state(one);
                flow.near(|at| scene.body(at, &state));
                flow.add(|at| scene.body(at, LIST_HERE));
                flow.add(|at| self.draw_part(scene, at, one));
                self.draw_readiness(scene, &mut flow, one);
                if !is_ready {
                    let text = "It can keep the list as soon as it is connected and has all of it \
                                on its stick.";
                    flow.add(|at| scene.note(at, text));
                }
                let change = is_ready.then_some(Action::ChangeActive);
                buttons.push(Button::new(change, "Let it keep the list", Look::Strong));
                buttons.push(self.part_button(one));
                flow.add(|at| scene.buttons(at, &buttons));
                flow.height()
            });
        }
        self.dialog = scroll;
    }

    /// The question on a computer without the list.
    pub(crate) fn draw_take_over(&mut self, scene: &mut Scene) {
        let mut scroll = take(&mut self.dialog);
        let title = "Let this computer keep the list?";
        scene.dialog(title, &mut scroll, |scene, at| {
            let mut flow = Flow::new(at);
            if self.is_active_there() {
                let text = "The computer that keeps your list finishes what it is doing and sends \
                            its last changes. Then this one keeps the list and talks to your \
                            devices.";
                flow.add(|at| scene.body(at, text));
            } else {
                let active = self.manager(|one| one.is_active);
                let contact = active.map_or(Contact::None, |one| one.contact);
                let text = match contact {
                    Contact::Lost(time) => {
                        let ago = since(Some(time), self.now).to_lowercase();
                        format!(
                            "The computer that keeps your list is not connected. Last contact: \
                             {ago}. This one does not know what was changed there since then."
                        )
                    }
                    _ => "The computer that keeps your list was not reached since this one \
                          started. This one does not know what was changed there since then."
                        .to_string(),
                };
                flow.add(|at| scene.body(at, &text));
                let text = "Take over only if that computer is broken or switched off. If only the \
                            network between both is broken, two computers talk to the same \
                            devices, and some changes get lost.";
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
            Some(_) => "The list stays where it is",
            None => "Your list moves to another computer",
        };
        scene.dialog(title, &mut scroll, |scene, at| {
            let mut flow = Flow::new(at);
            match problem {
                Some(text) => flow.add(|at| scene.alert(at, Tone::Warning, "", text)),
                None => flow.add(|at| {
                    scene.body(
                        at,
                        "Both computers agree on who keeps it. This takes a few seconds.",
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
            "One of the two does not have the whole list yet, or the other one is still busy. Try \
             again in a moment."
        }
        ChangeProblem::CannotSave => {
            "The stick of the computer that should keep the list does not take it, so a restart \
             would lose everything."
        }
        ChangeProblem::NoAnswer => "The other EvolOS did not answer in time. Try again.",
        ChangeProblem::StillThere => {
            "The computer that keeps your list is connected again. Try again, and it hands over \
             by itself."
        }
    }
}
