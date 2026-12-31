//! What the other computers of the unit may do here. A person at this computer
//! chooses it once, and can change it only here.
//! See docs/adr/0073-operate-another-evolos.md

use alloc::{format, string::String};
use core::mem::take;
use evolos_elements::{
    content::Tone,
    flow::{At, Flow},
    scene::{Button, Look, Scene as AnyScene},
    select::Choice as Segment,
};
use evolos_protocol::{Choice, DevicesRequest, RemoteChoice, What};

use crate::{Action, Devices, state::Question};

type Scene<'a> = AnyScene<'a, Action>;

const CHOICES: [(Choice, &str); 3] = [
    (Choice::Never, "Never"),
    (Choice::Ask, "Ask here"),
    (Choice::Always, "Always"),
];

/// What the service said last.
#[derive(Clone, Copy)]
struct Known {
    choice: RemoteChoice,
    was_asked: bool,
    can_save: bool,
}

#[derive(Default)]
pub(crate) struct Access {
    known: Option<Known>,
    /// What is selected in the open question. It begins with nothing.
    see: Option<Choice>,
    operate: Option<Choice>,
    /// Another computer and this one have just become a unit, and nobody was asked.
    has_joined: bool,
    /// Where the question leads to when it is over.
    leads_to_unit: bool,
    /// Nobody opened the question.
    came_by_itself: bool,
}

impl Access {
    pub fn came_by_itself(&self) -> bool {
        self.came_by_itself
    }

    /// Whoever may operate a computer sees its screen, too. So one choice moves the
    /// other one, and the person sees what is going to be saved.
    fn select(&mut self, what: What, choice: Choice) {
        match what {
            What::See => {
                self.see = Some(choice);
                self.operate = match self.operate {
                    _ if choice == Choice::Never => Some(choice),
                    operate => operate.map(|one| one.min(choice)),
                };
            }
            What::Operate => {
                self.operate = Some(choice);
                self.see = match self.see {
                    None if choice == Choice::Never => None,
                    see => see.max(Some(choice)),
                };
            }
        }
    }

    fn selected(&self) -> Option<RemoteChoice> {
        Some(RemoteChoice::new(self.see?, self.operate?))
    }
}

impl Devices {
    pub(crate) fn show_access(&mut self, choice: RemoteChoice, was_asked: bool, can_save: bool) {
        self.access.known = self.unit.as_ref().map(|_| Known {
            choice,
            was_asked,
            can_save,
        });
        self.access.has_joined &= !was_asked;
        self.ask_waiting();
    }

    /// Two computers have just become a unit.
    pub(crate) fn has_joined(&mut self) {
        self.access.has_joined = self.access.known.is_none_or(|known| !known.was_asked);
        self.ask_waiting();
    }

    /// What the others may do here, once the service has said it.
    pub fn allows(&self, what: What) -> Option<Choice> {
        Some(self.access.known?.choice.of(what))
    }

    /// Nobody may do more here than this.
    pub fn allow_at_most(&mut self, most: Choice) {
        if let Some(known) = &mut self.access.known {
            let [see, operate] = [What::See, What::Operate].map(|what| known.choice.of(what));
            (known.choice, known.was_asked) =
                (RemoteChoice::new(see.min(most), operate.min(most)), true);
            let choice = known.choice;
            self.effects.push(DevicesRequest::AllowRemote(choice));
        }
    }

    pub(crate) fn knows_access(&self) -> bool {
        self.access.known.is_some()
    }

    /// Without a unit, there is nobody to allow something.
    pub(crate) fn forget_access(&mut self) {
        self.access = Access::default();
        if self.question == Some(Question::Access) {
            self.close_dialog();
        }
    }

    /// Asks once, as soon as there is another computer. If nothing can be saved, only
    /// joining is a reason, or the question would come with each start.
    pub(crate) fn ask_waiting(&mut self) {
        let Some(known) = self.access.known.filter(|known| !known.was_asked) else {
            return;
        };
        let has_joined = self.access.has_joined;
        let has_others = self.manager(|one| !one.is_me).is_some();
        let is_free = match self.question {
            None => true,
            // It opened by itself just now, to show that joining worked.
            Some(Question::Unit) => has_joined && self.draft.saving.is_none(),
            _ => false,
        };
        if !has_others || !is_free || !(has_joined || known.can_save) {
            return;
        }
        self.open_access();
        self.access.leads_to_unit = has_joined;
        self.access.came_by_itself = true;
        // Whoever presses Enter at this moment must not answer by accident.
        self.focus = None;
    }

    /// From the unit.
    pub(crate) fn ask_access(&mut self) {
        if self.access.known.is_some() {
            self.open_access();
            self.access.leads_to_unit = true;
            self.access.came_by_itself = false;
        }
    }

    fn open_access(&mut self) {
        let known = self.access.known.filter(|known| known.was_asked);
        let of = |what| known.map(|known| known.choice.of(what));
        (self.access.see, self.access.operate) = (of(What::See), of(What::Operate));
        self.close_dialog();
        self.ask(Question::Access);
    }

    pub(crate) fn select_access(&mut self, what: What, choice: Choice) {
        if self.question == Some(Question::Access) {
            self.access.select(what, choice);
        }
    }

    /// Whether somebody could do more here with what is selected in the open question.
    pub fn allows_more(&self) -> bool {
        if self.question != Some(Question::Access) {
            return false;
        }
        let known = self.access.known.map(|known| known.choice);
        let known = known.unwrap_or_default();
        self.access.selected().is_some_and(|new| {
            let all = [What::See, What::Operate];
            all.into_iter().any(|what| new.of(what) > known.of(what))
        })
    }

