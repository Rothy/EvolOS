//! What is where on the screen, and what it would do.

use alloc::vec::Vec;
use evolos_elements::paint::Rect;
use evolos_setup::{Mark, Marked, key_of};

use crate::app::{Action, App, View};

/// What somebody would hit at a place.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) enum Spot {
    /// Nothing happens there.
    #[default]
    Nothing,
    Button(Mark),
    /// The open view in its own cell, with its number. Nobody here knows what it shows.
    Inside(u32),
}

impl Spot {
    /// Whether the button that was pressed there is for something else now.
    pub fn is_about_another(self, began: Spot) -> bool {
        match (self, began) {
            (Spot::Button(now), Spot::Button(began)) => now.is_about_another(began),
            _ => false,
        }
    }
}

/// All of them. The last one at a place counts.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(crate) struct Spots(Vec<(Rect, Spot)>);

impl Spots {
    pub fn at(&self, place: (i32, i32)) -> Spot {
        let mut all = self.0.iter().rev();
        let spot = all.find(|(area, _)| area.contains(place));
        spot.map_or(Spot::Nothing, |&(_, spot)| spot)
    }

    /// One place in each button.
    #[cfg(test)]
    pub fn places(&self) -> Vec<(i32, i32)> {
        let middle = |area: &Rect| (area.x + area.width / 2, area.y + area.height / 2);
        let areas = self.0.iter().map(|(area, _)| area);
        areas.map(middle).collect()
    }

    fn add(&mut self, marks: impl IntoIterator<Item = (Rect, Mark)>) {
        let all = marks.into_iter();
        self.0
            .extend(all.map(|(area, mark)| (area, Spot::Button(mark))));
    }
}

impl App {
    /// As in the last drawing.
    pub(crate) fn spots(&self) -> Spots {
        let mut spots = Spots::default();
        if self.unlock.is_open() {
            spots.add(self.unlock.marks(self.setup.layout));
        } else {
            // A card covers everything else.
            if self.question.is_none() {
                self.add_view(&mut spots);
            }
            let own = self.hits.iter();
            spots.add(own.map(|&(area, action)| (area, self.mark(action))));
        }
        spots.add(self.mark_in_bar());
        spots
    }

    fn add_view(&self, spots: &mut Spots) {
        match self.view {
            View::Chat => {}
            View::Setup => spots.add(self.setup.marks()),
            View::Devices => spots.add(self.devices.marks()),
            View::Automation => spots.add(self.automation.marks()),
            View::Tasks => spots.add(self.tasks.marks()),
            View::Music => spots.add(self.player.marks()),
            View::Workshop => spots.add(self.workshop.marks()),
            View::Analysis => spots.add(self.analysis.marks()),
            View::Made(_) => {
                let open = self.open.last().filter(|_| self.is_on_screen());
                if let Some(open) = open.filter(|open| open.notice().is_none()) {
                    let view = &open.content;
                    spots.0.push((view.area, Spot::Inside(view.serial)));
                }
            }
        }
    }

    /// What Enter would press.
    pub(crate) fn focus_mark(&self) -> Option<Mark> {
        if self.unlock.is_open() {
            return Some(self.unlock.focus_mark(self.setup.layout));
        }
        if self.question.is_some() || self.focus.is_some() {
            return self.focus.map(|focus| self.mark(focus));
        }
        match self.view {
            View::Chat | View::Made(_) => None,
            View::Setup => self.setup.focus_mark(),
            View::Devices => self.devices.focus_mark(),
            View::Automation => self.automation.focus_mark(),
            View::Tasks => self.tasks.focus_mark(),
            View::Music => self.player.focus_mark(),
            View::Workshop => self.workshop.focus_mark(),
            View::Analysis => self.analysis.focus_mark(),
        }
    }

