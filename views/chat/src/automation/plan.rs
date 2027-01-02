//! The way from a sentence to an automation. Whoever says it, a person or a model, only a
//! proposal comes of it: the person sees it in the view and saves it there.

use alloc::{
    format,
    string::{String, ToString},
};
use evolos_actions::{
    Call, NoWish, PlanWish, StartWish, about_automation, asks_for_answer, is_about_plans,
    is_only_once, may_be_later, may_be_plan, names_state, plan_wish, wanted_plan,
};
use evolos_automation_view::{Meant, NoPlan};

use crate::{
    app::{App, Author, View},
    kept::one_line,
    line::{LITTLE, MUCH, framed},
    wish,
};

const HERE: &str = "Here it is. Look at it and select Save.";
const AGAIN: &str =
    "This happens again and again, and not only once. Select Save only if you want that.";
const OVER: &str = "This time is over today. Which time do you mean?";
const NO_TIME: &str = "EvolOS does not know what time it is. Connect it to the internet, and \
    choose your time zone in Setup. Then say it again.";
const NO_PLACE: &str = "EvolOS does not know where you are, so it cannot tell when the sun rises and \
    sets. Choose your time zone in Setup, then say it again.";
const GOES: &str = "Should this automation go? Answer in the view.";
const IS_GONE: &str = "This automation does not exist any more.";
const NOT_SAVED: &str = "What is open here is not saved yet, so Cancel is enough to leave it.";
const SELECT: &str = "Select the automation that you mean, then say it again.";
/// In the empty line below the net.
const SAY: &str = "Say what should happen, or ask why";
/// Below the line in Automation, where most sentences need no model.
pub(crate) const WITHOUT_MODEL: &str =
    "Simple sentences work here. For everything else, EvolOS needs a model.";
/// The words stay so that the person can change them.
pub(crate) const NOT_SIMPLE: &str =
    "Without a model, EvolOS does not understand this sentence. Say it more simply.";
/// In the empty conversation above it.
pub(crate) const SAY_MORE: &str = "Say what should happen by itself, such as \"Turn the hall light \
    off at 22:00\". Or ask why something is on.";

/// What to do with a proposal. A model can make something that comes again out of a wish for
/// a single time.
fn here(asked: &str, wish: &PlanWish) -> &'static str {
    let comes_again = matches!(wish.start, StartWish::At { .. } | StartWish::Sun { .. });
    if comes_again && is_only_once(asked) {
        AGAIN
    } else {
        HERE
    }
}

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
            "Should it happen at sunrise or at sunset? You can also say 30 minutes before sunset."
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
        NoWish::Words => "What should EvolOS say? Up to 80 letters are possible.",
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
        NoPlan::Over => (OVER.into(), true),
        NoPlan::NoTime => (NO_TIME.into(), false),
        NoPlan::NoPlace => (NO_PLACE.into(), false),
        NoPlan::Unsaved => (
            "The automation that is open is not saved yet. Save or cancel it first, then say it \
             again."
                .into(),
            false,
        ),
        NoPlan::Saving => (
            "The automation before is still being saved. Say it again in a moment.".into(),
            false,
        ),
        NoPlan::Gone => (IS_GONE.into(), false),
        NoPlan::Full => (
            "There is no room for another automation. Remove one first, then say it again.".into(),
            false,
        ),
        NoPlan::NotNow => (
            "Automation on this EvolOS cannot save anything now.".into(),
            false,
        ),
        NoPlan::Elsewhere(Some(name)) => {
            let name = one_line(name);
            let text = format!("Automation runs on \"{name}\". Say it there.");
            (text, false)
        }
        NoPlan::Elsewhere(None) => (
            "Automation runs on another EvolOS of your unit. Say it there.".into(),
            false,
        ),
    }
}

/// Whether the person has to do something in the view before they say it again.
fn is_in_view(problem: &NoPlan) -> bool {
    matches!(problem, NoPlan::Unsaved | NoPlan::Full)
}

/// What the chat remembers for the next answer of a model.
#[derive(Default)]
pub(super) struct Talk {
    /// What was open or selected when the person asked. That can be another one before the
    /// answer.
    meant: Option<Meant>,
    /// EvolOS asked back, so the next words are about an automation too.
    asks: bool,
    /// The view has just shown something that a person has to decide.
    pub(crate) shows: bool,
}

#[cfg(test)]
impl Talk {
    pub fn select(&mut self, number: u32) {
        self.meant = Some(Meant::Plan(number));
    }
}