    /// The open question can only be answered at this computer. It says so until it is
    /// another one.
    pub fn says_only_here(&mut self) {
        self.needs_a_hand = true;
    }

    pub(crate) fn draw_needs_a_hand(&self, scene: &mut Scene, flow: &mut Flow) {
        if self.needs_a_hand {
            let text = "Only somebody who sits at this computer can agree to this.";
            flow.add(|at| scene.alert(at, Tone::Warning, "", text));
        }
    }

    pub(crate) fn save_access(&mut self) {
        if let Some(choice) = self.access.selected() {
            self.allow_access(choice);
        }
    }

    /// Whoever closes the question for the first time has chosen never.
    pub(crate) fn close_access(&mut self) {
        match self.access.known {
            Some(known) if !known.was_asked => self.allow_access(RemoteChoice::default()),
            _ => self.leave_access(),
        }
    }

    fn allow_access(&mut self, choice: RemoteChoice) {
        self.effects.push(DevicesRequest::AllowRemote(choice));
        if let Some(known) = &mut self.access.known {
            (known.choice, known.was_asked) = (choice, true);
        }
        self.leave_access();
    }

    fn leave_access(&mut self) {
        self.access.has_joined = false;
        self.close_dialog();
        if take(&mut self.access.leads_to_unit) {
            self.ask_unit();
        }
    }

    pub(crate) fn draw_access_question(&mut self, scene: &mut Scene) {
        let mut scroll = take(&mut self.dialog);
        let access = &self.access;
        let unit = self.unit.as_ref().map_or("", |unit| &unit.name);
        let was_asked = access.known.is_some_and(|known| known.was_asked);
        let can_save = access.known.is_none_or(|known| known.can_save);
        let title = format!("What may the other computers of {unit} do here?");
        let draw = |scene: &mut Scene, at: At, what, selected: Option<Choice>| {
            let choices =
                CHOICES.map(|(one, name)| Segment::new(name, Some(Action::Allowed(what, one))));
            let place = CHOICES.iter().position(|(one, _)| Some(*one) == selected);
            scene.segments(at, name_of(what), &choices, place)
        };
        scene.dialog(&title, &mut scroll, |scene, at| {
            let mut flow = Flow::new(at);
            if access.has_joined {
                let text = self.joined_text(unit);
                flow.add(|at| scene.alert(at, Tone::Success, "", &text));
            }
            if self.is_operated() {
                let text = "If you allow less than now, this connection ends. After that, only \
                            somebody who sits at this computer can allow more again.";
                flow.add(|at| scene.alert(at, Tone::Warning, "", text));
            } else {
                let text = "Somebody at another computer can then help with this one from there. \
                            You can change this at any time, but only here.";
                flow.add(|at| scene.body(at, text));
            }
            flow.add(|at| draw(scene, at, What::Operate, access.operate));
            let text = "They use mouse and keyboard here and can do all that you can do, also \
                        restart this computer and install new versions.";
            flow.near(|at| scene.note(at, text));
            flow.add(|at| draw(scene, at, What::See, access.see));
            let text = "They see everything that you see here, also your messages and codes. A sign \
                        on the screen says so as long as it lasts.";
            flow.near(|at| scene.note(at, text));
            let text = "With \"Ask here\", somebody here has to agree each time. \"Always\" also works \
                        when nobody is here. Choose \"Never\" if you do not know who uses the \
                        other computers.";
            flow.add(|at| scene.body(at, text));
            if !can_save {
                let text = "EvolOS cannot save this now. Your choice counts until the next start.";
                flow.add(|at| scene.alert(at, Tone::Warning, "", text));
            }
            self.draw_needs_a_hand(scene, &mut flow);
            flow.add(|at| {
                let close = if was_asked { "Cancel" } else { "Allow nothing" };
                let save = access.selected().map(|_| Action::Save);
                let buttons = [
                    Button::new(Some(Action::Cancel), close, Look::Outlined),
                    Button::new(save, "Save", Look::Strong),
                ];
                scene.buttons(at, &buttons)
            });
            flow.height()
        });
        self.dialog = scroll;
    }

    fn joined_text(&self, unit: &str) -> String {
        // Who keeps the list says nothing about who has just joined.
        if self.has_allowed {
            format!("The other computer belongs to {unit} now.")
        } else {
            format!("This computer belongs to {unit} now.")
        }
    }

    /// In the unit, with the way to change it.
    pub(crate) fn draw_access(&self, scene: &mut Scene, at: At) -> i32 {
        let Some(known) = self.access.known else {
            return 0;
        };
        let facts = [What::Operate, What::See].map(|what| {
            let choice = known.choice.of(what);
            let name = CHOICES.iter().find(|(one, _)| *one == choice);
            (name_of(what), name.map_or("", |(_, name)| *name))
        });
        let mut flow = Flow::new(at);
        flow.add(|at| scene.heading(at, 3, "What the others may do here"));
        flow.near(|at| scene.facts(at, &facts));
        flow.add(|at| {
            let change = Some(Action::AskAccess);
            scene.buttons(at, &[Button::new(change, "Change this", Look::Outlined)])
        });
        flow.height()
    }
}

const fn name_of(what: What) -> &'static str {
    match what {
        What::See => "See this screen",
        What::Operate => "Operate this computer",
    }
}
