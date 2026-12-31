//! Which view, dialog or question a person could answer now. Whoever sees this
//! screen from another computer answers only what is still there.
//! docs/adr/0073-operate-another-evolos.md

use alloc::{collections::VecDeque, string::String};
use evolos_elements::paint::Rect;
use evolos_protocol::Scene;
use evolos_setup::{Mark, key_of};

use crate::{
    app::{Action, App, Question, View},
    hands::{Spot, Spots},
};

/// Somebody at another computer can still see a picture from a moment ago, also while a
/// list moves.
const MOST_TOLD: usize = 256;

/// Everything that makes it another scene. It never depends on the time.
#[derive(Debug, PartialEq, Eq)]
struct Outline {
    /// How far the question for the passphrase is, if it covers everything.
    unlock: Option<bool>,
    view: View,
    /// The number of the open view in a cell.
    cell: Option<u32>,
    /// What stands in its place, or above its last picture.
    notice: Option<(String, Option<Action>)>,
    question: Option<(Question, u64)>,
    menu: Option<usize>,
    /// Whether the conversation is open, and the view has the whole screen.
    line: (bool, bool),
    alert: Option<String>,
    /// The dialog or the step in a view of EvolOS itself.
    dialog: Option<u64>,
}

/// A scene that the display knows, for whoever operates this computer from another one.
struct Told {
    number: u64,
    outline: u64,
    focus: Option<Mark>,
    spots: Spots,
}

#[derive(Default)]
pub(crate) struct Seen {
    outline: Option<Outline>,
    number: u64,
    /// The newest one is at the end. Empty while nobody operates this computer.
    told: VecDeque<Told>,
}

impl Seen {
    fn find(&self, number: u64) -> Option<&Told> {
        self.told.iter().rev().find(|told| told.number == number)
    }

    /// What a person saw at this place in the scene with this number.
    pub fn spot(&self, number: u64, place: (i32, i32)) -> Option<Spot> {
        Some(self.find(number)?.spots.at(place))
    }

    /// What was open in it, and what Enter would have pressed.
    pub fn told(&self, number: u64) -> Option<(u64, Option<Mark>)> {
        let told = self.find(number)?;
        Some((told.outline, told.focus))
    }
}

impl App {
    /// What the last picture asks. Belongs right after [`App::view`].
    pub fn scene_now(&mut self) -> Scene {
        let outline = self.outline();
        let is_new = self.scene_seen.outline.as_ref() != Some(&outline);
        if is_new {
            // What is chosen in it at first, a person saw together with it.
            self.has_chosen();
        }
        let marks = self
            .is_operated()
            .then(|| (self.focus_mark(), self.spots()));
        let last = self.scene_seen.told.back();
        let has_moved = marks.as_ref().is_some_and(|(focus, spots)| {
            last.is_none_or(|last| last.focus != *focus || last.spots != *spots)
        });
        if is_new || has_moved {
            // The time comes first, so a chat that starts again repeats none.
            let now = self.now.as_millis().try_into().unwrap_or(u64::MAX - 1);
            let first = self.scene_seen.outline.is_none();
            let last = if first { now } else { self.scene_seen.number };
            self.scene_seen.number = last.saturating_add(u64::from(!first)).max(1);
            if let Some((focus, spots)) = marks {
                self.tell_scene(key_of(&outline), focus, spots);
            }
            self.scene_seen.outline = Some(outline);
        }
        if !self.is_operated() {
            self.scene_seen.told.clear();
        }
        Scene {
            number: self.scene_seen.number,
            asks: self.asks(),
        }
    }

    fn tell_scene(&mut self, outline: u64, focus: Option<Mark>, spots: Spots) {
        let seen = &mut self.scene_seen;
        if seen.told.len() == MOST_TOLD {
            seen.told.pop_front();
        }
        seen.told.push_back(Told {
            number: seen.number,
            outline,
            focus,
            spots,
        });
    }

    /// Which view, dialog and question are open now, as a number.
    pub(crate) fn outline_now(&self) -> u64 {
        key_of(&self.outline())
    }

    fn outline(&self) -> Outline {
        if self.unlock.is_open() {
            return Outline {
                unlock: Some(self.unlock.asks()),
                view: View::Chat,
                cell: None,
                notice: None,
                question: None,
                menu: None,
                line: (false, false),
                alert: None,
                dialog: None,
            };
        }
        let open = self.open.last();
        let open = open.filter(|_| matches!(self.view, View::Made(_)));
        Outline {
            unlock: None,
            view: self.view,
            cell: open.map(|open| open.content.serial),
            notice: open
                .and_then(|open| open.notice().or_else(|| open.card()))
                .map(|one| (one.title, one.button.map(|(action, _)| action))),
            question: self.question.map(|one| (one, self.content_of(one))),
            menu: self.shown,
            line: (self.line.is_open, self.line.is_full),
            alert: self.alert_to_show().map(|alert| alert.title),
            dialog: self.dialog_of_view(),
        }
    }

    /// The same card can be about something else.
    pub(crate) fn content_of(&self, question: Question) -> u64 {
        match question {
            Question::Power | Question::NewChat | Question::Call(_) | Question::Part(_) => 0,
            Question::Remote => self.number_of_manager().map_or(0, Into::into),
            Question::Automation => self.number_of_automation().map_or(0, Into::into),
            Question::Group => self.key_of_group(),
            Question::Sites => key_of(&self.web.asked.as_ref().map(|asked| asked.words())),
            Question::Share | Question::SignIn => self.sharing.question_key(),
            Question::Stopped => key_of(&self.shown_to.stopped()),
            Question::Device => key_of(&(self.arriving.key(), self.groups_on_card())),
        }
    }

    pub(crate) fn dialog_of_view(&self) -> Option<u64> {
        match self.view {
            View::Chat | View::Tasks | View::Music | View::Made(_) => None,
            View::Setup => self.setup.question_key(),
            View::Devices => self.devices.question_key(),
            View::Automation => self.automation.question_key(),
            View::Workshop => self.workshop.question_key(),
            View::Analysis => self.analysis.question_key(),
        }
    }

    /// Whether something wants an answer that no person here asked for.
    fn asks(&self) -> bool {
        if self.unlock.is_open() {
            return self.unlock.asks();
        }
        let of_card = match self.question {
            Some(
                Question::Remote | Question::Automation | Question::SignIn | Question::Stopped,
            ) => true,
            Some(Question::Device) => self.arriving.asks(),
            Some(Question::Call(_)) => self.model_wants,
            Some(Question::Sites) => self.web.asked.as_ref().is_some_and(|it| it.is_of_page()),
            Some(
                Question::Power
                | Question::NewChat
                | Question::Share
                | Question::Group
                | Question::Part(_),
            )
            | None => false,
        };
        let of_view = match self.view {
            View::Devices => self.devices.asks_by_itself(),
            View::Automation => self.automation.asks_by_itself(),
            View::Workshop => self.workshop.question_key().is_some(),
            View::Analysis => self.analysis.question_key().is_some(),
            _ => false,
        };
        of_card || of_view || self.alert_to_show().is_some()
    }
}

/// What the display has to hear before the picture with this area, and which area.
/// It hears a new scene also if nothing else has changed.
pub fn news(scene: Scene, told: &mut Option<Scene>, area: Rect) -> (Option<Scene>, Rect) {
    if *told == Some(scene) {
        return (None, area);
    }
    *told = Some(scene);
    let area = if area.is_empty() {
        Rect::new(0, 0, 1, 1)
    } else {
        area
    };
    (Some(scene), area)
}

#[cfg(test)]
mod tests;
