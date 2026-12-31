//! How two people let another EvolOS join a unit: one try, the same digits on
//! both screens, and a yes on both sides. See docs/adr/0051-units.md

use alloc::{format, string::String, vec::Vec};
use core::mem::take;
use evolos_elements::{
    content::Tone,
    flow::Flow,
    list::Entry,
    scene::{Button, Look, Scene as AnyScene},
};
use evolos_protocol::{DevicesRequest, JoinProblem, Joining, unit_name};

use crate::{Action, Devices, Field, setup::field, state::Question, unit::NAME_RULE};

type Scene<'a> = AnyScene<'a, Action>;

impl Devices {
    pub fn find_units(&mut self) {
        self.close_dialog();
        self.ask(Question::Units);
        self.units.clear();
        self.finds_units = self.can_join();
        if self.finds_units {
            self.effects.push(DevicesRequest::FindUnits);
        }
    }

    fn can_join(&self) -> bool {
        self.all.is_empty() && self.unit.is_none()
    }

    pub(crate) fn join(&mut self, place: usize) {
        if self.question != Some(Question::Units) {
            return;
        }
        if let Some((id, _)) = self.units.get(place) {
            self.effects.push(DevicesRequest::JoinUnit(*id));
            self.has_allowed = false;
            self.meet(Joining::Connecting);
        }
    }

    fn meet(&mut self, joining: Joining) {
        self.close_dialog();
        self.joining = Some(joining);
        self.ask(Question::Meeting);
    }

    pub(crate) fn ask_allow(&mut self) {
        self.close_dialog();
        self.ask(Question::Allow);
        self.focus = Some(Action::Write(Field::Unit));
    }

    pub(crate) fn allow_joining(&mut self) -> Result<(), String> {
        let name = unit_name(&self.draft.unit.text()).ok_or(NAME_RULE)?;
        self.effects.push(DevicesRequest::AllowJoin(name));
        self.has_allowed = true;
        self.meet(Joining::Allowed);
        Ok(())
    }

    pub(crate) fn same_digits(&mut self) {
        if let Some(Joining::Digits(_)) = self.joining
            && self.question == Some(Question::Meeting)
        {
            self.effects.push(DevicesRequest::SameDigits);
        }
    }

    /// Whether the service still does something for it.
    pub(crate) fn is_joining(&self) -> bool {
        !matches!(
            self.joining,
            None | Some(Joining::Joined | Joining::Failed(_))
        )
    }

    /// Whoever closed the dialog does not want to hear of it any more.
    pub(crate) fn show_joining(&mut self, joining: Joining) {
        if self.question != Some(Question::Meeting) {
            return;
        }
        self.joining = Some(joining);
        self.needs_a_hand = false;
        if joining == Joining::Joined {
            self.ask_unit();
        }
        // Whoever presses a key at this moment must not agree by accident.
        self.focus = Some(Action::Cancel);
        if joining == Joining::Joined {
            self.has_joined();
        }
    }

    /// The units in the network, to choose one.
    pub(crate) fn draw_units(&mut self, scene: &mut Scene) {
        let mut scroll = take(&mut self.dialog);
        let entries: Vec<Entry<Action>> = self
            .units
            .iter()
            .enumerate()
            .map(|(place, (_, name))| Entry {
                title: name,
                action: Some(Action::Join(place)),
                ..Entry::default()
            })
            .collect();
        scene.dialog("Join a unit", &mut scroll, |scene, at| {
            let mut flow = Flow::new(at);
            if !self.can_join() {
                let text = "Only an EvolOS without devices and without a unit can join. Remove \
                            them here first, and pair the devices again on a computer of the unit.";
                flow.add(|at| scene.body(at, text));
            } else {
                let text = "You can then use and change all devices of the unit here, too. First \
                            select \"Let another EvolOS join\" in the unit on the computer that \
                            keeps the list. Then select the unit here.";
                flow.add(|at| scene.body(at, text));
                if !entries.is_empty() {
                    flow.add(|at| scene.list(at, &entries));
                }
                if self.finds_units {
                    flow.add(|at| scene.note(at, "Looking for units in your network"));
                } else if entries.is_empty() {
                    let text = "No unit was found. Both PCs have to be in the same network.";
                    flow.add(|at| scene.alert(at, Tone::Info, "", text));
                }
            }
            flow.add(|at| {
                let cancel = Button::new(Some(Action::Cancel), "Cancel", Look::Outlined);
                let again = (!self.finds_units).then_some(Action::FindUnits);
                let again = Button::new(again, "Search again", Look::Outlined);
                let count = if self.can_join() { 2 } else { 1 };
                scene.buttons(at, &[cancel, again][..count])
            });
            flow.height()
        });
        self.dialog = scroll;
    }

