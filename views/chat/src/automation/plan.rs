//! The way from a sentence to an automation. Whoever says it, a person or a model, only a
//! proposal comes of it: the person sees it in the view and saves it there.

use alloc::{
    format,
    string::{String, ToString},
};
use evolos_actions::{
    Call, NoWish, about_automation, asks_for_answer, is_about_plans, plan_wish, wanted_plan,
};
use evolos_automation_view::NoPlan;

use crate::{
    app::{App, View},
    kept::one_line,
    line::{LITTLE, MUCH, framed},
    wish,
};

const HERE: &str = "Here it is. Look at it and select Save.";
const GOES: &str = "Should this automation go? Answer in the view.";
const IS_GONE: &str = "This automation does not exist any more.";
const SELECT: &str = "Select the automation that you mean, then say it again.";
/// In the empty line below the net.
const SAY: &str = "Say what should happen, or ask why";
/// In the empty conversation above it.
pub(crate) const SAY_MORE: &str = "Say what should happen by itself, such as \"Turn the hall light \
    off at 22:00\". Or ask why something is on.";

fn say_about(name: &str) -> String {
    format!("Say what should happen, or ask why. EvolOS knows that you mean: {name}")
}

/// At most one question, and what an answer can look like.
pub(super) fn missing(what: NoWish) -> &'static str {
    match what {
        NoWish::Start => {
            "When should it happen? Say a time such as 22:00 or 7 pm, or name a contact or a value."
        }
        NoWish::Sun => {
            "Sunrise and sunset cannot start anything yet. Which time should it be instead?"
        }
        NoWish::State => {
            "How should the contact or the value be? Say on or off, or a limit such as above 25."
        }
        NoWish::Days => "On which days? Say for example every day, or Monday to Friday.",
        NoWish::DaysWithoutTime => {
            "Only a time of day can have days. At which time should it happen?"
        }
        NoWish::OnlyWithoutTime => {
            "Should it happen at a time of day, or because of a contact or a value?"
        }
        NoWish::Between => "From when to when should it count? Say for example from 22:00 to 6:00.",
        NoWish::Target => "What should be switched? Say the name of an output or a group.",
        NoWish::Does => "Should it turn on, turn off or change?",
        NoWish::Long => "For how long should it stay on? Up to a day is possible.",
        NoWish::OnlyOnForAWhile => {
            "Only something that turns on can go back by itself. Should it turn on for this time?"
        }
        NoWish::WhileATime => "A time of day is over at once. For how long should it stay on?",
    }
}

/// What the person reads, and whether it is a question.
pub(super) fn why_not(problem: &NoPlan) -> (String, bool) {
    match problem {
        NoPlan::Unknown(name) => {
            let name = one_line(name);
            let text = format!("Nothing in this net is called \"{name}\". What do you mean?");
            (text, true)
        }
        NoPlan::Several(name) => {
            let name = one_line(name);
            let text = format!("Several things are called \"{name}\". Which one do you mean?");
            (text, true)
        }
        NoPlan::Unfit(name) => {
            let name = one_line(name);
            let text = format!(
                "\"{name}\" cannot be used like this. An output switches by itself only if you \
                 said that it is harmless."
            );
            (text, false)
        }
        NoPlan::NotNow => (
            "Automation on this EvolOS cannot save anything now.".into(),
            false,
        ),
    }
}

/// What the chat remembers for the next answer of a model.
#[derive(Default)]
pub(super) struct Talk {
    /// Selected when the person asked. They can select another one before the answer.
    selected: Option<u32>,
    /// EvolOS asked back, so the next words are about an automation too.
    asks: bool,
}

#[cfg(test)]
impl Talk {
    pub fn select(&mut self, number: u32) {
        self.selected = Some(number);
    }
}

impl App {
    /// An order for a time of day that needs no model. Returns whether something came of it.
    pub(crate) fn order_plan(&mut self, text: &str) -> bool {
        let Some(wish) = wanted_plan(text) else {
            return false;
        };
        let has_model = self.can_ask() || self.is_model_coming();
        match self.automation.propose(&wish, None) {
            Ok(()) => {
                self.editor.clear();
                self.show_plan();
                self.hint = Some((HERE.into(), false));
            }
            // Without devices, it is about something else. A model may know the right name.
            Err(_) if !self.has_things() => return false,
            Err(NoPlan::Unknown(_)) if has_model => return false,
            Err(problem) => self.hint = Some((why_not(&problem).0, true)),
        }
        true
    }

