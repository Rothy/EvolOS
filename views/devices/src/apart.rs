//! Lets Automation run on another EvolOS of the unit than the one that manages
//! the devices, see docs/adr/0056-automation-beside-devices.md

use alloc::format;
use core::mem::take;
use evolos_device::PublicKey;
use evolos_elements::{
    content::Tone,
    flow::{At, Flow},
    scene::{Button, Look, Scene as AnyScene},
};
use evolos_protocol::{Contact, DevicesRequest, ManagerInfo, UnitInfo};

use crate::{Action, Devices, state::Question, unit::manager_name};

type Scene<'a> = AnyScene<'a, Action>;

const RUNS_THERE: &str = "Automation runs there and uses the devices of this EvolOS.";
/// Nobody can move it while the devices change hands either, and the service does not
/// say which reason it is.
pub(crate) const NOT_THERE: &str = "Automation cannot run there right now. If this stays for more than a \
                         minute, one of the two needs the newest version of EvolOS, or this one \
                         cannot save it on its stick.";
pub(crate) const NOT_HERE: &str = "Automation cannot run here again right now. If this stays for more than a \
                        minute, this EvolOS cannot save it on its stick.";

impl Devices {
    /// The unit of this EvolOS, if it is in one.
    pub fn unit(&self) -> Option<&UnitInfo> {
        self.unit.as_ref()
    }

    /// Who runs Automation, if a person separated it from the devices.
    pub(crate) fn runs_apart(&self) -> Option<&ManagerInfo> {
        self.manager(|one| one.runs_automation && !one.is_active)
    }

    fn can_run(&self, wanted: impl Fn(&ManagerInfo) -> bool) -> Option<PublicKey> {
        let one = self.manager(|one| one.can_run_automation && wanted(one));
        one.map(|one| one.key).filter(|_| !self.is_passive())
    }

    pub(crate) fn ask_run_there(&mut self, key: PublicKey) {
        if self.can_run(|one| one.key == key).is_some() {
            self.ask(Question::RunThere(key));
        }
    }

    /// A person agreed to exactly this question.
    pub(crate) fn run_there(&mut self, key: PublicKey) {
        if let Some(key) = self.can_run(|one| one.key == key) {
            self.effects.push(DevicesRequest::RunAutomation(key));
            self.ask_unit();
        }
    }

    pub(crate) fn can_run_here(&self) -> bool {
        self.can_run(|one| one.is_me).is_some()
    }

    /// Only takes something back, so nobody is asked.
    pub(crate) fn run_here(&mut self) {
        let me = self.can_run(|one| one.is_me);
        self.effects.extend(me.map(DevicesRequest::RunAutomation));
    }

    /// Whether this one runs Automation, and why it may not be able to.
    pub(crate) fn draw_part(&self, scene: &mut Scene, at: At, one: &ManagerInfo) -> i32 {
        let mut flow = Flow::new(at);
        if one.runs_automation {
            flow.add(|at| scene.body(at, RUNS_THERE));
            if self.can_run(|one| one.is_me).is_none() {
                flow.add(|at| scene.note(at, NOT_HERE));
            }
        } else if one.contact == Contact::Connected && one.has_all && !one.can_run_automation {
            flow.add(|at| scene.note(at, NOT_THERE));
        }
        flow.height()
    }

    /// On the page of another EvolOS.
    pub(crate) fn part_button(&self, one: &ManagerInfo) -> Button<'static, Action> {
        let (action, label) = if one.runs_automation {
            let me = self.can_run(|one| one.is_me);
            (me.map(|_| Action::RunHere), "Run it here")
        } else {
            let there = self.can_run(|other| other.key == one.key);
            (there.map(Action::AskRunThere), "Run Automation there")
        };
        Button::new(action, label, Look::Outlined)
    }

    pub(crate) fn draw_run_there(&mut self, scene: &mut Scene, key: PublicKey) {
        let mut scroll = take(&mut self.dialog);
        if let Some(one) = self.manager(|one| one.key == key) {
            let name = manager_name(one);
            let is_away = one.contact != Contact::Connected;
            let agree = self.can_run(|one| one.key == key).map(|_| Action::Agree);
            let title = "Run Automation on another EvolOS?";
            scene.dialog(title, &mut scroll, |scene, at| {
                let mut flow = Flow::new(at);
                flow.add(|at| scene.facts(at, &[("EvolOS", &name)]));
                let text = "You then use the list of your things there, and nowhere else. \
                            Questions about what can do harm appear there, too. Your devices stay \
                            with this EvolOS, so both have to be switched on.";
                flow.add(|at| scene.body(at, text));
                if is_away {
                    let text = format!("{name} is not connected any more.");
                    flow.add(|at| scene.alert(at, Tone::Warning, "", &text));
                } else if agree.is_none() {
                    flow.add(|at| scene.note(at, NOT_THERE));
                }
                flow.add(|at| {
                    let buttons = [
                        Button::new(Some(Action::Cancel), "Cancel", Look::Outlined),
                        Button::new(agree, "Run it there", Look::Strong),
                    ];
                    scene.buttons(at, &buttons)
                });
                flow.height()
            });
        }
        self.dialog = scroll;
    }
}