    /// The name for the other EvolOS.
    pub(crate) fn draw_allow(&mut self, scene: &mut Scene) {
        let mut scroll = take(&mut self.dialog);
        let mut draft = take(&mut self.draft);
        scene.dialog("Let another EvolOS join", &mut scroll, |scene, at| {
            let mut flow = Flow::new(at);
            let text = "It can then change all your devices, and gets your list with their names. \
                        Your keys for models stay here.";
            flow.add(|at| self.draw_why_not(scene, at));
            flow.add(|at| scene.body(at, text));
            if !draft.problem.is_empty() {
                flow.add(|at| scene.alert(at, Tone::Warning, "", &draft.problem));
            }
            let label = ("Name for the other EvolOS", "Kitchen PC");
            flow.add(|at| field(scene, at, label, &mut draft.unit, Field::Unit));
            flow.add(|at| {
                let cancel = Button::new(Some(Action::Cancel), "Cancel", Look::Outlined);
                let allow = self.if_may(Action::Save);
                let allow = Button::new(allow, "Allow one try", Look::Strong);
                scene.buttons(at, &[cancel, allow])
            });
            flow.height()
        });
        self.draft = draft;
        self.dialog = scroll;
    }

    pub(crate) fn draw_meeting(&mut self, scene: &mut Scene) {
        let mut scroll = take(&mut self.dialog);
        let has_allowed = self.has_allowed;
        let title = match self.joining {
            Some(Joining::Digits(_)) => "Do both screens show the same digits?",
            Some(Joining::Failed(_)) => "The other EvolOS did not join",
            _ if has_allowed => "Let another EvolOS join",
            _ => "Join a unit",
        };
        let title = match self.joining {
            Some(Joining::Failed(_)) if !has_allowed => "This EvolOS did not join",
            _ => title,
        };
        scene.dialog(title, &mut scroll, |scene, at| {
            let mut flow = Flow::new(at);
            let cancel = Button::new(Some(Action::Cancel), "Cancel", Look::Outlined);
            match self.joining {
                Some(Joining::Allowed) | None => {
                    let text = "Write \"Join a unit\" on the other EvolOS now. It has one try in the \
                                next five minutes.";
                    flow.add(|at| scene.body(at, text));
                    flow.add(|at| scene.buttons(at, &[cancel]));
                }
                Some(Joining::Connecting | Joining::Joined) => {
                    flow.add(|at| scene.body(at, "Connecting to the other EvolOS"));
                    flow.add(|at| scene.buttons(at, &[cancel]));
                }
                Some(Joining::Digits(digits)) => {
                    flow.add(|at| scene.heading(at, 1, &spaced(digits)));
                    let text = "Compare them with the other screen. If they are different, somebody \
                                is between the two PCs.";
                    flow.add(|at| scene.body(at, text));
                    self.draw_needs_a_hand(scene, &mut flow);
                    flow.add(|at| {
                        let no = Action::Cancel;
                        let no = Button::new(Some(no), "They are different", Look::Outlined);
                        let yes = Action::SameDigits;
                        let yes = Button::new(Some(yes), "They are the same", Look::Strong);
                        scene.buttons(at, &[no, yes])
                    });
                }
                Some(Joining::OtherScreen) => {
                    let text = "Now answer the question on the other screen, too.";
                    flow.add(|at| scene.body(at, text));
                    flow.add(|at| scene.buttons(at, &[cancel]));
                }
                Some(Joining::Failed(problem)) => {
                    flow.add(|at| scene.alert(at, Tone::Warning, "", explain(problem)));
                    let (action, label) = if has_allowed {
                        (Action::AskAllow, "Allow another try")
                    } else {
                        (Action::FindUnits, "Search again")
                    };
                    flow.add(|at| {
                        let close = Button::new(Some(Action::Cancel), "Close", Look::Outlined);
                        let again = Button::new(Some(action), label, Look::Strong);
                        scene.buttons(at, &[close, again])
                    });
                }
            }
            flow.height()
        });
        self.dialog = scroll;
    }
}

/// Six digits in two groups, which are easier to compare.
fn spaced(digits: u32) -> String {
    format!("{:03} {:03}", digits / 1000 % 1000, digits % 1000)
}

const fn explain(problem: JoinProblem) -> &'static str {
    match problem {
        JoinProblem::Unreachable => "The other EvolOS did not answer. Is it still switched on?",
        JoinProblem::NotAllowed => {
            "Nobody has allowed this on the computer that keeps the list, or the one try is used \
             up. Select \"Let another EvolOS join\" there, and then try again."
        }
        JoinProblem::Stopped => "The other side ended it.",
        JoinProblem::TimedOut => "It took too long. Nothing was changed.",
        JoinProblem::Nonsense => {
            "The other side answered something that makes no sense. Do both have the same version \
             of EvolOS?"
        }
        JoinProblem::NotEmpty => {
            "Only an EvolOS without devices and without a unit can join another one."
        }
        JoinProblem::NoKey => {
            "This PC offers no secure random numbers, or the list on its stick cannot be used."
        }
        JoinProblem::Full => "A unit has at most four managers.",
        JoinProblem::Name => NAME_RULE,
    }
}