    fn show_plan(&mut self) {
        if self.view != View::Automation {
            self.show(View::Automation);
        }
        // In a small window, the conversation would cover the proposal.
        self.settle_line();
    }

    /// A model answered with one of the actions for automations.
    pub(crate) fn plan_of_model(&mut self, call: Call, answer: &str) {
        let selected = core::mem::take(&mut self.asked_by_automation.talk).selected;
        let (text, shows, asks) = match (call, selected) {
            (Call::RemoveAutomation, Some(number)) => {
                if self.automation.propose_to_remove(number) {
                    (GOES.to_string(), true, false)
                } else {
                    (IS_GONE.into(), false, false)
                }
            }
            (Call::RemoveAutomation | Call::ChangeAutomation, None) => (SELECT.into(), true, false),
            _ => match plan_wish(answer) {
                None => (wish::UNUSABLE.into(), false, false),
                Some(Err(what)) => (missing(what).into(), false, true),
                Some(Ok(wish)) => {
                    let changes = selected.filter(|_| call == Call::ChangeAutomation);
                    match self.automation.propose(&wish, changes) {
                        Ok(()) => (HERE.into(), true, false),
                        Err(problem) => {
                            let (text, asks) = why_not(&problem);
                            (text, false, asks)
                        }
                    }
                }
            },
        };
        self.asked_by_automation.talk.asks = asks;
        self.did = Some(wish::did(&self.asked, &text));
        if shows {
            self.show_plan();
            if !self.line.is_open {
                self.hint = Some((text.clone(), false));
            }
        }
        if let Some(message) = self.messages.last_mut() {
            message.text = text;
        }
    }

    /// Whether a model should hear of the automations, wherever the person writes this.
    pub(crate) fn is_about_net(&self, text: &str) -> bool {
        is_about_plans(text) && self.has_things()
    }

    /// Without anything to switch or to measure, no automation is possible.
    pub(crate) fn has_things(&self) -> bool {
        self.devices.functions().next().is_some()
    }

    /// The net, and not the page with all things behind it.
    pub(crate) fn is_net_open(&self) -> bool {
        self.view == View::Automation && self.automation.shows_net() && self.has_things()
    }

    /// What a model should know about them before this question, and what it can do. What
    /// the open view shows is said with it. Also remembers what is selected now.
    pub(crate) fn plan_facts(&mut self, question: &str) -> String {
        let is_here = self.is_net_open();
        let talk = core::mem::take(&mut self.asked_by_automation.talk);
        if is_here {
            self.asked_by_automation.talk.selected = self.automation.selected_plan();
        }
        let is_meant = is_here || talk.asks || is_about_plans(question);
        if !is_meant || !self.has_things() {
            return String::new();
        }
        let is_far = self.setup.models.writer.is_some();
        let net = self
            .automation
            .about_net(if is_far { MUCH } else { LITTLE });
        let mut text = String::new();
        if !is_here {
            text += &framed("There is a view with my automations.", &net);
        }
        // A small model reads slowly, and "Why is this on?" needs no action.
        if is_far || !asks_for_answer(question) {
            text += &about_automation();
        }
        text
    }

    /// What the empty line says, from the most helpful to the shortest.
    pub(crate) fn words_for_net(&self) -> impl Iterator<Item = String> + use<> {
        // On the page with all things, nobody sees what is selected.
        let name = self.automation.selected_name();
        let name = name.filter(|_| self.is_net_open());
        let about = name.map(|name| say_about(&one_line(&name)));
        about.into_iter().chain([SAY.into()])
    }

    pub(crate) fn forget_plan_talk(&mut self) {
        self.asked_by_automation.talk = Talk::default();
    }

    /// Automation needs the zone for each time of day, and its view passes on what is new.
    /// Before the settings are read, nobody knows which one the person chose.
    pub(crate) fn tell_zone(&mut self) {
        if self.has_settings {
            self.automation.set_zone(self.setup.clock.zone.name);
        }
    }
}