    /// Whether a space would only write now. Nobody here knows it of a view in its cell.
    pub(crate) fn is_space_a_letter(&self) -> bool {
        if self.unlock.is_open() {
            return self.unlock.writes();
        }
        if self.question.is_some() || self.focus.is_some() {
            let is_in_line = self.question.is_none() && self.focus == Some(Action::Write);
            return is_in_line || self.writes_on_card();
        }
        match self.view {
            View::Chat => !self.is_covered(),
            View::Made(_) => false,
            View::Setup => self.setup.is_space_a_letter(),
            View::Devices => self.devices.is_space_a_letter(),
            View::Automation => self.automation.is_space_a_letter(),
            View::Tasks => self.tasks.is_space_a_letter(),
            View::Music => self.player.is_space_a_letter(),
            View::Workshop => self.workshop.is_space_a_letter(),
            View::Analysis => self.analysis.is_space_a_letter(),
        }
    }

    fn mark(&self, action: Action) -> Mark {
        let question = self.question.map(|one| (one, self.content_of(one)));
        Mark::new(&action, key_of(&(self.about(action), question)))
    }

    /// What the action means now, as a number. Each new action has to be thought about, so
    /// this names all of them. What is in a question belongs to that question.
    fn about(&self, action: Action) -> u64 {
        match action {
            Action::SelectCell(place) | Action::EndCell(place) => {
                key_of(&self.cells.get(place).map(|cell| &cell.name))
            }
            Action::OpenView(message) | Action::ShareView(message) => {
                let length = self.messages.get(message).map(|one| one.text.len());
                key_of(&(self.chat, length))
            }
            Action::OpenKept(id) => key_of(&self.kept.get(id).map(|view| &view.name)),
            Action::OpenRooms(number) => key_of(&self.name_of_rooms(number)),
            // They are about the last answer.
            Action::TryAgain
            | Action::BuildAnyway
            | Action::AnswerInstead
            | Action::Stop
            | Action::NewChat => key_of(&(self.chat, self.messages.len())),
            Action::Send => key_of(&(self.view, self.builds, self.line.changes)),
            // They turn something, so the same click would do the opposite.
            Action::Build => key_of(&self.builds),
            Action::ToggleCells | Action::ClosePanel => key_of(&self.shown.is_some()),
            Action::ToggleLine => key_of(&self.line.is_open),
            Action::ToggleFull => key_of(&(self.view, self.line.is_full)),
            Action::OpenChange => key_of(&(self.view, self.line.changes)),
            Action::BackToChat
            | Action::RepairView
            | Action::OpenAgain
            | Action::FollowMove
            | Action::PreviousPage
            | Action::AskForFiles
            | Action::ToggleScripts
            | Action::ToggleCookies
            | Action::ToggleRealSize => {
                let open = self.open.last();
                let page = open.and_then(|open| open.page.as_ref());
                let page = page.map(|it| (it.shown(), it.runs_scripts(), it.has_cookies()));
                let look = open.and_then(|open| open.look.as_ref()?.real_size());
                key_of(&(open.map(|open| open.content.serial), page, look))
            }
            Action::ShowAlert | Action::SeeAlert => {
                key_of(&self.alert_to_show().map(|alert| alert.title))
            }
            Action::Run(_)
            | Action::ForgetChat
            | Action::Power
            | Action::Cancel
            | Action::Starter(_)
            | Action::Latest
            | Action::Open(_)
            | Action::OpenModels
            | Action::OpenKeys
            | Action::CheckNetwork
            | Action::Crash
            | Action::Write
            | Action::Nothing
            | Action::OpenChat
            | Action::OpenDevices
            | Action::OpenAutomation
            | Action::OpenNow
            | Action::OpenThings
            | Action::OpenTasks
            | Action::OpenMusic
            | Action::OpenUpcycling
            | Action::ShowViews
            | Action::ChooseOffer(_)
            | Action::ShowOffer(_)
            | Action::ChoosePart(..)
            | Action::ShowPart(..)
            | Action::BackToOffers
            | Action::Share
            | Action::Agree
            | Action::AskHere
            | Action::AllowNothing
            | Action::Device(_) => 0,
        }
    }
}