impl App {
    /// An order for a time of day that needs no model. Returns whether something came of it.
    pub(crate) fn order_plan(&mut self, text: &str) -> bool {
        let Some(wish) = wanted_plan(text) else {
            return false;
        };
        let has_model = self.can_ask() || self.is_model_coming();
        match self.propose_plan(&wish, Meant::New) {
            Ok(()) => {
                self.editor.clear();
                self.show_plan();
                self.hint = Some((here(text, &wish).into(), false));
            }
            // Without devices, it is about something else. A model may know the right name.
            Err(_) if !self.has_things() => return false,
            Err(NoPlan::Unknown(_)) if has_model => return false,
            Err(problem) => {
                if is_in_view(&problem) {
                    self.show_plan();
                }
                self.hint = Some((why_not(&problem).0, true));
            }
        }
        true
    }

    fn propose_plan(&mut self, wish: &PlanWish, about: Meant) -> Result<(), NoPlan> {
        // What was selected during an earlier visit says nothing about this wish.
        if self.view != View::Automation {
            self.automation.look_away();
        }
        self.tell_zone();
        // Somebody can have set the clock since the last tick.
        self.automation.set_clock(self.setup.clock.on_the_wall());
        self.automation.propose(wish, about)
    }

    /// Once it is saved or gone, nobody has to look at a proposal any more.
    pub(crate) fn end_plan_hint(&mut self) {
        let is_about = |text: &String| [HERE, AGAIN, GOES].contains(&text.as_str());
        let is_shown = self.hint.as_ref().is_some_and(|(text, _)| is_about(text));
        if is_shown && !self.automation.asks_in_net() {
            self.hint = None;
        }
    }

    fn show_plan(&mut self) {
        if self.view != View::Automation {
            self.show(View::Automation);
        }
        // In a small window, the conversation would cover the proposal.
        self.settle_line();
        // Whatever key or button somebody presses now was meant for something else. What
        // they write goes on, and else the next Tab leads to what the view asks.
        self.spend_click();
        self.leave_focus();
        self.focus = self.field().filter(|_| !self.editor.is_blank());
        self.asked_by_automation.talk.shows = true;
    }

    /// Whether a proposal or a question has come up in the view since the last time.
    pub(crate) fn has_shown_plan(&mut self) -> bool {
        core::mem::take(&mut self.asked_by_automation.talk.shows)
    }

    /// A model answered with one of the actions for automations.
    pub(crate) fn plan_of_model(&mut self, call: Call, answer: &str) {
        let meant = core::mem::take(&mut self.asked_by_automation.talk).meant;
        let (text, shows, asks) = match (call, meant) {
            (Call::RemoveAutomation, Some(Meant::Draft)) => (NOT_SAVED.into(), true, false),
            (Call::RemoveAutomation, Some(Meant::Plan(number))) => {
                if self.automation.propose_to_remove(number) {
                    (GOES.to_string(), true, false)
                } else {
                    (IS_GONE.into(), false, false)
                }
            }
            (Call::RemoveAutomation, _) | (Call::ChangeAutomation, None) => {
                (SELECT.into(), true, false)
            }
            _ => match plan_wish(answer) {
                None => (wish::UNUSABLE.into(), false, false),
                Some(Err(what)) => (missing(what).into(), false, true),
                Some(Ok(wish)) => {
                    let about = meant.filter(|_| call == Call::ChangeAutomation);
                    match self.propose_plan(&wish, about.unwrap_or_default()) {
                        Ok(()) => (here(&self.asked, &wish).into(), true, false),
                        Err(problem) => {
                            let (text, asks) = why_not(&problem);
                            (text, is_in_view(&problem), asks)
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

    /// Whether what the person asked for may be for later, so that nothing goes on at once.
    /// "The lamp" only answers a question, and then what they said before it counts too.
    pub(crate) fn asked_for_later(&self) -> bool {
        const MOST: usize = 4;
        if may_be_later(&self.asked) || names_state(&self.asked) {
            return may_be_later(&self.asked);
        }
        let messages = self.messages.iter().rev();
        let users = messages.filter(|one| one.author == Author::User);
        for one in users.take(MOST) {
            if may_be_later(&one.text) {
                return true;
            }
            if names_state(&one.text) {
                return false;
            }
        }
        false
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
            self.asked_by_automation.talk.meant = self.automation.meant();
        }
        let is_far = self.setup.models.writer.is_some();
        let rooms = self.rooms_facts(if is_far { MUCH } else { LITTLE });
        let is_meant = is_here || talk.asks || may_be_plan(question);
        if !is_meant || !self.has_things() {
            return rooms;
        }
        let net = self
            .automation
            .about_net(if is_far { MUCH } else { LITTLE });
        let mut text = rooms;
        if !is_here && !self.are_rooms_open() {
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
        let say = if self.are_rooms_open() {
            super::rooms::SAY
        } else {
            SAY
        };
        about.into_iter().chain([say.into()])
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
